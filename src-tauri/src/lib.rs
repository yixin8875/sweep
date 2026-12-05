mod cli;
mod commands;
mod paths;
mod state;
mod task;
mod tray;
mod types;

use tauri::{Emitter, Manager, WindowEvent};

use state::AppState;

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(AppState::new(&handle));
            tray::create_tray(&handle)?;
            tray::create_tray_window(&handle)?;

            if let Some(main) = app.get_webview_window("main") {
                let _ = main.center();
                let _ = main.show();
                let _ = main.set_focus();
            }

            if std::env::var("SWEEP_SHOW_TRAY").ok().as_deref() == Some("1") {
                tray::toggle_tray(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                if window.label() != "main" {
                    return;
                }
                let state = window.state::<AppState>();
                if !state.is_quitting() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            WindowEvent::Resized(_) => {
                if window.label() != "main" {
                    return;
                }
                if let Ok(maximized) = window.is_maximized() {
                    let _ = window.emit("window:maximized", maximized);
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::window_is_maximized,
            commands::app_cli_info,
            commands::app_version,
            commands::app_open_external,
            commands::app_hide,
            commands::app_quit,
            commands::clean_preview_start,
            commands::clean_preview_cancel,
            commands::clean_run,
            commands::clean_cancel,
            commands::software_list,
            commands::software_uninstall,
            commands::software_updates,
            commands::software_startups,
            commands::software_toggle_startup,
            commands::optimize_run,
            commands::optimize_cancel,
            commands::analyze_scan,
            commands::analyze_disk,
            commands::analyze_trash,
            commands::analyze_open,
            commands::analyze_reveal,
            commands::status_start,
            commands::status_stop,
            commands::status_hardware,
            commands::status_process_icons,
            commands::status_kill,
            commands::tray_stats,
            commands::tray_set_keep_awake,
            commands::tray_keep_awake,
            commands::tray_hide,
            commands::tray_clean_screen,
            commands::tray_close_clean_screen,
            commands::tray_open_main,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Sweep");

    app.run(|_app, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event {
            tray::show_main(_app);
        }
    });
}
