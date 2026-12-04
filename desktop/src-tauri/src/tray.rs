// Quple on macOS is both a Dock app and a menu bar extra: closing the main
// window only hides it, so Quple stays running (and keeps polling, so calls
// still ring), and the Q in the menu bar or the Dock icon brings it back.
// Quit Quple (here or ⌘Q) quits.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};

const OPEN_ID: &str = "tray-open";
const QUIT_ID: &str = "tray-quit";

/// Adds the menu bar item, and makes closing the main window hide it.
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN_ID, "Open Quple", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit Quple", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;

    // A template image: macOS draws it in the menu bar's own colour.
    // Rendered from design/icon/quple-menubar.svg.
    TrayIconBuilder::with_id("quple")
        .icon(Image::from_bytes(include_bytes!("../icons/menubar@2x.png"))?)
        .icon_as_template(true)
        .tooltip("Quple")
        .menu(&menu)
        // Clicking the Q opens Quple; its menu is a right-click away.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_ID => crate::show_main(app),
            QUIT_ID => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::show_main(tray.app_handle());
            }
        })
        .build(app)?;

    if let Some(main) = app.get_webview_window("main") {
        let window = main.clone();
        main.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        });
    }
    Ok(())
}
