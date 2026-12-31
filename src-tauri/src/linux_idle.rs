use super::linux_exec::replace;
use std::{env, process::Command};

pub(super) fn start_tray(watch: &str) {
    if let Ok(exe) = env::current_exe() {
        let mut tray = Command::new(exe.with_file_name("termping-tray"));
        tray.args(["--resume-watch", watch]);
        eprintln!("Cannot start lightweight tray: {}", replace(tray));
    }
}

pub(super) fn reload_tray(watch: &str) {
    start_tray(watch);
    // Older bundles and desktops without SNI can still use the GTK tray.
    if let Ok(exe) = env::current_exe() {
        let mut fallback = Command::new(exe);
        fallback.args(["--silent-start", "--resume-watch", watch, "--tray-fallback"]);
        eprintln!("Cannot reload tray runtime: {}", replace(fallback));
    }
}
