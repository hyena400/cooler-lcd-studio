use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindowBuilder};

use crate::engine::EngineSharedState;

/// Sets up the Windows system tray icon and menu.
/// When the editor window is closed, WebView2 is destroyed to free 100% of UI RAM;
/// clicking the tray icon recreates the editor window on demand.
pub fn setup_tray(
    app: &AppHandle,
    engine: Arc<Mutex<EngineSharedState>>,
    explicit_quit: Arc<AtomicBool>,
) -> tauri::Result<()> {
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

    let menu = Menu::with_items(app, &[&show_item, &screen_item, &pause_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Cooler LCD Studio")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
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
