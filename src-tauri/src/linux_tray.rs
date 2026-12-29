use super::{build_standard_tray, restore_main_window};
use ksni::{menu::StandardItem, MenuItem, Tray, TrayMethods};
use tauri::{AppHandle, Manager};

struct LinuxTray {
    show: Box<dyn Fn() + Send>,
    quit: Box<dyn Fn() + Send>,
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        "termping".into()
    }

    fn title(&self) -> String {
        "TermPing".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let image = tauri::include_image!("./icons/32x32.png");
        let mut data = image.rgba().to_vec();
        for pixel in data.chunks_exact_mut(4) {
            pixel.rotate_right(1); // RGBA to StatusNotifierItem's network-order ARGB
        }
        vec![ksni::Icon {
            width: image.width() as i32,
            height: image.height() as i32,
            data,
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        (self.show)();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Show".into(),
                activate: Box::new(|tray: &mut Self| (tray.show)()),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| (tray.quit)()),
                ..Default::default()
            }
            .into(),
        ]
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_activation_and_menu_show_restore_the_window() {
        let (send, recv) = std::sync::mpsc::channel();
        let quit = send.clone();
        let mut tray = LinuxTray {
            show: Box::new(move || send.send("show").unwrap()),
            quit: Box::new(move || quit.send("quit").unwrap()),
        };
        tray.activate(10, 20);
        for item in tray.menu() {
            if let MenuItem::Standard(item) = item {
                (item.activate)(&mut tray);
            }
        }
        assert_eq!(
            recv.try_iter().collect::<Vec<_>>(),
            ["show", "show", "quit"]
        );
        assert_eq!(tray.icon_pixmap()[0].data.len(), 32 * 32 * 4);
    }
}
