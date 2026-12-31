// exec removes GLib's child watches. Snapshot only inherited children before
// Tauri spawns any new ones. Never reap children owned by the new runtime.
pub(super) fn reap_inherited_children() {
    let pid = std::process::id();
    let Ok(list) = std::fs::read_to_string(format!("/proc/self/task/{pid}/children")) else {
        return;
    };
    let mut children: Vec<libc::pid_t> = list
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .filter(|p| *p > 0)
        .collect();
    if children.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        while !children.is_empty() {
            children.retain(|&child| {
                // SAFETY: wait only for this child, without a status pointer.
                let result = unsafe { libc::waitpid(child, std::ptr::null_mut(), libc::WNOHANG) };
                result == 0
                    || (result < 0
                        && std::io::Error::last_os_error().kind()
                            == std::io::ErrorKind::Interrupted)
            });
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

pub(super) fn reload_tray(watch: &str) {
    use std::os::unix::process::CommandExt;
    // WebKitGTK retains its network process and graphics libraries even
    // after destroy(). Replace only the desktop image, keeping the PID,
    // daemon and its watch lease. Never inherit WebKit's open files.
    // SAFETY: close_range with CLOEXEC only marks non-stdio descriptors.
    let marked = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3u32,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    if let (0, Ok(exe)) = (marked, std::env::current_exe()) {
        let err = std::process::Command::new(exe)
            .args(["--silent-start", "--resume-watch", watch])
            .exec();
        eprintln!("Cannot reload tray runtime: {err}");
    }
}
