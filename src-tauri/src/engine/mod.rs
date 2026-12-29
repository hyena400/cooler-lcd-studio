use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::device::catalog::{find_profile_by_id, resolve_profile, DisplayProfile};
use crate::device::{open_any_display, DisplayTransport};
use crate::media::decoder::{load_media, DecodedMedia};
use crate::render::canvas::{
    compose_frame, compose_frame_with_overlay, encode_frame, measure_layers, panel_frame,
    render_overlay, LayerBoxes,
};
use crate::render::contrast::{evaluate_region_contrast, parse_hex_color, ContrastReport};
use crate::sensors::{SensorCollector, SensorDemand, SensorSnapshot, CLOCK_SENSOR_ID};
use crate::theme::{AppSettings, BackgroundSource, Layer, Theme};

const KEEPALIVE_INTERVAL: Duration = Duration::from_millis(500);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
const CLOCK_FRAME_INTERVAL: Duration = Duration::from_millis(125);
const PREVIEW_EMIT_INTERVAL: Duration = Duration::from_millis(83);

/// Live status emitted to the React editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayStatus {
    pub connected: bool,
    pub model_name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub paused: bool,
    pub screen_off: bool,
    pub fullscreen_throttled: bool,
    pub error: Option<String>,
}

/// Live preview payload emitted to the editor (`preview-frame` event).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewPayload {
    pub boxes: LayerBoxes,
    pub hidden_quota_ids: Vec<String>,
    pub media_error: Option<String>,
    pub jpeg_base64: String,
    pub frame_index: usize,
    pub total_frames: usize,
    pub contrast: Vec<ContrastReport>,
    pub status: DisplayStatus,
}

/// Shared mutable state controlled by Tauri commands and read by the engine loop.
pub struct EngineSharedState {
    pub active_theme: Theme,
    automatic_layers: Option<Vec<Layer>>,
    pub preview_layers: Option<Vec<Layer>>,
    pub preview_dirty: bool,
    pub display_thread: Option<std::thread::Thread>,
    pub settings: AppSettings,
    pub paused: bool,
    pub screen_off: bool,
    pub frame_step: i32,
    pub media_dirty: bool,
    pub render_dirty: bool,
    pub latest_sensors: SensorSnapshot,
    pub latest_status: DisplayStatus,
}

impl EngineSharedState {
    pub(crate) fn displayed_layers(&self) -> &[Layer] {
        self.automatic_layers
            .as_deref()
            .unwrap_or(&self.active_theme.layers)
    }

    pub fn new(active_theme: Theme, settings: AppSettings) -> Self {
        let default_profile = resolve_profile(7, 2);
        let paused = settings.paused;
        let screen_off = settings.screen_off;
        Self {
            active_theme,
            automatic_layers: None,
            preview_layers: None,
            preview_dirty: false,
            display_thread: None,
            settings,
            paused,
            screen_off,
            frame_step: 0,
            media_dirty: true,
            render_dirty: true,
            latest_sensors: SensorSnapshot::default(),
            latest_status: DisplayStatus {
                connected: false,
                model_name: default_profile.name,
                width: default_profile.width,
                height: default_profile.height,
                fps: 0.0,
                paused,
                screen_off,
                fullscreen_throttled: false,
                error: None,
            },
        }
    }
}

/// Spawns the background sensor collector and display worker threads.
pub fn spawn_engine(
    app: AppHandle,
    shared: Arc<Mutex<EngineSharedState>>,
    quota_file_path: PathBuf,
    stopping: Arc<AtomicBool>,
) -> mpsc::Receiver<()> {
    let (finished, shutdown_complete) = mpsc::channel();
    let sensor_stopping = Arc::clone(&stopping);
    let sensors_ready = Arc::new(AtomicBool::new(false));
    let sensors_ready_writer = Arc::clone(&sensors_ready);
    // Dedicated sensor polling thread so sysinfo/nvidia-smi/ai_quota.json never stalls USB frame delivery
    let sensor_app = app.clone();
    let sensor_shared = Arc::clone(&shared);
    std::thread::spawn(move || {
        let mut collector = SensorCollector::new(Some(quota_file_path));
        let resume_music = sensor_shared.lock().is_ok_and(|state| {
            state
                .active_theme
                .layers
                .iter()
                .any(|layer| matches!(layer, Layer::Music { .. }))
        });
        let mut music = crate::sensors::music::MusicReader::start(resume_music);
        while !sensor_stopping.load(Ordering::Acquire) {
            if crate::session::io_paused() {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let started = Instant::now();
            let editor_open = sensor_app.get_webview_window("main").is_some();
            let (show_music, demand) = sensor_shared
                .lock()
                .map(|state| {
                    let layers = state.displayed_layers();
                    let show_music = layers
                        .iter()
                        .any(|layer| matches!(layer, Layer::Music { .. }));
                    let has_ai = layers.iter().any(|layer| layer_sensor_prefix(layer, "ai."));
                    let has_gpu = layers
                        .iter()
                        .any(|layer| layer_sensor_prefix(layer, "gpu."));
                    let has_disk = layers
                        .iter()
                        .any(|layer| layer_sensor_prefix(layer, "disk."));
                    let has_net = layers
                        .iter()
                        .any(|layer| layer_sensor_prefix(layer, "net."));
                    let has_battery = layers
                        .iter()
                        .any(|layer| layer_sensor_prefix(layer, "battery."));
                    (
                        show_music,
                        SensorDemand {
                            need_gpu: editor_open || (has_gpu && !state.screen_off),
                            need_ai: has_ai,
                            need_disk: editor_open || has_disk,
                            need_network: editor_open || has_net,
                            need_battery: editor_open || has_battery,
                            weather_city: state.settings.weather_city.clone(),
                        },
                    )
                })
                .unwrap_or((false, SensorDemand::all()));
            let playback = music.sample(show_music);
            let mut snap = collector.sample_with_demand(demand);
            snap.music = playback;
            if let Ok(mut st) = sensor_shared.lock() {
                st.latest_sensors = snap.clone();
                st.render_dirty = true;
                if let Some(thread) = &st.display_thread {
                    thread.unpark();
                }
            }
            sensors_ready_writer.store(true, Ordering::Release);
            if editor_open {
                let _ = sensor_app.emit("sensors-updated", &snap);
            }
            std::thread::sleep(Duration::from_secs(1).saturating_sub(started.elapsed()));
        }
    });

    std::thread::spawn(move || {
        if let Ok(mut state) = shared.lock() {
            state.display_thread = Some(std::thread::current());
        }
        let mut boxes = LayerBoxes::new();
        let mut cycle = crate::render::canvas::quota_cycle::QuotaCycle::default();
        let mut transport: Option<Box<dyn DisplayTransport>> = None;
        let mut last_reconnect = Instant::now() - RECONNECT_INTERVAL;
        let mut last_send = Instant::now() - KEEPALIVE_INTERVAL;
        let mut media = DecodedMedia::solid(640, 480, [18, 21, 28, 255]);
        let mut frame_index: usize = 0;
        let mut last_encoded: Option<Vec<u8>> = None;
        let mut media_error = None;
        let mut cached_contrast: Vec<ContrastReport> = Vec::new();
        let mut prev_screen_off = false;
        let mut previous_profile = None;
        let mut next_frame = Instant::now();
        let mut next_clock_frame = next_frame;
        let mut last_preview_emit = next_frame - PREVIEW_EMIT_INTERVAL;
        let mut contrast_theme_signature: Option<(String, usize)> = None;
        let mut cached_overlay: Option<(u32, u32, tiny_skia::Pixmap)> = None;
        let mut last_carousel_switch = Instant::now();
        let mut carousel_idx: usize = 0;
        let mut override_theme_cache: Option<(String, Theme)> = None;
        let mut prev_effective_theme_id = String::new();
        let mut smoothed_values: std::collections::HashMap<String, f32> =
            std::collections::HashMap::new();
        let mut last_smooth_tick = Instant::now();
        let started_at = Instant::now();

        loop {
            if crate::session::io_paused() {
                if transport.take().is_some() {
                    last_encoded = None;
                    last_reconnect = Instant::now() - RECONNECT_INTERVAL;
                }
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                std::thread::park_timeout(Duration::from_millis(35));
                continue;
            }
            let tick_start = Instant::now();

            // 1. Try connecting to USB LCD if disconnected
            if !stopping.load(Ordering::Acquire)
                && transport.is_none()
                && last_reconnect.elapsed() >= RECONNECT_INTERVAL
            {
                last_reconnect = Instant::now();
                match open_any_display() {
                    Ok(disp) => {
                        let detected_id = disp.profile().id.clone();
                        tracing::info!(
                            "Connected Thermalright LCD: {} ({}x{})",
                            disp.profile().name,
                            disp.profile().width,
                            disp.profile().height
                        );
                        let app_state = app.state::<crate::commands::AppState>();
                        // Keep the same lock order as commands that save application settings.
                        if let (Ok(store), Ok(mut state)) = (app_state.store.lock(), shared.lock())
                        {
                            if state.settings.last_profile_id.as_deref()
                                != Some(detected_id.as_str())
                            {
                                state.settings.last_profile_id = Some(detected_id);
                                if let Err(error) = store.save_settings(&state.settings) {
                                    tracing::warn!("Could not save LCD profile: {error}");
                                }
                            }
                        }
                        transport = Some(disp);
                    }
                    Err(err) => {
                        if let Ok(mut st) = shared.lock() {
                            st.latest_status.connected = false;
                            st.latest_status.error = Some(err.to_string());
                        }
                    }
                }
            }

            // 2. Read current theme/settings snapshot
            let (
                theme,
                settings,
                paused,
                screen_off,
                frame_step,
                media_dirty,
                render_dirty,
                preview_dirty,
            ) = match shared.lock() {
                Ok(mut st) => {
                    let mut theme = st.active_theme.clone();
                    if let Some(layers) = &st.preview_layers {
                        theme.layers.clone_from(layers);
                    }
                    let preview_dirty = std::mem::take(&mut st.preview_dirty);
                    let dirty = st.media_dirty;
                    let r_dirty = st.render_dirty;
                    let step = st.frame_step;
                    st.media_dirty = false;
                    st.render_dirty = false;
                    st.frame_step = 0;
                    (
                        theme,
                        st.settings.clone(),
                        st.paused,
                        st.screen_off,
                        step,
                        dirty,
                        r_dirty,
                        preview_dirty,
                    )
                }
                Err(_) => break,
            };

            // Determine active display profile (manual override, live hardware, last detected, or fallback)
            let profile: DisplayProfile = settings
                .model_override_id
                .as_deref()
                .and_then(find_profile_by_id)
                .or_else(|| transport.as_ref().map(|t| t.profile().clone()))
                .or_else(|| {
                    settings
                        .last_profile_id
                        .as_deref()
                        .and_then(find_profile_by_id)
                })
                .unwrap_or_else(|| resolve_profile(7, 2));

            let rotation = (theme.rotation % 360 + profile.default_rotation % 360) % 360;
            let (width, height) = if matches!(rotation, 90 | 270) {
                (profile.height, profile.width)
            } else {
                (profile.width, profile.height)
            };

            if stopping.load(Ordering::Acquire) {
                if let Some(display) = transport
                    .as_mut()
                    .filter(|_| !screen_off && !crate::session::io_paused())
                {
                    let result = (|| {
                        let mut final_theme = theme;
                        final_theme.layers.retain(|layer| match layer {
                            Layer::SensorValue { sensor_id, .. }
                            | Layer::RingGauge { sensor_id, .. }
                            | Layer::BarGauge { sensor_id, .. } => !sensor_id.starts_with("ai."),
                            Layer::Music { .. } => false,
                            _ => true,
                        });
                        let background = media.frames[frame_index].decode_rgba()?;
                        let sensors = shared
                            .lock()
                            .map(|state| state.latest_sensors.clone())
                            .unwrap_or_default();
                        let canvas =
                            compose_frame(&background, width, height, &final_theme, &sensors)?;
                        let encoded =
                            encode_frame(&panel_frame(&canvas, rotation), profile.format)?;
                        display.send_encoded_frame(&profile, &encoded)
                    })();
                    match result {
                        Ok(()) => tracing::info!("Sent final LCD frame without AI widgets"),
                        Err(err) => tracing::warn!("Failed to send final LCD frame: {err}"),
                    }
                }
                break;
            }

            let editor_open = app.get_webview_window("main").is_some();

            // Smart automation: Game auto-switch, Theme Carousel, Night Mode, Idle Sleep
            let fullscreen_active = is_fullscreen_app_active();
            let mut theme = theme;
            let auto_theme_id: Option<String> = if !editor_open
                && settings.game_profile_enabled
                && fullscreen_active
                && settings
                    .game_theme_id
                    .as_deref()
                    .is_some_and(|id| !id.is_empty())
            {
                settings.game_theme_id.clone()
            } else if !editor_open
                && settings.carousel_enabled
                && settings.carousel_theme_ids.len() >= 2
            {
                let interval = Duration::from_secs(settings.carousel_interval_secs.max(5) as u64);
                if last_carousel_switch.elapsed() >= interval {
                    last_carousel_switch = Instant::now();
                    carousel_idx = (carousel_idx + 1) % settings.carousel_theme_ids.len();
                }
                settings
                    .carousel_theme_ids
                    .get(carousel_idx % settings.carousel_theme_ids.len())
                    .cloned()
            } else {
                None
            };

            if editor_open {
                override_theme_cache = None;
            }
            let editor_theme_id = theme.id.clone();
            if let Some(target_id) = auto_theme_id.filter(|id| id != &theme.id) {
                let cached = override_theme_cache
                    .as_ref()
                    .filter(|(id, _)| id == &target_id)
                    .map(|(_, t)| t.clone());
                if let Some(t) = cached {
                    theme = t;
                } else if let Ok(store) = app.state::<crate::commands::AppState>().store.lock() {
                    if let Ok(list) = store.list_themes() {
                        if let Some(found) = list.into_iter().find(|t| t.id == target_id) {
                            override_theme_cache = Some((target_id, found.clone()));
                            theme = found;
                        }
                    }
                }
            }
            let theme_switched = theme.id != prev_effective_theme_id;
            if theme_switched {
                cycle = Default::default();
                if let Ok(mut state) = shared.lock() {
                    state.automatic_layers =
                        (theme.id != editor_theme_id).then(|| theme.layers.clone());
                }
                prev_effective_theme_id = theme.id.clone();
            }

            let night_active = settings.night_mode_enabled
                && is_night_hour(settings.night_start_hour, settings.night_end_hour);
            let idle_sleep = settings.idle_sleep_minutes > 0
                && idle_seconds() >= u64::from(settings.idle_sleep_minutes) * 60;
            let screen_off =
                screen_off || idle_sleep || (night_active && settings.night_brightness == 0);
            if night_active && settings.night_brightness > 0 {
                theme.brightness = theme.brightness.min(settings.night_brightness);
            }

            // 3. Reload background media if theme background changed
            let bg_reloaded = media_dirty
                || theme_switched
                || media.frames.is_empty()
                || previous_profile.as_ref() != Some(&profile);
            previous_profile = Some(profile.clone());
            if bg_reloaded {
                (media, media_error) = load_background(
                    &theme.background,
                    profile.width,
                    profile.height,
                    theme.target_fps,
                );
                frame_index = 0;
                contrast_theme_signature = None;
            }
            if editor_open {
                let sig = (theme.id.clone(), theme.layers.len());
                if bg_reloaded || preview_dirty || contrast_theme_signature.as_ref() != Some(&sig) {
                    cached_contrast = compute_theme_contrast(&theme, &media);
                    contrast_theme_signature = Some(sig);
                }
            }

            // 4. Read latest sensors from dedicated background thread & smoothly interpolate hardware gauges
            let mut sensors = shared
                .lock()
                .map(|st| st.latest_sensors.clone())
                .unwrap_or_default();

            smoothed_values.retain(|id, _| sensors.get(id).is_some());
            let smooth_dt = last_smooth_tick.elapsed().as_secs_f32().clamp(0.016, 0.25);
            last_smooth_tick = Instant::now();
            let smooth_alpha = 1.0 - (-smooth_dt * 4.2).exp();
            let mut sensors_gliding = false;
            for reading in &mut sensors.readings {
                let is_hw = reading.id.starts_with("cpu.")
                    || reading.id.starts_with("gpu.")
                    || reading.id.starts_with("ram.")
                    || reading.id.starts_with("disk.")
                    || reading.id.starts_with("net.");
                if !is_hw
                    || !theme.layers.iter().any(|layer| {
                        matches!(layer,
                            Layer::SensorValue { sensor_id, .. } | Layer::RingGauge { sensor_id, .. }
                            | Layer::BarGauge { sensor_id, .. } if sensor_id == &reading.id)
                    })
                {
                    if is_hw { smoothed_values.remove(&reading.id); }
                    continue;
                }
                let target = reading.value;
                let current = smoothed_values.entry(reading.id.clone()).or_insert(target);
                let diff = target - *current;
                if diff.abs() < 0.25
                    || !diff.is_finite()
                    || screen_off
                    || (settings.throttle_on_fullscreen && fullscreen_active)
                {
                    sensors_gliding |= *current != target;
                    *current = target;
                } else {
                    *current += diff * smooth_alpha;
                    sensors_gliding = true;
                }
                reading.value = *current;
                if reading.id.starts_with("net.") {
                    reading.display_text = Some(format!("{:.1} МБ/с", reading.value.max(0.0)));
                }
            }

            let fullscreen_throttled = settings.throttle_on_fullscreen && fullscreen_active;
            let playing = !paused && !screen_off && media.is_animated() && !fullscreen_throttled;
            let clock_fading = !screen_off
                && !fullscreen_throttled
                && (sensors_gliding
                    || theme.layers.iter().any(|layer| {
                        matches!(layer, Layer::SensorValue { sensor_id, .. } if sensor_id == CLOCK_SENSOR_ID || sensor_id == "weather.temp")
                            || matches!(layer, Layer::AnalogClock { .. })
                            || matches!(layer, Layer::RingGauge { instrument: Some(i), hidden: false, sensor_id, .. }
                                if i.shape == crate::theme::InstrumentShape::Wave && i.detail > 0 && sensors.get(sensor_id).is_some())
                            || match layer {
                                Layer::SensorValue { sensor_id, .. }
                                | Layer::RingGauge { sensor_id, .. }
                                | Layer::BarGauge { sensor_id, .. }
                                    if sensor_id.starts_with("battery.") =>
                                {
                                    sensors
                                        .get(sensor_id)
                                        .and_then(|r| r.display_text.as_deref())
                                        .is_some_and(|t| t.contains('⚡'))
                                }
                                _ => false,
                            }
                    }));
            let should_advance = playing && !bg_reloaded && tick_start >= next_frame;
            if should_advance || frame_step != 0 {
                let delta = if frame_step != 0 { frame_step } else { 1 };
                frame_index = shifted_index(frame_index, delta, media.frames.len());
            }
            if bg_reloaded || should_advance || !playing {
                next_frame = tick_start
                    + Duration::from_millis(media.frames[frame_index].duration_ms.max(16) as u64);
            }
            if preview_dirty || render_dirty || bg_reloaded {
                boxes = measure_layers(&theme, &sensors, width, height);
                cycle.measure(&theme, &sensors, width, height);
            }
            let quota_tick = cycle.tick(started_at.elapsed().as_millis() as u64);
            theme
                .layers
                .retain(|l| !cycle.hidden.iter().any(|id| id == l.id()));
            let clock_tick = clock_fading && tick_start >= next_clock_frame;
            let needs_redraw = quota_tick
                || should_advance
                || clock_tick
                || preview_dirty
                || bg_reloaded
                || render_dirty
                || frame_step != 0
                || last_encoded.is_none();
            if (clock_tick || render_dirty || bg_reloaded) && clock_fading {
                next_clock_frame = tick_start + CLOCK_FRAME_INTERVAL;
            }

            if screen_off != prev_screen_off {
                prev_screen_off = screen_off;
                if let Some(disp) = transport.as_mut() {
                    let level = if screen_off { 0 } else { 100 };
                    if let Err(err) = disp.set_backlight(level) {
                        tracing::warn!("Hardware backlight command ({level}) failed: {err}");
                    }
                }
            }

            if screen_off {
                if render_dirty
                    || last_encoded.is_none()
                    || last_send.elapsed() >= KEEPALIVE_INTERVAL
                {
                    let black = image::RgbaImage::from_pixel(
                        profile.width,
                        profile.height,
                        image::Rgba([0, 0, 0, 255]),
                    );
                    if let Ok(encoded) = encode_frame(&black, profile.format) {
                        if let Some(disp) = transport.as_mut() {
                            let _ = disp.set_backlight(0);
                            if let Err(err) = disp.send_encoded_frame(&profile, &encoded) {
                                tracing::warn!("USB send failed while screen off: {err}");
                                transport = None;
                            } else {
                                last_send = Instant::now();
                            }
                        }
                        if render_dirty || last_encoded.is_none() {
                            let status = DisplayStatus {
                                connected: transport.is_some(),
                                model_name: profile.name.clone(),
                                width,
                                height,
                                fps: 0.0,
                                paused,
                                screen_off: true,
                                fullscreen_throttled: false,
                                error: if transport.is_some() {
                                    None
                                } else {
                                    Some("Экран 87AD:70DB не подключён".into())
                                },
                            };
                            if let Ok(mut st) = shared.lock() {
                                st.latest_status = status.clone();
                            }
                            if editor_open {
                                let preview_jpeg = if profile.format
                                    == crate::device::protocol::PixelFormat::Jpeg
                                {
                                    encoded.clone()
                                } else {
                                    encode_frame(&black, crate::device::protocol::PixelFormat::Jpeg)
                                        .unwrap_or_default()
                                };
                                let payload = PreviewPayload {
                                    boxes: boxes.clone(),
                                    hidden_quota_ids: cycle.hidden.clone(),
                                    media_error: media_error.clone(),
                                    jpeg_base64: base64::engine::general_purpose::STANDARD
                                        .encode(&preview_jpeg),
                                    frame_index,
                                    total_frames: media.frames.len().max(1),
                                    contrast: Vec::new(),
                                    status,
                                };
                                let _ = app.emit("preview-frame", &payload);
                                last_preview_emit = Instant::now();
                            }
                        }
                        last_encoded = Some(encoded);
                    }
                }
                std::thread::sleep(Duration::from_millis(80));
                continue;
            }

            if needs_redraw {
                // Avoid flashing zeroed/uninitialized sensors on the very first frame after startup
                if last_encoded.is_none()
                    && !sensors_ready.load(Ordering::Acquire)
                    && started_at.elapsed() < Duration::from_millis(1800)
                {
                    std::thread::park_timeout(Duration::from_millis(25));
                    continue;
                }
                let overlay_stale = quota_tick
                    || render_dirty
                    || preview_dirty
                    || bg_reloaded
                    || clock_tick
                    || cached_overlay
                        .as_ref()
                        .is_none_or(|(ow, oh, _)| *ow != width || *oh != height);
                if overlay_stale {
                    cached_overlay = render_overlay(width, height, &theme, &sensors, &cycle)
                        .ok()
                        .map(|pixmap| (width, height, pixmap));
                }
                let idx = frame_index % media.frames.len();
                let current_bg = &media.frames[idx];
                if let Ok(bg_rgba) = current_bg.decode_rgba() {
                    let composed = match &cached_overlay {
                        Some((_, _, overlay)) => {
                            compose_frame_with_overlay(&bg_rgba, width, height, &theme, overlay)
                        }
                        None => compose_frame(&bg_rgba, width, height, &theme, &sensors),
                    };
                    if let Ok(composed) = composed {
                        if let Ok(encoded) =
                            encode_frame(&panel_frame(&composed, rotation), profile.format)
                        {
                            // Send to USB LCD if connected
                            if let Some(disp) = transport.as_mut() {
                                if let Err(err) = disp.send_encoded_frame(&profile, &encoded) {
                                    if !crate::session::io_paused() {
                                        tracing::warn!("USB send failed, disconnecting: {err}");
                                    }
                                    transport = None;
                                } else {
                                    last_send = Instant::now();
                                }
                            }

                            let effective_fps = if playing {
                                theme.target_fps as f32
                            } else if clock_fading {
                                CLOCK_FRAME_INTERVAL.as_secs_f32().recip()
                            } else {
                                1.0
                            };

                            let status = DisplayStatus {
                                connected: transport.is_some(),
                                model_name: profile.name.clone(),
                                width,
                                height,
                                fps: effective_fps,
                                paused,
                                screen_off: false,
                                fullscreen_throttled,
                                error: if transport.is_some() {
                                    None
                                } else {
                                    Some("Экран 87AD:70DB не подключён".into())
                                },
                            };

                            if let Ok(mut st) = shared.lock() {
                                st.latest_status = status.clone();
                            }

                            let should_emit_preview = editor_open
                                && (quota_tick
                                    || preview_dirty
                                    || bg_reloaded
                                    || frame_step != 0
                                    || last_preview_emit.elapsed() >= PREVIEW_EMIT_INTERVAL);
                            if should_emit_preview {
                                // Emit JPEG preview to editor (if format was RGB565, encode preview as JPEG)
                                let preview_jpeg = if rotation == 0
                                    && profile.format == crate::device::protocol::PixelFormat::Jpeg
                                {
                                    encoded.clone()
                                } else {
                                    encode_frame(
                                        &composed,
                                        crate::device::protocol::PixelFormat::Jpeg,
                                    )
                                    .unwrap_or_default()
                                };
                                let payload = PreviewPayload {
                                    boxes: boxes.clone(),
                                    hidden_quota_ids: cycle.hidden.clone(),
                                    media_error: media_error.clone(),
                                    jpeg_base64: base64::engine::general_purpose::STANDARD
                                        .encode(&preview_jpeg),
                                    frame_index,
                                    total_frames: media.frames.len(),
                                    contrast: cached_contrast.clone(),
                                    status,
                                };
                                let _ = app.emit("preview-frame", &payload);
                                last_preview_emit = Instant::now();
                            }
                            last_encoded = Some(encoded);
                        }
                    }
                }
            } else if last_send.elapsed() >= KEEPALIVE_INTERVAL {
                // Keepalive: re-send last encoded frame so firmware never falls back to logo
                if let (Some(disp), Some(encoded)) = (transport.as_mut(), last_encoded.as_ref()) {
                    if let Err(err) = disp.send_encoded_frame(&profile, encoded) {
                        if !crate::session::io_paused() {
                            tracing::warn!("Keepalive failed, disconnecting: {err}");
                        }
                        transport = None;
                    } else {
                        last_send = Instant::now();
                    }
                }
            }

            // Sleep according to animation frame duration or snappy 35ms idle poll for instant UI drag feedback
            let idle = Duration::from_millis(35);
            let mut frame_delay = if playing {
                next_frame.saturating_duration_since(tick_start).min(idle)
            } else {
                idle
            };
            if clock_fading {
                frame_delay =
                    frame_delay.min(next_clock_frame.saturating_duration_since(tick_start));
            }

            if let Some(remaining) = frame_delay.checked_sub(tick_start.elapsed()) {
                std::thread::park_timeout(remaining);
            }
        }
        let _ = finished.send(());
    });
    shutdown_complete
}

fn layer_sensor_prefix(layer: &Layer, prefix: &str) -> bool {
    match layer {
        Layer::SensorValue { sensor_id, .. }
        | Layer::RingGauge { sensor_id, .. }
        | Layer::BarGauge { sensor_id, .. }
        | Layer::Sparkline { sensor_id, .. } => sensor_id.starts_with(prefix),
        _ => false,
    }
}

#[cfg(windows)]
fn is_night_hour(start_hour: u8, end_hour: u8) -> bool {
    let mut time = std::mem::MaybeUninit::uninit();
    let hour = unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(time.as_mut_ptr());
        time.assume_init().wHour as u8
    };
    in_hour_range(hour, start_hour, end_hour)
}

#[cfg(any(windows, test))]
fn in_hour_range(hour: u8, start_hour: u8, end_hour: u8) -> bool {
    if start_hour == end_hour {
        return false;
    }
    if start_hour > end_hour {
        hour >= start_hour || hour < end_hour
    } else {
        hour >= start_hour && hour < end_hour
    }
}

#[test]
fn night_intervals_handle_midnight_and_boundaries() {
    for h in 0..24 {
        assert_eq!(in_hour_range(h, 22, 7), !(7..22).contains(&h));
        assert_eq!(in_hour_range(h, 10, 16), (10..16).contains(&h));
        assert!(!in_hour_range(h, 8, 8));
    }
}

#[cfg(not(windows))]
fn is_night_hour(_start_hour: u8, _end_hour: u8) -> bool {
    false
}

#[cfg(windows)]
fn idle_seconds() -> u64 {
    #[repr(C)]
    struct LastInputInfo {
        cb_size: u32,
        dw_time: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount() -> u32;
    }
    unsafe {
        let mut lii = LastInputInfo {
            cb_size: std::mem::size_of::<LastInputInfo>() as u32,
            dw_time: 0,
        };
        if GetLastInputInfo(&mut lii) == 0 {
            return 0;
        }
        let elapsed_ms = GetTickCount().wrapping_sub(lii.dw_time);
        u64::from(elapsed_ms / 1000)
    }
}

#[cfg(not(windows))]
fn idle_seconds() -> u64 {
    0
}

fn shifted_index(current: usize, delta: i32, count: usize) -> usize {
    (current as i64 + i64::from(delta)).rem_euclid(count as i64) as usize
}

#[test]
fn frame_steps_wrap_from_displayed_frame() {
    assert_eq!(shifted_index(0, -1, 3), 2);
    assert_eq!(shifted_index(2, 1, 3), 0);
    assert_eq!(shifted_index(1, -4, 3), 0);
}

fn load_background(
    bg: &BackgroundSource,
    width: u32,
    height: u32,
    fps: u32,
) -> (DecodedMedia, Option<String>) {
    match bg {
        BackgroundSource::Solid { color } => (
            DecodedMedia::solid(width, height, parse_hex_color(color)),
            None,
        ),
        BackgroundSource::Media { path } | BackgroundSource::TrccZt { path } => {
            match load_media(&PathBuf::from(path), width, height, fps) {
                Ok(media) => (media, None),
                Err(err) => {
                    tracing::warn!("Failed to load background '{path}': {err}");
                    (
                        DecodedMedia::solid(width, height, [18, 21, 28, 255]),
                        Some(format!("{path}: {err}")),
                    )
                }
            }
        }
    }
}

fn compute_theme_contrast(theme: &Theme, media: &DecodedMedia) -> Vec<ContrastReport> {
    let sample_frames: Vec<_> = media
        .frames
        .iter()
        .step_by((media.frames.len() / 5).max(1))
        .filter_map(|f| f.decode_rgba().ok())
        .collect();

    theme
        .layers
        .iter()
        .filter(|layer| !layer.hidden())
        .filter_map(|layer| match layer {
            Layer::SensorValue {
                id,
                x,
                y,
                color,
                backdrop,
                ..
            } if !backdrop => Some(evaluate_region_contrast(
                id,
                color,
                &sample_frames,
                *x,
                *y,
                28,
            )),
            Layer::Text {
                id,
                x,
                y,
                color,
                backdrop,
                ..
            } if !backdrop => Some(evaluate_region_contrast(
                id,
                color,
                &sample_frames,
                *x,
                *y,
                24,
            )),
            _ => None,
        })
        .collect()
}

/// Detects whether a fullscreen game or video is currently covering the foreground monitor on Windows.
#[cfg(windows)]
fn is_fullscreen_app_active() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
    };

    // SAFETY: Win32 read-only window/monitor queries using properly initialized POD structs.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return false;
        }
        let mut win_rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut win_rect) == 0 {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_null() {
            return false;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        win_rect.left <= info.rcMonitor.left
            && win_rect.top <= info.rcMonitor.top
            && win_rect.right >= info.rcMonitor.right
            && win_rect.bottom >= info.rcMonitor.bottom
    }
}

#[cfg(not(windows))]
fn is_fullscreen_app_active() -> bool {
    false
}
