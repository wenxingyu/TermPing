mod args;
mod delivery;
mod runtime;
mod watch;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if let Some(status) =
        notify_channels::run_linux_chime().or_else(notify_channels::run_linux_popup)
    {
        return status;
    }
    #[cfg(windows)]
    if let Some(status) = notify_channels::run_windows_popup() {
        return status;
    }
    std::process::ExitCode::from(runtime::entry())
}
