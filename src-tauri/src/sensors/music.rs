use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playback {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub position: f64,
    pub duration: Option<f64>,
    #[serde(skip)]
    pub(crate) cover: Option<Arc<Pixmap>>,
    #[serde(skip)]
    pub(crate) sampled_at: Option<Instant>,
    #[serde(skip)]
    pub(crate) rate: f64,
}

impl Playback {
    pub fn current_position(&self) -> f64 {
        let age = self
            .sampled_at
            .map_or(0.0, |time| time.elapsed().as_secs_f64());
        (self.position + age.min(2.0) * self.rate).min(self.duration.unwrap_or(f64::MAX))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::mpsc::{self, Receiver, SyncSender};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use image::{imageops::FilterType, ImageReader};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Media::MediaPlaybackType;
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    /// Keep WinRT and thumbnail reads away from the USB and other sensor threads.
    pub struct MusicReader {
        request: SyncSender<()>,
        result: Receiver<Option<Playback>>,
        latest: Option<Playback>,
    }

    impl MusicReader {
        pub fn start(resume_on_launch: bool) -> Self {
            let (send_request, requests) = mpsc::sync_channel(1);
            let (results, result) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                // Both calls apply to this worker thread only.
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let mut manager = None;
                let mut cover_cache = None;
                let mut resume_until =
                    resume_on_launch.then(|| Instant::now() + Duration::from_secs(8));
                while requests.recv().is_ok() {
                    if manager.is_none() {
                        manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
                    }
                    let mut snapshot = match manager
                        .as_ref()
                        .map(|mgr| read_playing(mgr, &mut cover_cache))
                    {
                        Some(Ok(item)) => item,
                        Some(Err(())) => {
                            manager = None;
                            None
                        }
                        None => None,
                    };
                    if snapshot.is_some() {
                        resume_until = None;
                    } else if resume_until.is_some_and(|until| Instant::now() < until) {
                        if let Some(manager) = &manager {
                            if resume_current_music(manager) {
                                resume_until = None;
                                snapshot = read_playing(manager, &mut cover_cache).ok().flatten();
                            }
                        }
                    }
                    if results.send(snapshot).is_err() {
                        break;
                    }
                }
                drop(manager);
                unsafe { RoUninitialize() };
            });
            Self {
                request: send_request,
                result,
                latest: None,
            }
        }

        pub fn sample(&mut self, enabled: bool) -> Option<Playback> {
            for result in self.result.try_iter() {
                self.latest = result;
            }
            if !enabled {
                self.latest = None;
                return None;
            }
            let _ = self.request.try_send(());
            self.latest
                .clone()
                .filter(|item| item.sampled_at.is_some_and(|at| at.elapsed().as_secs() < 3))
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Source {
        Spotify,
        YandexMusic,
        AppleMusic,
        Browser,
        Other(String),
    }

    fn friendly_app_name(app_id: &str) -> String {
        let trimmed = app_id.trim();
        let tail = trimmed.rsplit(['\\', '/', '!']).next().unwrap_or(trimmed);
        let without_ext = tail
            .strip_suffix(".exe")
            .or_else(|| tail.strip_suffix(".EXE"))
            .unwrap_or(tail);
        let name = without_ext.split('_').next().unwrap_or(without_ext).trim();
        if name.is_empty() {
            "Audio".to_string()
        } else {
            name.chars().take(32).collect()
        }
    }

    fn media_source(app_id: &str) -> Option<Source> {
        let id = app_id.trim().to_lowercase();
        if id.is_empty() {
            return None;
        }
        if id.contains("spotify") {
            Some(Source::Spotify)
        } else if (id.contains("yandex") && id.contains("music"))
            || id.contains("ymusic")
            || (id.contains("яндекс") && id.contains("музык"))
        {
            Some(Source::YandexMusic)
        } else if id.contains("applemusic") || id.contains("apple.music") || id.contains("itunes") {
            Some(Source::AppleMusic)
        } else if [
            "chrome",
            "msedge",
            "microsoftedge",
            "firefox",
            "brave",
            "opera",
            "vivaldi",
            "yandex",
            "chromium",
            "browser",
            "waterfox",
            "arc",
            "zen",
        ]
        .iter()
        .any(|name| id.contains(name))
        {
            Some(Source::Browser)
        } else {
            Some(Source::Other(friendly_app_name(app_id)))
        }
    }

    fn resume_current_music(manager: &Manager) -> bool {
        let Some((session, info, source)) = manager.GetCurrentSession().ok().and_then(|session| {
            let info = session.GetPlaybackInfo().ok()?;
            let source = media_source(&session.SourceAppUserModelId().ok()?.to_string_lossy())?;
            Some((session, info, source))
        }) else {
            return false;
        };
        if !matches!(info.PlaybackStatus(), Ok(Status::Paused | Status::Stopped))
            || !info
                .Controls()
                .is_ok_and(|controls| controls.IsPlayEnabled().unwrap_or(false))
        {
            return false;
        }
        let Some(media) = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.join().ok())
        else {
            return false;
        };
        let info_type = info
            .PlaybackType()
            .ok()
            .and_then(|value| value.Value().ok());
        let media_type = media
            .PlaybackType()
            .ok()
            .and_then(|value| value.Value().ok());
        let has_artist = media
            .Artist()
            .is_ok_and(|artist| !artist.to_string_lossy().trim().is_empty());
        if !is_resumable_audio(&source, [info_type, media_type], has_artist)
            || !media
                .Title()
                .is_ok_and(|title| !title.to_string_lossy().trim().is_empty())
        {
            return false;
        }
        // Make at most one play request per launch, even if the player declines it.
        let _ = session.TryPlayAsync().and_then(|op| op.join());
        true
    }

    fn is_resumable_audio(
        source: &Source,
        types: [Option<MediaPlaybackType>; 2],
        has_artist: bool,
    ) -> bool {
        !types.contains(&Some(MediaPlaybackType::Video))
            && (types.contains(&Some(MediaPlaybackType::Music))
                || matches!(
                    source,
                    Source::Spotify | Source::YandexMusic | Source::AppleMusic
                )
                || matches!(source, Source::Browser) && has_artist)
    }

    struct CoverCache {
        key: (String, String, String, String),
        image: Arc<Pixmap>,
    }

    fn read_playing(
        manager: &Manager,
        cover_cache: &mut Option<CoverCache>,
    ) -> Result<Option<Playback>, ()> {
        let current = manager.GetCurrentSession().ok();
        if let Some(item) = current
            .as_ref()
            .and_then(|session| read_session(session, cover_cache))
        {
            return Ok(Some(item));
        }
        let sessions = manager.GetSessions().map_err(|_| ())?;
        Ok(sessions
            .into_iter()
            .filter(|session| current.as_ref() != Some(session))
            .find_map(|session| read_session(&session, cover_cache)))
    }

    fn read_session(session: &Session, cover_cache: &mut Option<CoverCache>) -> Option<Playback> {
        let info = session.GetPlaybackInfo().ok()?;
        if info.PlaybackStatus().ok()? != Status::Playing {
            return None;
        }
        let app_id = session.SourceAppUserModelId().ok()?.to_string_lossy();
        let kind = media_source(&app_id)?;
        if info
            .PlaybackType()
            .ok()
            .and_then(|value| value.Value().ok())
            == Some(MediaPlaybackType::Video)
        {
            return None;
        }
        let media = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        if media
            .PlaybackType()
            .ok()
            .and_then(|value| value.Value().ok())
            == Some(MediaPlaybackType::Video)
        {
            return None;
        }
        let title: String = media
            .Title()
            .ok()?
            .to_string_lossy()
            .trim()
            .chars()
            .take(180)
            .collect();
        if title.is_empty() {
            return None;
        }
        let artist: String = media.Artist().ok().map_or_else(String::new, |value| {
            value.to_string_lossy().chars().take(140).collect()
        });
        let album = media
            .AlbumTitle()
            .ok()
            .map_or_else(String::new, |value| value.to_string_lossy());
        let key = (app_id, title.clone(), artist.clone(), album);
        let cover = if let Some(hit) = cover_cache.as_ref().filter(|cached| cached.key == key) {
            Some(Arc::clone(&hit.image))
        } else {
            let decoded = read_cover(&media).map(Arc::new);
            *cover_cache = decoded.as_ref().map(|image| CoverCache {
                key,
                image: Arc::clone(image),
            });
            decoded
        };
        let rate = info
            .PlaybackRate()
            .ok()
            .and_then(|value| value.Value().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(1.0);
        let (position, duration) =
            session
                .GetTimelineProperties()
                .ok()
                .map_or((0.0, None), |time| {
                    const TICKS_PER_SEC: f64 = 10_000_000.0;
                    const UNIX_EPOCH_IN_WINDOWS_SECS: f64 = 11_644_473_600.0;
                    let start = time.StartTime().map_or(0, |value| value.Duration);
                    let end = time.EndTime().map_or(0, |value| value.Duration);
                    let duration =
                        (end > start).then(|| end.saturating_sub(start) as f64 / TICKS_PER_SEC);
                    let position = time
                        .Position()
                        .map_or(0, |value| value.Duration.saturating_sub(start).max(0))
                        as f64
                        / TICKS_PER_SEC;
                    let age = time
                        .LastUpdatedTime()
                        .ok()
                        .filter(|value| value.UniversalTime > 0)
                        .and_then(|value| {
                            SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .ok()
                                .map(|now| {
                                    let updated = value.UniversalTime as f64 / TICKS_PER_SEC
                                        - UNIX_EPOCH_IN_WINDOWS_SECS;
                                    (now.as_secs_f64() - updated).max(0.0)
                                })
                        })
                        .unwrap_or(0.0);
                    let position =
                        duration.map_or(position, |end| (position + age.min(end) * rate).min(end));
                    (position, duration)
                });
        Some(Playback {
            title,
            artist,
            source: match kind {
                Source::Spotify => "Spotify".into(),
                Source::YandexMusic => "Yandex Music".into(),
                Source::AppleMusic => "Apple Music".into(),
                Source::Browser => "Browser".into(),
                Source::Other(name) => name,
            },
            position,
            duration,
            cover,
            sampled_at: Some(Instant::now()),
            rate: if duration.is_some() { rate } else { 0.0 },
        })
    }

    fn read_cover(media: &Properties) -> Option<Pixmap> {
        let stream = media.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
        if loaded != size as usize {
            return None;
        }
        let mut bytes = vec![0; loaded];
        reader.ReadBytes(&mut bytes).ok()?;
        let mut decoder = ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        decoder.limits(limits);
        let cover = decoder
            .decode()
            .ok()?
            .resize_to_fill(96, 96, FilterType::Triangle)
            .to_rgb8();
        let pixels = cover
            .pixels()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect();
        Pixmap::from_vec(pixels, tiny_skia::IntSize::from_wh(96, 96)?)
    }

    #[cfg(test)]
    #[test]
    #[ignore = "requires a playing browser media session on this Windows desktop"]
    fn reads_a_live_browser_media_session() {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        let manager = Manager::RequestAsync().unwrap().join().unwrap();
        let mut cover_cache = None;
        let found = manager
            .GetSessions()
            .unwrap()
            .into_iter()
            .find_map(|session| {
                let app_id = session.SourceAppUserModelId().ok()?.to_string_lossy();
                if media_source(&app_id) == Some(Source::Browser) {
                    read_session(&session, &mut cover_cache)
                } else {
                    None
                }
            });
        drop(manager);
        unsafe { RoUninitialize() };
        let playback = found.expect("no supported browser media session is playing");
        assert!(!playback.title.is_empty());
        eprintln!(
            "browser playback: cover={}, duration={:?}",
            playback.cover.is_some(),
            playback.duration
        );
    }

    #[cfg(test)]
    #[test]
    fn resumes_music_without_starting_video_sessions() {
        assert!(is_resumable_audio(
            &Source::YandexMusic,
            [None, None],
            false
        ));
        assert!(is_resumable_audio(&Source::Browser, [None, None], true));
        assert!(!is_resumable_audio(&Source::Browser, [None, None], false));
        assert!(!is_resumable_audio(
            &Source::Browser,
            [Some(MediaPlaybackType::Video), None],
            true
        ));
    }

    #[cfg(test)]
    #[test]
    fn recognizes_supported_media_sources() {
        assert_eq!(
            media_source("SpotifyAB.SpotifyMusic_foo!Spotify"),
            Some(Source::Spotify)
        );
        assert_eq!(
            media_source("ru.yandex.desktop.music"),
            Some(Source::YandexMusic)
        );
        assert_eq!(media_source("Яндекс Музыка.exe"), Some(Source::YandexMusic));
        assert_eq!(media_source("Chrome"), Some(Source::Browser));
        assert_eq!(media_source("AIMP.exe"), Some(Source::Other("AIMP".into())));
        assert_eq!(media_source(""), None);
    }
}

#[cfg(windows)]
pub use platform::MusicReader;

#[cfg(not(windows))]
pub struct MusicReader;

#[cfg(not(windows))]
impl MusicReader {
    pub fn start(_resume_on_launch: bool) -> Self {
        Self
    }
    pub fn sample(&mut self, _enabled: bool) -> Option<Playback> {
        None
    }
}
