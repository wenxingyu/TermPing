// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if let Some(status) = notify_channels::run_linux_popup() {
        return status;
    }
    #[cfg(windows)]
    if let Some(status) = notify_channels::run_windows_popup() {
        return status;
    }
    termping_lib::run();
    std::process::ExitCode::SUCCESS
}
