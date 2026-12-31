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

// Keep the PID (the daemon lease key) while replacing the entire process
// image. Never pass GTK, WebKit or D-Bus descriptors to the next image.
pub(super) fn replace(mut command: std::process::Command) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    // SAFETY: CLOEXEC only marks non-stdio descriptors for the next exec.
    if unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3u32,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    } != 0
    {
        return std::io::Error::last_os_error();
    }
    command.exec()
}
