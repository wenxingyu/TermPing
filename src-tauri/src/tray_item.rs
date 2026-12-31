use ksni::{menu::StandardItem, MenuItem, Tray};

pub(crate) struct LinuxTray {
    pub(crate) show: Box<dyn Fn() + Send>,
    pub(crate) quit: Box<dyn Fn() + Send>,
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        "termping".into()
    }

    fn title(&self) -> String {
        "TermPing".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let icon = include_bytes!("../icons/32x32.png");
        let mut reader = png::Decoder::new(std::io::Cursor::new(icon))
            .read_info()
            .unwrap();
        let mut data = vec![0; 32 * 32 * 4];
        let image = reader.next_frame(&mut data).unwrap();
        for pixel in data.chunks_exact_mut(4) {
            pixel.rotate_right(1); // RGBA to StatusNotifierItem's network-order ARGB
        }
        vec![ksni::Icon {
            width: image.width as i32,
            height: image.height as i32,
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
