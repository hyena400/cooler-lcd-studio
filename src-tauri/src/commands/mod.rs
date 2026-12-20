use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::device::catalog::{all_profiles, DisplayProfile};
use crate::engine::{DisplayStatus, EngineSharedState};
use crate::error::{AppError, AppResult};
use crate::media::trcc_import::load_theme_zt;
use crate::sensors::SensorSnapshot;
use crate::theme::{AppSettings, BackgroundSource, Theme, ThemeStore};

/// Shared application container managed by Tauri.
pub struct AppState {
    pub store: Mutex<ThemeStore>,
    pub engine: Arc<Mutex<EngineSharedState>>,
    pub explicit_quit: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BootstrapState {
    pub themes: Vec<Theme>,
    pub active_theme: Theme,
    pub settings: AppSettings,
    pub profiles: Vec<DisplayProfile>,
    pub sensors: SensorSnapshot,
    pub status: DisplayStatus,
    pub installer_language: Option<String>,
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, AppState>) -> AppResult<BootstrapState> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let themes = store.list_themes()?;

    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    eng.render_dirty = true;
    if let Some(thread) = &eng.display_thread {
        thread.unpark();
    }

    Ok(BootstrapState {
        themes,
        active_theme: eng.active_theme.clone(),
        settings: eng.settings.clone(),
        profiles: all_profiles(),
        sensors: eng.latest_sensors.clone(),
        status: eng.latest_status.clone(),
        installer_language: crate::installed_file("installer-language.txt")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|language| language.trim().to_owned())
            .filter(|language| matches!(language.as_str(), "en" | "ru" | "zh-CN")),
    })
}

/// Keep only the latest editor frame. Persistent edits use apply_theme.
#[tauri::command]
pub fn preview_layers(
    theme_id: String,
    layers: Option<Vec<crate::theme::Layer>>,
    state: State<'_, AppState>,
) -> AppResult<()> {
    let mut engine = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    if engine.active_theme.id == theme_id {
        engine.preview_layers = layers;
        engine.preview_dirty = true;
        if let Some(thread) = &engine.display_thread {
            thread.unpark();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn apply_theme(theme: Theme, state: State<'_, AppState>) -> AppResult<Vec<Theme>> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    store.save_theme(&theme)?;

    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    let bg_changed = eng.active_theme.background != theme.background
        || eng.active_theme.target_fps != theme.target_fps;
    if eng.settings.active_theme_id != theme.id {
        let mut next = eng.settings.clone();
        next.active_theme_id = theme.id.clone();
        store.save_settings(&next)?;
        eng.settings = next;
    }
    eng.preview_layers = None;
    eng.active_theme = theme;
    if bg_changed {
        eng.media_dirty = true;
    }
    eng.render_dirty = true;
    if let Some(thread) = &eng.display_thread {
        thread.unpark();
    }
    drop(eng);
    store.list_themes()
}

#[tauri::command]
pub fn delete_theme(theme_id: String, state: State<'_, AppState>) -> AppResult<Vec<Theme>> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    store.delete_theme(&theme_id)?;
    let themes = store.list_themes()?;
    let mut settings = eng.settings.clone();
    settings.carousel_theme_ids.retain(|id| id != &theme_id);
    if settings.game_theme_id.as_ref() == Some(&theme_id) {
        settings.game_theme_id = None;
        settings.game_profile_enabled = false;
    }
    if eng.active_theme.id == theme_id {
        let replacement = themes
            .first()
            .ok_or_else(|| AppError::Theme("no replacement theme".into()))?;
        settings.active_theme_id = replacement.id.clone();
        eng.active_theme = replacement.clone();
        eng.preview_layers = None;
        eng.media_dirty = true;
        eng.render_dirty = true;
    }
    if settings != eng.settings {
        store.save_settings(&settings)?;
        eng.settings = settings;
    }
    Ok(themes)
}

#[tauri::command]
pub fn set_paused(paused: bool, state: State<'_, AppState>) -> AppResult<bool> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    eng.paused = paused;
    eng.settings.paused = paused;
    eng.render_dirty = true;
    store.save_settings(&eng.settings)?;
    Ok(eng.paused)
}

#[tauri::command]
pub fn set_screen_off(off: bool, state: State<'_, AppState>) -> AppResult<bool> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    eng.screen_off = off;
    eng.settings.screen_off = off;
    eng.render_dirty = true;
    store.save_settings(&eng.settings)?;
    Ok(eng.screen_off)
}

#[tauri::command]
pub fn step_frame(delta: i32, state: State<'_, AppState>) -> AppResult<()> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    let was_paused = eng.paused;
    eng.paused = true;
    eng.settings.paused = true;
    eng.frame_step = eng.frame_step.saturating_add(delta);
    eng.render_dirty = true;
    if !was_paused {
        store.save_settings(&eng.settings)?;
    }
    Ok(())
}

/// Relaunches the application with Windows UAC elevation so PawnIO can read Ryzen/Intel CPU temp directly.
#[tauri::command]
pub fn relaunch_as_admin(app: AppHandle) -> AppResult<()> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe = std::env::current_exe()?;
        let verb: Vec<u16> = OsStr::new("runas").encode_wide().chain(Some(0)).collect();
        let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();

        // SAFETY: Valid null-terminated UTF-16 strings passed to Win32 ShellExecuteW.
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res as isize) > 32 {
            app.exit(0);
        } else {
            return Err(AppError::Io(std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    settings: AppSettings,
    state: State<'_, AppState>,
) -> AppResult<AppSettings> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    let mut settings = settings;
    // Theme and playback/screen toggles can change independently while the preferences dialog is open.
    settings.active_theme_id = eng.active_theme.id.clone();
    settings.last_profile_id = eng.settings.last_profile_id.clone();
    settings.screen_off = eng.screen_off;
    settings.paused = eng.paused;
    let autolaunch = app.autolaunch();
    let set_autostart = |enabled| {
        if enabled {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        }
        .map_err(|err| AppError::Theme(format!("Автозапуск Windows: {err}")))
    };
    let changed = settings.autostart != eng.settings.autostart;
    let previous = if changed {
        let old = autolaunch
            .is_enabled()
            .map_err(|e| AppError::Theme(e.to_string()))?;
        set_autostart(settings.autostart)?;
        Some(old)
    } else {
        None
    };

    if let Err(err) = store.save_settings(&settings) {
        if let Some(old) = previous {
            set_autostart(old)?;
        }
        return Err(err);
    }

    if eng.settings.model_override_id != settings.model_override_id {
        eng.media_dirty = true;
    }
    eng.render_dirty = true;
    eng.settings = settings.clone();

    Ok(settings)
}

#[tauri::command]
pub fn import_trcc_theme(path: String, state: State<'_, AppState>) -> AppResult<Theme> {
    let zt_path = Path::new(&path);
    // Validate Theme.zt structure upfront so user gets immediate error feedback
    let frames = load_theme_zt(zt_path)?;
    tracing::info!("Validated TRCC Theme.zt ({} frames)", frames.len());

    let folder_name = zt_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("Imported TRCC");

    let mut theme = Theme::default_starter();
    theme.name = format!("TRCC · {folder_name}");

    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    theme.id = imported_id(folder_name, &store.list_themes()?);
    theme.background = BackgroundSource::TrccZt { path };
    store.save_theme(&theme)?;

    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    eng.preview_layers = None;
    eng.active_theme = theme.clone();
    eng.settings.active_theme_id = theme.id.clone();
    eng.media_dirty = true;
    eng.render_dirty = true;
    store.save_settings(&eng.settings)?;

    Ok(theme)
}

#[derive(Debug, Clone, Serialize)]
pub struct HardwareDiagnostics {
    pub cpu_vendor: String,
    pub cpu_temp_source: String,
    pub gpu_backend: String,
    pub gpu_name: Option<String>,
    pub usb_screens: Vec<crate::device::DetectedUsbScreen>,
    pub wireless_batteries: Vec<crate::sensors::battery::WirelessBattery>,
    pub trcc_processes: Vec<String>,
    pub has_ffmpeg: bool,
    pub has_python: bool,
    pub has_pawnio: bool,
    pub has_thermi: bool,
}

#[tauri::command]
pub async fn get_diagnostics() -> AppResult<HardwareDiagnostics> {
    tauri::async_runtime::spawn_blocking(|| {
        let vendor = match crate::sensors::pawnio::detect_cpu_vendor() {
            crate::sensors::pawnio::CpuVendor::Amd => "AMD",
            crate::sensors::pawnio::CpuVendor::Intel => "Intel",
            crate::sensors::pawnio::CpuVendor::Unknown => "Unknown",
        };
        let pawnio = crate::sensors::pawnio::PawnIoCpuTemp::try_open();
        let has_pawnio = std::path::Path::new(r"C:\Program Files\PawnIO\PawnIOLib.dll").is_file();
        let has_thermi = std::path::Path::new(r"C:\Program Files\thermi\thermi-cli.exe").is_file();
        let cpu_temp_source = if let Some(ref p) = pawnio {
            p.label().to_string()
        } else if has_thermi {
            "Thermi / LibreHardwareMonitor".into()
        } else {
            "WMI / HWiNFO / sysinfo".into()
        };

        let gpu = crate::sensors::gpu::UniversalGpuReader::open();
        let gpu_backend = gpu.backend_name().to_string();
        let gpu_name = gpu.gpu_name();

        let has_ffmpeg = crate::installed_file("cooler-lcd-runtime/ffmpeg/ffmpeg.exe").is_some()
            || crate::installed_file("ffmpeg.exe").is_some();
        let has_python = crate::installed_file("cooler-lcd-runtime/python/pythonw.exe").is_some()
            || crate::installed_file("cooler-lcd-runtime/python/python.exe").is_some();

        HardwareDiagnostics {
            cpu_vendor: vendor.into(),
            cpu_temp_source,
            gpu_backend,
            gpu_name,
            usb_screens: crate::device::list_thermalright_usb_devices(),
            wireless_batteries: crate::sensors::battery::scan_all_wireless_batteries(),
            trcc_processes: crate::device::running_trcc_processes(),
            has_ffmpeg,
            has_python,
            has_pawnio,
            has_thermi,
        }
    })
    .await
    .map_err(|err| AppError::Theme(format!("Ошибка диагностики: {err}")))
}

#[derive(Debug, Clone, Serialize)]
pub struct GifResult {
    pub id: String,
    pub title: String,
    pub preview_url: String,
    pub gif_url: String,
}

#[tauri::command]
pub fn export_theme(
    theme_id: String,
    dest_path: String,
    state: State<'_, AppState>,
) -> AppResult<()> {
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let theme = store
        .list_themes()?
        .into_iter()
        .find(|t| t.id == theme_id)
        .ok_or_else(|| AppError::Theme("Тема не найдена".into()))?;
    let json = serde_json::to_string_pretty(&theme)?;
    std::fs::write(&dest_path, json)?;
    Ok(())
}

#[tauri::command]
pub fn import_theme_json(path: String, state: State<'_, AppState>) -> AppResult<Theme> {
    let raw = std::fs::read_to_string(&path)?;
    let mut theme: Theme = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|err| AppError::Theme(format!("Неверный файл темы: {err}")))?;
    let store = state
        .store
        .lock()
        .map_err(|_| AppError::Theme("store lock poisoned".into()))?;
    let existing = store.list_themes()?;
    crate::theme::migrate_legacy_sensor_ids(&mut theme);
    theme.id = imported_id(&theme.name, &existing);
    store.save_theme(&theme)?;

    let mut eng = state
        .engine
        .lock()
        .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
    eng.preview_layers = None;
    eng.active_theme = theme.clone();
    eng.settings.active_theme_id = theme.id.clone();
    eng.media_dirty = true;
    eng.render_dirty = true;
    store.save_settings(&eng.settings)?;
    Ok(theme)
}

#[tauri::command]
pub async fn import_background_media(path: String, app: AppHandle) -> AppResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::Hasher;
        use std::io::Read;

        let src = Path::new(&path);
        if !src.is_file() {
            return Err(AppError::Theme("Выбранный файл не найден".into()));
        }

        let media_dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("thermalright-lcd"))
            .join("media");
        std::fs::create_dir_all(&media_dir)?;

        // Already inside our managed media folder? Reuse as-is.
        if src.starts_with(&media_dir) {
            return Ok(path);
        }

        let mut file = std::fs::File::open(src)?;
        let mut hasher = DefaultHasher::new();
        let mut buffer = [0u8; 65536];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.write(&buffer[..n]);
        }
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("media")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect::<String>();
        let stem = if stem.is_empty() {
            "media".into()
        } else {
            stem
        };
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let dest = media_dir.join(format!(
            "{:012x}-{stem}.{ext}",
            hasher.finish() & 0xFFFF_FFFF_FFFF
        ));
        if !dest.is_file() || dest.metadata()?.len() != file.metadata()?.len() {
            use std::io::Seek;
            file.rewind()?;
            let mut temp = tempfile::NamedTempFile::new_in(&media_dir)?;
            std::io::copy(&mut file, temp.as_file_mut())?;
            temp.persist(&dest).map_err(|e| e.error)?;
        }
        Ok(dest.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| AppError::Theme(format!("Ошибка копирования файла: {e}")))?
}

fn percent_encode_slug(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_whitespace() {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else {
            let mut buf = [0u8; 4];
            for b in ch.encode_utf8(&mut buf).as_bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
            prev_dash = false;
        }
    }
    out.trim_matches('-').to_string()
}

fn extract_tenor_gifs(html: &str, limit: usize) -> Vec<GifResult> {
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rest = html;
    while let Some(pos) = rest.find("https://media") {
        let candidate = &rest[pos..];
        let end = candidate
            .find(['"', '\'', ' ', '<', '>', '\\', ')', '\n', '\r'])
            .unwrap_or(candidate.len());
        let url = &candidate[..end];
        rest = &candidate[end.max(1)..];

        if !url.ends_with(".gif") || !url.contains(".tenor.com/") {
            continue;
        }
        // Prefer Tenor search thumbnails (`AAAAM/`) or full GIFs (`AAAAC/`)
        if !url.contains("AAAAM/") && !url.contains("AAAAC/") {
            continue;
        }
        let full = url.replace("AAAAM/", "AAAAC/");
        if !seen.insert(full.clone()) {
            continue;
        }
        let stem = url
            .rsplit('/')
            .next()
            .unwrap_or("gif")
            .trim_end_matches(".gif")
            .replace('-', " ");
        let idx = results.len() + 1;
        results.push(GifResult {
            id: format!("tenor-{idx}"),
            title: if stem.is_empty() {
                format!("GIF {idx}")
            } else {
                stem
            },
            preview_url: url.to_string(),
            gif_url: full,
        });
        if results.len() >= limit {
            break;
        }
    }
    results
}

#[derive(Debug, Clone, Serialize)]
pub struct CitySuggestion {
    pub name: String,
    pub admin1: String,
    pub country: String,
}

#[tauri::command]
pub async fn search_weather_cities(query: String) -> AppResult<Vec<CitySuggestion>> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let trimmed = query.trim();
            if trimmed.chars().count() < 2 {
                return Ok(Vec::new());
            }
            let mut encoded = String::new();
            for b in trimmed.as_bytes() {
                if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.') {
                    encoded.push(*b as char);
                } else if *b == b' ' {
                    encoded.push_str("%20");
                } else {
                    encoded.push_str(&format!("%{b:02X}"));
                }
            }
            let url = format!(
                "https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6&language=ru&format=json"
            );
            let output = Command::new("curl.exe")
                .args(["-4", "-sS", "--max-time", "6", &url])
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(AppError::Io)?;
            if !output.status.success() {
                return Ok(Vec::new());
            }
            #[derive(serde::Deserialize)]
            struct GeoResp {
                #[serde(default)]
                results: Vec<GeoItem>,
            }
            #[derive(serde::Deserialize)]
            struct GeoItem {
                name: String,
                #[serde(default)]
                admin1: String,
                #[serde(default)]
                country: String,
            }
            let parsed: GeoResp =
                serde_json::from_slice(&output.stdout).unwrap_or(GeoResp { results: vec![] });
            Ok(parsed
                .results
                .into_iter()
                .map(|r| CitySuggestion {
                    name: r.name,
                    admin1: r.admin1,
                    country: r.country,
                })
                .collect())
        })
        .await
        .map_err(|e| AppError::Theme(e.to_string()))?
    }
    #[cfg(not(windows))]
    {
        let _ = query;
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn search_gifs(query: String) -> AppResult<Vec<GifResult>> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let slug = percent_encode_slug(&query);
            if slug.is_empty() {
                return Ok(Vec::new());
            }
            let url = format!("https://tenor.com/search/{slug}-gifs");
            let output = Command::new("curl.exe")
                .args([
                    "-sS",
                    "-L",
                    "--max-time",
                    "12",
                    "-A",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                    &url,
                ])
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(AppError::Io)?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr);
                return Err(AppError::Theme(format!(
                    "Не удалось загрузить GIF из Tenor: {}",
                    err.trim()
                )));
            }
            let html = String::from_utf8_lossy(&output.stdout);
            Ok(extract_tenor_gifs(&html, 15))
        })
        .await
        .map_err(|e| AppError::Theme(e.to_string()))?
    }
    #[cfg(not(windows))]
    {
        let _ = query;
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn download_gif_background(url: String, app: AppHandle) -> AppResult<String> {
    let parsed = tauri::Url::parse(&url)
        .map_err(|_| AppError::Theme("Некорректная ссылка на GIF".into()))?;
    if parsed.scheme() != "https"
        || !parsed
            .host_str()
            .is_some_and(|h| h.ends_with("tenor.com") || h.ends_with("giphy.com"))
    {
        return Err(AppError::Theme(
            "Загрузка GIF разрешена только с Tenor или Giphy".into(),
        ));
    }

    let gif_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("thermalright-lcd"))
        .join("gifs");
    std::fs::create_dir_all(&gif_dir)?;
    let filename = format!(
        "gif-{}.gif",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    let dest = gif_dir.join(filename);
    let dest_clone = dest.clone();

    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let dest_str = dest_clone.to_string_lossy().into_owned();
            let mut candidates = vec![url.clone()];
            if url.contains("AAAAC/") {
                candidates.push(url.replace("AAAAC/", "AAAAM/"));
            }
            let mut last_err = String::new();
            let mut ok = false;
            for candidate in &candidates {
                let out = Command::new("curl.exe")
                    .args([
                        "-4",
                        "-sS",
                        "-L",
                        "--fail",
                        "--connect-timeout",
                        "8",
                        "--max-time",
                        "25",
                        "--retry",
                        "2",
                        "--retry-delay",
                        "1",
                        "-A",
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                        "-o",
                        &dest_str,
                        candidate,
                    ])
                    .stdin(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(AppError::Io)?;
                if out.status.success()
                    && std::fs::metadata(&dest_clone).is_ok_and(|m| m.len() > 256)
                {
                    ok = true;
                    break;
                }
                last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            }
            if !ok {
                let _ = std::fs::remove_file(&dest_clone);
                return Err(AppError::Theme(if last_err.is_empty() {
                    "Не удалось скачать GIF".into()
                } else {
                    format!("Не удалось скачать GIF: {last_err}")
                }));
            }
            Ok(())
        })
        .await
        .map_err(|e| AppError::Theme(e.to_string()))??;
    }

    Ok(dest.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn refresh_wireless_batteries(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::sensors::battery::WirelessBattery>> {
    let found =
        tauri::async_runtime::spawn_blocking(crate::sensors::battery::scan_all_wireless_batteries)
            .await
            .map_err(|err| AppError::Theme(format!("Ошибка поиска устройств: {err}")))?;
    let snapshot = if let Ok(mut eng) = state.engine.lock() {
        eng.latest_sensors
            .readings
            .retain(|r| !r.id.starts_with("battery."));
        for dev in &found {
            let icon = crate::sensors::battery::device_emoji(&dev.kind);
            eng.latest_sensors
                .readings
                .push(crate::sensors::SensorReading {
                    id: dev.id.clone(),
                    name: format!("{icon} {}", dev.name),
                    category: crate::sensors::SensorCategory::System,
                    value: dev.percent,
                    unit: "%".into(),
                    display_text: Some(if dev.charging {
                        format!("⚡ {:.0}%", dev.percent)
                    } else {
                        format!("{:.0}%", dev.percent)
                    }),
                });
        }
        eng.render_dirty = true;
        if let Some(thread) = &eng.display_thread {
            thread.unpark();
        }
        Some(eng.latest_sensors.clone())
    } else {
        None
    };
    if let Some(snap) = snapshot {
        let _ = app.emit("sensors-updated", &snap);
    }
    Ok(found)
}

#[tauri::command]
pub async fn auto_layout_widgets(
    theme: Theme,
    state: State<'_, AppState>,
) -> AppResult<crate::ai_layout::AiLayoutResult> {
    let (width, height) = {
        let eng = state
            .engine
            .lock()
            .map_err(|_| AppError::Theme("engine lock poisoned".into()))?;
        (
            eng.latest_status.width.max(240),
            eng.latest_status.height.max(240),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::ai_layout::auto_layout_with_openrouter(&theme, width, height)
    })
    .await
    .map_err(|err| AppError::Theme(format!("Ошибка AI расстановки: {err}")))?
}

#[tauri::command]
pub async fn stop_trcc() -> AppResult<usize> {
    tauri::async_runtime::spawn_blocking(crate::device::stop_trcc_processes)
        .await
        .map_err(|err| AppError::Theme(format!("Не удалось закрыть TRCC: {err}")))
}

#[tauri::command]
pub async fn check_for_updates() -> AppResult<crate::updater::UpdateInfo> {
    tauri::async_runtime::spawn_blocking(crate::updater::check_for_updates)
        .await
        .map_err(|err| AppError::Theme(format!("Ошибка проверки обновлений: {err}")))?
}

#[tauri::command]
pub async fn install_update(
    download_url: String,
    asset_name: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<()> {
    let url = download_url.clone();
    let name = asset_name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::updater::download_and_schedule_install(&url, name.as_deref())
    })
    .await
    .map_err(|err| AppError::Theme(format!("Ошибка установки обновления: {err}")))??;
    state.explicit_quit.store(true, Ordering::SeqCst);
    app.exit(0);
    Ok(())
}

fn imported_id(folder: &str, existing: &[Theme]) -> String {
    let slug: String = folder
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(64)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let base = format!("trcc-{}", if slug.is_empty() { "theme" } else { &slug });
    let mut id = base.clone();
    let mut suffix = 1;
    while existing.iter().any(|t| t.id.eq_ignore_ascii_case(&id)) {
        suffix += 1;
        id = format!("{base}-{suffix}");
    }
    id
}

#[test]
fn imports_never_replace_an_existing_theme() {
    let mut first = Theme::default_starter();
    first.id = imported_id("Лето", &[]);
    assert_eq!(first.id, "trcc-theme");
    assert_eq!(imported_id("Зима", &[first]), "trcc-theme-2");
}
