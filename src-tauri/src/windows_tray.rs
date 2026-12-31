// Keep the desktop executable and its installed identity, but defer Tauri,
// WebView2 and the async UI runtime until the user actually asks for a window.
use super::DesktopService;
use std::{
    env, io,
    process::{self, Command},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tauri::Manager;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
        },
        UI::{
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
                NOTIFYICONDATAW,
            },
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Default)]
pub(super) struct Handoff(AtomicBool);
impl Handoff {
    pub(super) fn active(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

// Windows lacks exec(). Keep the existing daemon lease across the short
// process replacement, including a manually paused or customized watch.
pub(super) fn handoff(app: &tauri::AppHandle, watch: &str) -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let runtime = app.state::<DesktopService>();
    if let Err(error) = Command::new(exe)
        .args([
            "--silent-start",
            "--resume-watch",
            watch,
            "--handoff",
            &process::id().to_string(),
            runtime.session(),
        ])
        .spawn()
    {
        eprintln!("Cannot start native tray: {error}");
        return false;
    }
    app.state::<Handoff>().0.store(true, Ordering::Release);
    app.exit(0);
    true
}

pub(super) fn startup(id: &str) -> Option<(io::Result<DesktopService>, bool)> {
    let args: Vec<_> = env::args().collect();
    let mut runtime = match DesktopService::system() {
        Ok(service) => service,
        Err(error) => return Some((Err(error), false)),
    };
    if let [_, mode, flag, _, marker, pid, session] = args.as_slice() {
        if mode == "--silent-start" && flag == "--resume-watch" && marker == "--handoff" {
            if let Ok(pid) = pid.parse::<u32>() {
                // Wait for the previous instance's mutex and tray icon to go away.
                unsafe {
                    let parent = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
                    if !parent.is_null() {
                        WaitForSingleObject(parent, 5000);
                        CloseHandle(parent);
                    }
                }
                runtime.resume_session(session);
            }
        }
    }
    runtime.initialize_watch(&args);
    if args.iter().any(|a| a == "--silent-start") || runtime.ui_setting("silentStart") == true {
        match standby(id, &runtime) {
            Some(Action::Quit) => {
                runtime.close();
                return None;
            }
            Some(Action::Show) => return Some((Ok(runtime), true)),
            None => {} // An existing instance or shell error: use the standard Tauri path.
        }
    }
    Some((Ok(runtime), false))
}

enum Action {
    Show,
    Quit,
}
const CALLBACK: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const QUIT: u32 = WM_APP + 3;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// Match the names used by tauri-plugin-single-instance on Windows. A
// secondary launch uses WM_COPYDATA, whose payload we never need to read.
fn standby(id: &str, runtime: &DesktopService) -> Option<Action> {
    let class = wide(&format!("{id}-sic"));
    let title = wide(&format!("{id}-siw"));
    let mutex = wide(&format!("{id}-sim"));
    // SAFETY: this thread owns the window and dispatch loop; strings outlive
    // the registration. Destroy both before Tauri registers its own class.
    unsafe {
        let lock = CreateMutexW(null(), 0, mutex.as_ptr());
        if lock.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(lock);
            return None;
        }
        let wc = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        };
        let mut result = None;
        if RegisterClassW(&wc) != 0 {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            if !hwnd.is_null() {
                if icon(hwnd, NIM_ADD) {
                    result = pump(runtime);
                    icon(hwnd, NIM_DELETE);
                }
                DestroyWindow(hwnd);
            }
            UnregisterClassW(class.as_ptr(), wc.hInstance);
        }
        CloseHandle(lock);
        result
    }
}

fn pump(runtime: &DesktopService) -> Option<Action> {
    let (stop, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            runtime.watch_tick();
            runtime.config_change();
            notify_daemon::trim_idle_working_set();
            while rx.recv_timeout(Duration::from_secs(1)) == Err(mpsc::RecvTimeoutError::Timeout) {
                runtime.watch_tick();
                runtime.config_change();
            }
        });
        let mut msg = MSG::default();
        // SAFETY: GetMessage initializes MSG before dispatch on its owning thread.
        let result = unsafe {
            loop {
                if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                    break Some(Action::Quit);
                }
                match msg.message {
                    SHOW => break Some(Action::Show),
                    QUIT => break Some(Action::Quit),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        };
        let _ = stop.send(());
        result
    })
}

unsafe fn icon(hwnd: HWND, operation: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: CALLBACK,
        hIcon: LoadIconW(GetModuleHandleW(null()), IDI_APPLICATION),
        ..Default::default()
    };
    for (slot, unit) in data.szTip.iter_mut().zip("TermPing".encode_utf16()) {
        *slot = unit;
    }
    Shell_NotifyIconW(operation, &data) != 0
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            PostMessageW(hwnd, SHOW, 0, 0);
            return 1;
        }
        WM_CLOSE => {
            PostMessageW(hwnd, QUIT, 0, 0);
        }
        CALLBACK if lparam as u32 == WM_LBUTTONUP => {
            PostMessageW(hwnd, SHOW, 0, 0);
        }
        CALLBACK if lparam as u32 == WM_RBUTTONUP => {
            let menu = CreatePopupMenu();
            if !menu.is_null() {
                AppendMenuW(menu, MF_STRING, SHOW as usize, w!("Show"));
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, QUIT as usize, w!("Quit"));
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                SetForegroundWindow(hwnd);
                let action = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pt.x,
                    pt.y,
                    0,
                    hwnd,
                    null(),
                ) as u32;
                DestroyMenu(menu);
                PostMessageW(hwnd, action, 0, 0);
            }
        }
        _ if msg >= 0xc000 && msg == RegisterWindowMessageW(w!("TaskbarCreated")) => {
            icon(hwnd, NIM_ADD);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}
