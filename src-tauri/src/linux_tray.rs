use super::{build_standard_tray, restore_main_window, tray_item::LinuxTray};
use ksni::TrayMethods;
use tauri::{AppHandle, Manager};

pub(super) fn available(app: &AppHandle) -> bool {
    app.try_state::<ksni::Handle<LinuxTray>>()
        .is_some_and(|handle| !handle.is_closed())
}

pub(super) fn install(app: AppHandle) {
    // Tauri's Linux tray provides a menu but no primary click events.
    // Register on the session bus off the GTK thread, with only one tray owner.
    let show = app.clone();
    let quit = app.clone();
    let tray = LinuxTray {
        show: Box::new(move || restore_main_window(&show)),
        quit: Box::new(move || quit.exit(0)),
    };
    tauri::async_runtime::spawn(async move {
        match tray.spawn().await {
            Ok(handle) => {
                app.manage(handle);
            }
            Err(error) => {
                eprintln!("StatusNotifierItem unavailable, using tray menu: {error}");
                let fallback = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Err(error) = build_standard_tray(&fallback) {
                        eprintln!("Tray unavailable: {error}");
                        restore_main_window(&fallback);
                    }
                });
            }
        }
    });
}
