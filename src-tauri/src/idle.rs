use super::ensure_tray;
use tauri::Manager;

#[derive(Default)]
pub(super) struct TrayDeadline(pub(super) std::sync::Mutex<Option<std::time::Instant>>);

pub(super) fn release_idle_window(app: &tauri::AppHandle) {
    let expired = |deadline: &Option<std::time::Instant>| {
        deadline.is_some_and(|d| d <= std::time::Instant::now())
    };
    if !expired(&app.state::<TrayDeadline>().0.lock().unwrap()) {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<TrayDeadline>();
        let mut deadline = state.0.lock().unwrap();
        if !expired(&deadline) {
            return;
        }
        #[cfg(target_os = "linux")]
        let Some(watch) = handle.state::<super::DesktopService>().watch_resume_arg() else {
            return; // Retry after the in-flight registration completes.
        };
        *deadline = None;
        drop(deadline);
        let Some(win) = handle.get_webview_window("main") else {
            return;
        };
        if !matches!(win.is_visible(), Ok(false)) || ensure_tray(&handle).is_err() {
            return;
        }

        #[cfg(target_os = "linux")]
        super::linux_idle::reload_tray(&watch);
        // WebView2 exits when its last window is destroyed. This also
        // releases the renderer on Linux if reloading is unavailable.
        if let Err(err) = win.destroy() {
            eprintln!("Cannot dispose hidden window: {err}");
            return;
        }
        #[cfg(windows)]
        trim_after_disposal(handle);
    });
}

// WebView2 and text input DLLs leave cold pages resident after window
// teardown. Trim once per disposal, never on a timer while already idle.
// This does not change the working set limits or free committed allocations.
#[cfg(windows)]
fn trim_after_disposal(app: tauri::AppHandle) {
    use windows_sys::Win32::System::{
        ProcessStatus::K32EmptyWorkingSet, Threading::GetCurrentProcess,
    };

    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if app.get_webview_window("main").is_none() {
            // SAFETY: the current-process pseudo handle is always valid and
            // must not be closed. Failure only skips this optional trim.
            unsafe {
                K32EmptyWorkingSet(GetCurrentProcess());
            }
        }
    });
}
