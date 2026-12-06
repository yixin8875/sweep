mod autostart;
mod cli;
mod commands;
mod leftovers;
mod native;
mod paths;
mod prefs;
mod state;
mod task;
mod tray;
mod types;
mod updater;

use tauri::{Emitter, Manager, WindowEvent};

use state::AppState;
use types::WindowPlacement;

/// A saved position is only reused when part of the window would land on a
/// currently attached monitor. Otherwise a disconnected display could hide the
/// whole window off-screen.
fn placement_is_reachable(window: &tauri::WebviewWindow, placement: &WindowPlacement) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return true;
    };
    if monitors.is_empty() {
        return true;
    }
    let x = i64::from(placement.x);
    let y = i64::from(placement.y);
    monitors.iter().any(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        let left = i64::from(position.x);
        let top = i64::from(position.y);
        let right = left + i64::from(size.width);
        let bottom = top + i64::from(size.height);
        // Require a draggable strip of the title bar to remain visible.
        x + 120 > left && x < right - 80 && y + 40 > top && y < bottom - 20
    })
}

fn remember_window(window: &tauri::Window, force: bool) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let placement = WindowPlacement {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    window
        .state::<AppState>()
        .save_window(window.app_handle(), placement, force);
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(AppState::new(&handle));
            tray::create_tray(&handle)?;
            tray::create_tray_window(&handle)?;

            // Autostart passes --hidden so the app starts in the tray.
            let hidden = std::env::args().any(|arg| arg == "--hidden");
            let placement = app.state::<AppState>().window_placement();
            if let Some(main) = app.get_webview_window("main") {
                match placement {
                    Some(placement) if placement_is_reachable(&main, &placement) => {
                        let _ = main
                            .set_position(tauri::PhysicalPosition::new(placement.x, placement.y));
                        let _ = main
                            .set_size(tauri::PhysicalSize::new(placement.width, placement.height));
                    }
                    _ => {
                        let _ = main.center();
                    }
                }
                if !hidden {
                    let _ = main.show();
                    let _ = main.set_focus();
                }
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
                remember_window(window, true);
                if !state.is_quitting() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            WindowEvent::Moved(_) => {
                if window.label() == "main" {
                    remember_window(window, false);
                }
            }
            WindowEvent::Resized(_) => {
                if window.label() != "main" {
                    return;
                }
                remember_window(window, false);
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
            commands::software_upgrade,
            commands::software_upgrade_all,
            commands::software_cancel_upgrade,
            commands::software_leftovers,
            commands::software_trash_leftovers,
            commands::software_remove_registry,
            commands::software_startups,
            commands::software_toggle_startup,
            commands::optimize_run,
            commands::optimize_cancel,
            commands::app_platform,
            commands::analyze_scan,
            commands::analyze_cancel,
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
            commands::tray_open_clean,
            commands::settings_get,
            commands::settings_save,
            commands::app_permissions,
            commands::app_open_privacy_settings,
            commands::pick_folder,
            commands::whitelist_get,
            commands::whitelist_add,
            commands::whitelist_remove,
            commands::app_history,
            commands::app_history_export,
            commands::app_data_dir,
            commands::app_open_data_dir,
            commands::app_diagnostics,
            commands::app_export_diagnostics,
            updater::app_update_check,
            updater::app_update_install,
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
