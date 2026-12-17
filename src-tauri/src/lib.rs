pub mod ai_layout;
pub mod commands;
pub mod device;
pub mod engine;
pub mod error;
pub mod media;
#[cfg(windows)]
mod quota_sync;
pub mod render;
pub mod sensors;
mod session;
pub mod theme;
pub mod tray;
pub mod updater;

pub(crate) fn installed_file(path: impl AsRef<std::path::Path>) -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let file = executable.parent()?.join(path);
    file.is_file().then_some(file)
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

use crate::commands::{
    apply_theme, auto_layout_widgets, check_for_updates, delete_theme, download_gif_background, export_theme,
    get_bootstrap_state, get_diagnostics, import_background_media, import_theme_json,
    import_trcc_theme, install_update, preview_layers, refresh_wireless_batteries,
    relaunch_as_admin, search_gifs, search_weather_cities, set_paused, set_screen_off, step_frame, stop_trcc,
    update_settings, AppState,
};
use crate::engine::{spawn_engine, EngineSharedState};
use crate::theme::{Theme, ThemeStore};
use crate::tray::{setup_tray, TrayUpdateState};

#[cfg(all(not(debug_assertions), dev))]
compile_error!("Release build cannot use devUrl (localhost:5173); enable custom-protocol feature.");

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "cooler_lcd_studio_lib=info".into()),
        )
        .init();

    let stopping = Arc::new(AtomicBool::new(false));
    let stopping_for_setup = Arc::clone(&stopping);
    let lcd_shutdown = Arc::new(Mutex::new(None));
    let lcd_shutdown_for_setup = Arc::clone(&lcd_shutdown);
    let explicit_quit = Arc::new(AtomicBool::new(false));
    let quit_for_setup = Arc::clone(&explicit_quit);
    let quit_for_run = Arc::clone(&explicit_quit);
    let engine_holder: Arc<Mutex<Option<Arc<Mutex<EngineSharedState>>>>> =
        Arc::new(Mutex::new(None));
    let engine_for_setup = Arc::clone(&engine_holder);
    let engine_for_run = Arc::clone(&engine_holder);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--minimized") {
                crate::tray::show_or_recreate_main_window(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("thermalright-lcd"));
            let quota_file = data_dir.join("ai_quota.json");
            let store = ThemeStore::new(data_dir).expect("failed to initialize theme store");
            let mut settings = store.load_settings().unwrap_or_default();
            let themes = store
                .list_themes()
                .unwrap_or_else(|_| vec![Theme::default_starter()]);
            let active_theme = themes
                .iter()
                .find(|t| t.id == settings.active_theme_id)
                .cloned()
                .unwrap_or_else(|| themes[0].clone());

            settings.active_theme_id = active_theme.id.clone();
            let auto_check_updates = settings.auto_check_updates;
            let engine_shared =
                Arc::new(Mutex::new(EngineSharedState::new(active_theme, settings)));

            if let Ok(mut slot) = engine_for_setup.lock() {
                *slot = Some(Arc::clone(&engine_shared));
            }

            app.manage(TrayUpdateState::default());
            setup_tray(app.handle(), Arc::clone(&engine_shared), quit_for_setup)?;
            #[cfg(windows)]
            quota_sync::spawn(
                quota_file.clone(),
                Arc::clone(&stopping_for_setup),
                Arc::clone(&engine_shared),
            );
            app.manage(AppState {
                store: Mutex::new(store),
                engine: Arc::clone(&engine_shared),
                explicit_quit: Arc::clone(&explicit_quit),
            });

            if auto_check_updates {
                let app_for_update = app.handle().clone();
                let stopping_for_update = Arc::clone(&stopping_for_setup);
                let _ = std::thread::Builder::new()
                    .name("startup-update-check".into())
                    .spawn(move || {
                        for _ in 0..12 {
                            if stopping_for_update.load(Ordering::Acquire) {
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                        if stopping_for_update.load(Ordering::Acquire) {
                            return;
                        }
                        match crate::updater::check_for_updates() {
                            Ok(info) if info.update_available && info.download_url.is_some() => {
                                crate::tray::notify_update_available(&app_for_update, info);
                            }
                            Ok(_) => {}
                            Err(err) => {
                                tracing::debug!("Startup GitHub update check failed: {err}");
                            }
                        }
                    });
            }

            #[cfg(windows)]
            session::watch(app.handle().clone(), Arc::clone(&stopping_for_setup));

            let finished = spawn_engine(
                app.handle().clone(),
                Arc::clone(&engine_shared),
                quota_file,
                stopping_for_setup,
            );
            *lcd_shutdown_for_setup
                .lock()
                .expect("display shutdown lock") = Some(finished);

            if !std::env::args_os().any(|arg| arg == "--minimized") {
                let cfg = &app.config().app.windows[0];
                let builder = tauri::WebviewWindowBuilder::from_config(app, cfg)?;
                #[cfg(windows)]
                let builder =
                    builder.additional_browser_args("--disable-gpu --disable-gpu-compositing");
                builder.build()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            preview_layers,
            apply_theme,
            auto_layout_widgets,
            delete_theme,
            set_paused,
            set_screen_off,
            step_frame,
            relaunch_as_admin,
            update_settings,
            import_trcc_theme,
            import_background_media,
            export_theme,
            import_theme_json,
            search_gifs,
            search_weather_cities,
            download_gif_background,
            get_diagnostics,
            refresh_wireless_batteries,
            stop_trcc,
            check_for_updates,
            install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Cooler LCD Studio");

    // Keep the Rust LCD daemon running when the WebView2 editor window is closed to tray,
    // freeing 100% of WebView2 RAM until the user reopens the editor from the tray icon.
    app.run(move |_app_handle, event| {
        if matches!(event, RunEvent::Exit) {
            stopping.store(true, Ordering::Release);
            let finished = lcd_shutdown.lock().ok().and_then(|mut slot| slot.take());
            if let Some(finished) = finished.filter(|_| !session::is_ending()) {
                let _ = finished.recv_timeout(std::time::Duration::from_secs(3));
            }
        }
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_some() || quit_for_run.load(Ordering::SeqCst) || session::is_ending() {
                return;
            }
            let stay_in_tray = engine_for_run
                .lock()
                .ok()
                .and_then(|slot| slot.as_ref().cloned())
                .and_then(|eng| eng.lock().ok().map(|st| st.settings.minimize_to_tray))
                .unwrap_or(true);

            if stay_in_tray {
                api.prevent_exit();
            }
        }
    });
}
