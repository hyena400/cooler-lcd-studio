use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};

use crate::engine::EngineSharedState;
use crate::updater::UpdateInfo;

#[derive(Default)]
pub struct TrayUpdateState {
    pub pending: Mutex<Option<UpdateInfo>>,
    pub notified_version: Mutex<Option<String>>,
    pub installing: AtomicBool,
}

fn build_tray_menu(app: &AppHandle, update_version: Option<&str>) -> tauri::Result<Menu<tauri::Wry>> {
    let show_item = MenuItem::with_id(app, "show", "Открыть редактор", true, None::<&str>)?;
    let screen_item = MenuItem::with_id(
        app,
        "toggle_screen",
        "Выключить / Включить экран",
        true,
        None::<&str>,
    )?;
    let pause_item = MenuItem::with_id(app, "pause", "Пауза / Продолжить", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;

    if let Some(version) = update_version {
        let update_item = MenuItem::with_id(
            app,
            "install_update",
            format!("Обновить до {version}"),
            true,
            None::<&str>,
        )?;
        Menu::with_items(
            app,
            &[&update_item, &show_item, &screen_item, &pause_item, &quit_item],
        )
    } else {
        Menu::with_items(app, &[&show_item, &screen_item, &pause_item, &quit_item])
    }
}

/// Sets up the Windows system tray icon and menu.
/// When the editor window is closed, WebView2 is destroyed to free 100% of UI RAM;
/// clicking the tray icon recreates the editor window on demand.
pub fn setup_tray(
    app: &AppHandle,
    engine: Arc<Mutex<EngineSharedState>>,
    explicit_quit: Arc<AtomicBool>,
) -> tauri::Result<()> {
    let menu = build_tray_menu(app, None)?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Cooler LCD Studio")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
            "install_update" => trigger_tray_update_install(app_handle.clone()),
            "show" => show_or_recreate_main_window(app_handle),
            "toggle_screen" => {
                let next_settings = engine.lock().ok().map(|mut eng| {
                    eng.screen_off = !eng.screen_off;
                    eng.settings.screen_off = eng.screen_off;
                    eng.render_dirty = true;
                    eng.settings.clone()
                });
                if let Some(settings) = next_settings {
                    if let Ok(store) = app_handle.state::<crate::commands::AppState>().store.lock()
                    {
                        let _ = store.save_settings(&settings);
                    }
                }
            }
            "pause" => {
                let next_settings = engine.lock().ok().map(|mut eng| {
                    eng.paused = !eng.paused;
                    eng.settings.paused = eng.paused;
                    eng.render_dirty = true;
                    eng.settings.clone()
                });
                if let Some(settings) = next_settings {
                    if let Ok(store) = app_handle.state::<crate::commands::AppState>().store.lock()
                    {
                        let _ = store.save_settings(&settings);
                    }
                }
            }
            "quit" => {
                explicit_quit.store(true, Ordering::SeqCst);
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_or_recreate_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

/// Updates the tray menu/tooltip, notifies the frontend, and pops up a clickable Windows
/// notification above the system tray to download and install the new release.
pub fn notify_update_available(app: &AppHandle, info: UpdateInfo) {
    let version = info.latest_version.clone();
    let state = app.state::<TrayUpdateState>();
    if let Ok(mut pending) = state.pending.lock() {
        *pending = Some(info.clone());
    }
    let already_notified = state
        .notified_version
        .lock()
        .ok()
        .map(|mut slot| {
            if slot.as_deref() == Some(version.as_str()) {
                true
            } else {
                *slot = Some(version.clone());
                false
            }
        })
        .unwrap_or(false);
    if already_notified {
        return;
    }

    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Ok(menu) = build_tray_menu(app, Some(&version)) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(format!(
            "Cooler LCD Studio — доступно обновление {version}"
        )));
    }

    let _ = app.emit("update-available", &info);

    let app_for_click = app.clone();
    crate::updater::show_tray_notification(
        &format!("Доступно обновление {version}"),
        "Нажмите на уведомление, чтобы скачать и установить новую версию Cooler LCD Studio.",
        false,
        Some(move || {
            trigger_tray_update_install(app_for_click);
        }),
    );
}

/// Downloads and installs the pending GitHub update from a tray notification or tray menu click.
pub fn trigger_tray_update_install(app: AppHandle) {
    let update_state = app.state::<TrayUpdateState>();
    let info = update_state
        .pending
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    let Some(info) = info else {
        return;
    };
    let Some(download_url) = info.download_url else {
        return;
    };
    if update_state
        .installing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let version = info.latest_version;
    let asset_name = info.asset_name;
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(format!(
            "Cooler LCD Studio — загрузка обновления {version}…"
        )));
    }

    let _ = std::thread::Builder::new()
        .name("tray-update-install".into())
        .spawn(move || {
            match crate::updater::download_and_schedule_install(
                &download_url,
                asset_name.as_deref(),
            ) {
                Ok(()) => {
                    app.state::<crate::commands::AppState>()
                        .explicit_quit
                        .store(true, Ordering::SeqCst);
                    app.exit(0);
                }
                Err(err) => {
                    app.state::<TrayUpdateState>()
                        .installing
                        .store(false, Ordering::SeqCst);
                    tracing::warn!("Tray update install failed: {err}");
                    crate::updater::show_tray_notification::<fn()>(
                        "Не удалось установить обновление",
                        &err.to_string(),
                        true,
                        None,
                    );
                }
            }
        });
}

pub fn show_or_recreate_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }

    // Recreate the WebView2 window from tauri.conf.json when reopened from tray
    if let Some(cfg) = app.config().app.windows.first() {
        if let Ok(win_builder) = WebviewWindowBuilder::from_config(app, cfg) {
            #[cfg(windows)]
            let win_builder =
                win_builder.additional_browser_args("--disable-gpu --disable-gpu-compositing");
            if let Ok(win) = win_builder.build() {
                let _ = win.set_focus();
            }
        }
    }
}
