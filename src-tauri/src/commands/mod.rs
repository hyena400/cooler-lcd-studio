use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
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
    if eng.active_theme.id == theme_id {
        let replacement = themes
            .first()
            .ok_or_else(|| AppError::Theme("no replacement theme".into()))?;
        let mut settings = eng.settings.clone();
        settings.active_theme_id = replacement.id.clone();
        store.save_settings(&settings)?;
        eng.settings = settings;
        eng.active_theme = replacement.clone();
        eng.preview_layers = None;
        eng.media_dirty = true;
        eng.render_dirty = true;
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
pub async fn search_gifs(query: String) -> AppResult<Vec<GifResult>> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            use std::process::{Command, Stdio};
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let q = query.trim().to_string();
            if q.is_empty() {
                return Ok(Vec::new());
            }
            let script = r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$q = [Uri]::EscapeDataString($env:GIF_QUERY)
$resp = Invoke-RestMethod -Uri "https://g.tenor.com/v1/search?q=$q&key=LIVDSRZULELA&limit=12&media_filter=minimal" -TimeoutSec 10
$items = @()
foreach ($r in $resp.results) {
    $m = $r.media[0]
    $gif = if ($m.gif.url) { $m.gif.url } elseif ($m.tinygif.url) { $m.tinygif.url } else { $null }
    $prev = if ($m.tinygif.url) { $m.tinygif.url } else { $gif }
    if ($gif) {
        $items += [ordered]@{
            id = [string]$r.id
            title = if ($r.content_description) { [string]$r.content_description } else { "GIF" }
            preview_url = [string]$prev
            gif_url = [string]$gif
        }
    }
}
ConvertTo-Json -InputObject $items -Compress
"#;
            let output = Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    script,
                ])
                .env("GIF_QUERY", q)
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(AppError::Io)?;
            if !output.status.success() {
                return Err(AppError::Theme("Не удалось загрузить GIF из Tenor".into()));
            }
            let raw = String::from_utf8_lossy(&output.stdout);
            let trimmed = raw.trim().trim_start_matches('\u{feff}');
            if trimmed.is_empty() || trimmed == "null" {
                return Ok(Vec::new());
            }
            #[derive(serde::Deserialize)]
            struct RawGif {
                id: String,
                title: String,
                preview_url: String,
                gif_url: String,
            }
            let list: Vec<RawGif> = serde_json::from_str(trimmed)
                .map_err(|e| AppError::Theme(format!("Ошибка ответа GIF: {e}")))?;
            Ok(list
                .into_iter()
                .map(|g| GifResult {
                    id: g.id,
                    title: g.title,
                    preview_url: g.preview_url,
                    gif_url: g.gif_url,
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
            let script = r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Invoke-WebRequest -Uri $env:GIF_URL -OutFile $env:GIF_OUT -UseBasicParsing -TimeoutSec 30
"#;
            let out = Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    script,
                ])
                .env("GIF_URL", &url)
                .env("GIF_OUT", &dest_clone)
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(AppError::Io)?;
            if !out.status.success() {
                return Err(AppError::Theme("Не удалось скачать GIF".into()));
            }
            Ok(())
        })
        .await
        .map_err(|e| AppError::Theme(e.to_string()))??;
    }

    Ok(dest.to_string_lossy().into_owned())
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
