// Linux-only companion. Share the desktop lease and tray menu without linking GTK or WebKit.
#[cfg(target_os = "linux")]
mod linux_exec;
#[cfg(target_os = "linux")]
#[allow(dead_code, unused_imports)]
mod service;
#[cfg(target_os = "linux")]
mod tray_item;

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use std::{env, process::Command};
    let watch = env::args()
        .nth(2)
        .filter(|_| env::args().nth(1).as_deref() == Some("--resume-watch"))
        .ok_or_else(|| std::io::Error::other("Missing desktop watch state"))?;
    linux_exec::reap_inherited_children();
    let mut desktop = Command::new(env::current_exe()?.with_file_name("termping-desktop"));
    match resident::run(&watch) {
        Ok(resident::Action::Quit) => return Ok(()),
        Ok(resident::Action::Show) => {
            desktop.args(["--show-window", "--resume-watch", &watch]);
        }
        Err(error) => {
            eprintln!("Lightweight tray unavailable: {error}");
            desktop.args([
                "--silent-start",
                "--resume-watch",
                &watch,
                "--tray-fallback",
            ]);
        }
    }
    Err(linux_exec::replace(desktop))
}

#[cfg(target_os = "linux")]
mod resident {
    use super::{service::DesktopService, tray_item::LinuxTray};
    use ksni::blocking::TrayMethods;
    use std::{sync::mpsc, time::Duration};

    pub enum Action {
        Show,
        Quit,
    }

    // Match tauri-plugin-single-instance so launching the app from the
    // desktop while hidden wakes this session rather than creating another.
    struct Instance(mpsc::Sender<Action>);

    #[zbus::interface(name = "org.SingleInstance.DBus")]
    impl Instance {
        fn execute_callback(&self, _argv: Vec<String>, _cwd: String) {
            let _ = self.0.send(Action::Show);
        }
    }

    pub fn run(watch: &str) -> Result<Action, Box<dyn std::error::Error>> {
        let runtime = DesktopService::system()?;
        if !runtime.resume_watch(watch) {
            return Err("Invalid watch state".into());
        }
        let (tx, rx) = mpsc::channel();
        let _instance = zbus::blocking::connection::Builder::session()?
            .name("io.github.wenxingyu.termping.SingleInstance")?
            .serve_at(
                "/io/github/wenxingyu/termping/SingleInstance",
                Instance(tx.clone()),
            )?
            .build()?;
        let show = tx.clone();
        let tray = LinuxTray {
            show: Box::new(move || {
                let _ = show.send(Action::Show);
            }),
            quit: Box::new(move || {
                let _ = tx.send(Action::Quit);
            }),
        }
        .spawn()?;

        loop {
            runtime.watch_tick();
            runtime.config_change();
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(Action::Quit) => {
                    runtime.close();
                    return Ok(Action::Quit);
                }
                Ok(Action::Show) => return Ok(Action::Show),
                Err(mpsc::RecvTimeoutError::Timeout) if !tray.is_closed() => {}
                _ => return Err("Lost tray registration".into()),
            }
        }
    }
}
