use serde_json::json;
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

use crate::{cli, state::AppState};

const TRAY_WIDTH: f64 = 330.0;
const TRAY_MAX_HEIGHT: f64 = 812.0;

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let icon_name = if cfg!(target_os = "macos") {
        "trayTemplate.png"
    } else {
        "tray.png"
    };
    let icon_path = cli::resources_dir(app).join(icon_name);
    let icon = Image::from_path(&icon_path)
        .ok()
        .or_else(|| app.default_window_icon().cloned())
        .ok_or_else(|| tauri::Error::AssetNotFound("tray icon".into()))?;

    let open = MenuItem::with_id(app, "open", "打开 Sweep", true, None::<&str>)?;
    let panel = MenuItem::with_id(app, "panel", "状态面板", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &panel, &quit])?;

    let tray = TrayIconBuilder::with_id("main-tray")
        .tooltip("Sweep")
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "panel" => toggle_tray(app),
            "quit" => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_tray(tray.app_handle());
            }
        });
    #[cfg(target_os = "macos")]
    let tray = tray.icon_as_template(true);
    tray.build(app)?;
    Ok(())
}

pub fn create_tray_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    if let Some(window) = app.get_webview_window("tray") {
        return Ok(window);
    }
    let window =
        WebviewWindowBuilder::new(app, "tray", WebviewUrl::App("index.html?route=tray".into()))
            .title("Sweep")
            .inner_size(TRAY_WIDTH, TRAY_MAX_HEIGHT)
            .min_inner_size(TRAY_WIDTH, 420.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .shadow(true)
            .build()?;

    let handle = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let _ = handle.hide();
            let _ = handle.app_handle().emit("tray:hidden", ());
        }
    });
    Ok(window)
}

pub fn toggle_tray(app: &AppHandle) {
    let window = match app.get_webview_window("tray") {
        Some(window) => window,
        None => match create_tray_window(app) {
            Ok(window) => window,
            Err(_) => return,
        },
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        let _ = app.emit("tray:hidden", ());
        return;
    }
    position_tray(&window);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = app.emit("tray:shown", ());
}

fn position_tray(window: &tauri::WebviewWindow) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let logical_height = ((area.size.height as f64 / scale) - 24.0).clamp(420.0, TRAY_MAX_HEIGHT);
    let _ = window.set_size(LogicalSize::new(TRAY_WIDTH, logical_height));
    let width = (TRAY_WIDTH * scale).round() as i32;
    let height = (logical_height * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = area.position.x + area.size.width as i32 - width - margin;
    // macOS panel drops from the menu bar (top-right); Windows keeps the
    // familiar bottom-right flyout above the taskbar.
    let y = if cfg!(target_os = "macos") {
        area.position.y + margin
    } else {
        area.position.y + area.size.height as i32 - height - margin
    };
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

pub fn request_quit(app: &AppHandle) {
    let active = app
        .try_state::<AppState>()
        .and_then(|state| state.tasks.active());
    if let Some(kind) = active {
        // Never drop a running cleaner without asking: show the main window
        // and let the renderer confirm before cancelling and exiting.
        show_main(app);
        let _ = app.emit("app:quit-requested", json!({ "kind": kind }));
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.set_quitting();
    }
    app.exit(0);
}

pub fn hide_tray(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("tray") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
            let _ = app.emit("tray:hidden", ());
        }
    }
}

pub fn show_main(app: &AppHandle) {
    hide_tray(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn show_clean_screen(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("cleanscreen") {
        let _ = window.show();
        let _ = window.set_focus();
        hide_tray(app);
        return Ok(());
    }
    // Build the overlay first: hiding the tray webview that issued the invoke
    // can swallow the command's response before it reaches the renderer.
    let window = WebviewWindowBuilder::new(
        app,
        "cleanscreen",
        WebviewUrl::App("index.html?route=cleanscreen".into()),
    )
    .title("Sweep Clean")
    .fullscreen(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .visible(true)
    .build()
    .map_err(|error| error.to_string())?;
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    hide_tray(app);
    Ok(())
}

pub fn close_clean_screen(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("cleanscreen") {
        let _ = window.close();
    }
}
