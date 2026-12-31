use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
#[cfg(any(windows, target_os = "linux"))]
mod idle;
#[cfg(target_os = "linux")]
mod linux_exec;
#[cfg(target_os = "linux")]
mod linux_idle;
#[cfg(target_os = "linux")]
mod linux_tray;
#[cfg(target_os = "linux")]
mod tray_item;
#[cfg(any(windows, target_os = "linux"))]
use idle::{release_idle_window, TrayDeadline};
mod service;
mod updates;
#[cfg(windows)]
mod windows_tray;
use notify_config::{EnvStatus, Snapshot};
use notify_sources::SourceId;
use serde_json::Value;
use service::{
    ConfigPatch, ConfigWrite, DesktopError, DesktopService, HookAction, HookResult, NotifyTest,
    OpenResult, OpenTarget, Result, TestResult, WatchOptions, WatchUpdate,
};
use tauri::{Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;

const TRAY_ICON: tauri::image::Image<'_> = tauri::include_image!("./icons/icon.png");

#[derive(Clone, Copy)]
struct LaunchState {
    silent_start_requested: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartupStatus {
    autostart_enabled: bool,
    autostart_supported: bool,
    silent_start_requested: bool,
    autostart_error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloseBehavior {
    Ask,
    Tray,
    Exit,
}

impl CloseBehavior {
    fn from_config_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "tray" => Self::Tray,
            "exit" => Self::Exit,
            _ => Self::Ask,
        }
    }
}

// Work areas and window frames are both measured in physical pixels.
#[cfg(windows)]
fn fit_main_window(win: &tauri::WebviewWindow) -> tauri::Result<()> {
    if win.is_maximized()? || win.is_minimized()? {
        return Ok(());
    }
    let Some(monitor) = win.current_monitor()? else {
        return Ok(());
    };
    let work = monitor.work_area();
    let outer = win.outer_size()?;
    let inner = win.inner_size()?;
    let width = outer.width.min(work.size.width);
    let height = outer.height.min(work.size.height);
    if width < outer.width || height < outer.height {
        win.set_size(tauri::PhysicalSize::new(
            inner.width.saturating_sub(outer.width - width).max(1),
            inner.height.saturating_sub(outer.height - height).max(1),
        ))?;
    }
    let pos = win.outer_position()?;
    let left = work.position.x;
    let top = work.position.y;
    let x = pos.x.clamp(left, left + (work.size.width - width) as i32);
    let y = pos.y.clamp(top, top + (work.size.height - height) as i32);
    if (x, y) != (pos.x, pos.y) {
        win.set_position(tauri::PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

fn restore_main_window(app: &tauri::AppHandle) {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            *handle.state::<TrayDeadline>().0.lock().unwrap() = None;
            if handle.get_webview_window("main").is_none() {
                let config = &handle.config().app.windows[0];
                if let Err(err) = tauri::WebviewWindowBuilder::from_config(&handle, config)
                    .and_then(|builder| builder.build())
                {
                    eprintln!("Cannot create TermPing window: {err}");
                    return;
                }
            }
            #[cfg(windows)]
            if let Some(win) = handle.get_webview_window("main") {
                let _ = fit_main_window(&win);
            }
            show_main_window(&handle);
        });
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    show_main_window(app);
}

fn show_main_window(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.show();

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn build_standard_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let tray_menu = tauri::menu::MenuBuilder::new(app)
        .text("show", "Show")
        .separator()
        .text("quit", "Quit")
        .build()?;

    let tray = tauri::tray::TrayIconBuilder::with_id("main")
        .icon(TRAY_ICON.clone())
        .menu(&tray_menu)
        .tooltip("TermPing")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                restore_main_window(app);
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                ..
            } = event
            {
                let app = tray.app_handle();
                restore_main_window(app);
            }
        })
        .build(app)?;

    let _ = tray.set_visible(true);
    Ok(())
}

fn ensure_tray(app: &tauri::AppHandle) -> Result<()> {
    #[cfg(target_os = "linux")]
    if linux_tray::available(app) {
        return Ok(());
    }
    let tray = app
        .tray_by_id("main")
        .ok_or_else(|| DesktopError::new("TRAY_UNAVAILABLE", "System tray is unavailable", true))?;
    tray.set_visible(true).map_err(window_error)
}

fn hide_main_window_to_tray(app: &tauri::AppHandle) -> Result<()> {
    ensure_tray(app)?;
    if let Some(win) = app.get_webview_window("main") {
        win.hide().map_err(window_error)?;
        #[cfg(any(windows, target_os = "linux"))]
        {
            *app.state::<TrayDeadline>().0.lock().unwrap() =
                Some(std::time::Instant::now() + Duration::from_secs(15));
        }
    }
    Ok(())
}

fn window_error(_: impl std::fmt::Display) -> DesktopError {
    DesktopError::new(
        "WINDOW_OPERATION_FAILED",
        "Desktop window operation failed",
        true,
    )
}

fn trusted(window: &tauri::WebviewWindow) -> Result<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(DesktopError::new(
            "PERMISSION_DENIED",
            "Only the main window can access the runtime",
            false,
        ))
    }
}

async fn run_blocking<T: Send + 'static>(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, DesktopService>,
    op: impl FnOnce(DesktopService) -> Result<T> + Send + 'static,
) -> Result<T> {
    trusted(&window)?;
    let service = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || op(service))
        .await
        .map_err(|_| DesktopError::new("RUNTIME_ERROR", "Desktop operation stopped", true))?
}

#[cfg(target_os = "macos")]
fn apply_dock_policy(hidden: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let Some(marker) = MainThreadMarker::new() else {
        eprintln!("apply_dock_policy: not on main thread, skipping");
        return;
    };

    let app = NSApplication::sharedApplication(marker);
    let policy = if hidden {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    app.setActivationPolicy(policy);
}

fn build_startup_status(app: &tauri::AppHandle, launch_state: LaunchState) -> StartupStatus {
    match app.autolaunch().is_enabled() {
        Ok(enabled) => StartupStatus {
            autostart_enabled: enabled,
            autostart_supported: true,
            silent_start_requested: launch_state.silent_start_requested,
            autostart_error: None,
        },
        Err(error) => StartupStatus {
            autostart_enabled: false,
            autostart_supported: false,
            silent_start_requested: launch_state.silent_start_requested,
            autostart_error: Some(error.to_string()),
        },
    }
}

#[tauri::command]
fn get_startup_status(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    launch_state: tauri::State<'_, LaunchState>,
) -> Result<StartupStatus> {
    trusted(&window)?;
    Ok(build_startup_status(&app, *launch_state.inner()))
}

#[tauri::command]
fn set_autostart_enabled(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<bool> {
    trusted(&window)?;
    let autostart = app.autolaunch();
    let result = if enabled {
        autostart.enable()
    } else {
        autostart.disable()
    };
    result.and_then(|_| autostart.is_enabled()).map_err(|_| {
        DesktopError::new(
            "AUTOSTART_FAILED",
            "Could not modify application autostart",
            true,
        )
    })
}

#[tauri::command]
fn hide_to_tray(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<()> {
    trusted(&window)?;
    hide_main_window_to_tray(&app)
}

#[tauri::command]
fn set_dock_hidden(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    hidden: bool,
) -> Result<()> {
    trusted(&window)?;
    #[cfg(target_os = "macos")]
    app.run_on_main_thread(move || apply_dock_policy(hidden))
        .map_err(window_error)?;
    #[cfg(not(target_os = "macos"))]
    let _ = (app, hidden);
    Ok(())
}

#[tauri::command]
fn desktop_reveal(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<()> {
    trusted(&window)?;
    // The tray already showed the window at creation. A late bootstrap must
    // never re-open it after the user has closed it.
    #[cfg(not(any(windows, target_os = "linux")))]
    restore_main_window(&app);
    #[cfg(any(windows, target_os = "linux"))]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn desktop_quit(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<()> {
    trusted(&window)?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn desktop_notifications_ready(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<()> {
    trusted(&window)?;
    service.notification_listener_ready();
    Ok(())
}

#[tauri::command]
async fn desktop_config_read(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<Snapshot> {
    run_blocking(window, service, |service| service.config()).await
}

#[tauri::command]
async fn desktop_config_patch(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    request: ConfigPatch,
) -> Result<ConfigWrite> {
    run_blocking(window, service, move |service| {
        service.config_patch(request)
    })
    .await
}

#[tauri::command]
async fn desktop_env_status(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    create_example: bool,
) -> Result<EnvStatus> {
    run_blocking(window, service, move |service| {
        Ok(service.env_status(create_example))
    })
    .await
}

#[tauri::command]
fn desktop_paths(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<Value> {
    trusted(&window)?;
    Ok(service.paths())
}

#[tauri::command]
async fn desktop_hook_status(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    source: Option<SourceId>,
) -> Result<Value> {
    run_blocking(window, service, move |service| {
        Ok(service.hooks_status(source))
    })
    .await
}

#[tauri::command]
async fn desktop_hook_action(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    action: HookAction,
    source: SourceId,
) -> Result<HookResult> {
    run_blocking(window, service, move |service| {
        Ok(service.hook_action(action, source))
    })
    .await
}

#[tauri::command]
async fn desktop_hook_preview(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    source: SourceId,
) -> Result<String> {
    run_blocking(window, service, move |service| service.hook_preview(source)).await
}

#[tauri::command]
async fn desktop_notification_content(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    id: i64,
) -> Result<Option<Value>> {
    run_blocking(window, service, move |service| {
        service.notification_content(id)
    })
    .await
}

#[tauri::command]
async fn desktop_notification_history(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<Vec<Value>> {
    run_blocking(window, service, |service| service.notification_history()).await
}

#[tauri::command]
async fn desktop_watch_start(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    options: WatchOptions,
    initialize: Option<bool>,
) -> Result<WatchUpdate> {
    if cfg!(any(windows, target_os = "linux")) && initialize == Some(true) {
        return run_blocking(window, service, |service| Ok(service.watch_snapshot())).await;
    }
    run_blocking(window, service, move |service| service.watch_start(options)).await
}

#[tauri::command]
async fn desktop_watch_stop(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<WatchUpdate> {
    run_blocking(window, service, |service| Ok(service.watch_stop())).await
}

#[tauri::command]
async fn desktop_sound_test(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    preview: Option<String>,
) -> Result<notify_channels::SoundStatus> {
    run_blocking(window, service, move |service| {
        Ok(service.sound_test(preview.as_deref()))
    })
    .await
}

#[tauri::command]
async fn desktop_notification_test(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    request: NotifyTest,
) -> Result<TestResult> {
    run_blocking(window, service, move |service| {
        service.notification_test(request)
    })
    .await
}

#[tauri::command]
async fn desktop_telegram_check(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
) -> Result<Value> {
    run_blocking(window, service, |service| Ok(service.telegram_check())).await
}

#[tauri::command]
async fn desktop_summary_test(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    notify: bool,
) -> Result<(Value, Option<notify_channels::DesktopNotice>)> {
    run_blocking(window, service, move |service| service.summary_test(notify)).await
}

#[tauri::command]
async fn desktop_open(
    window: tauri::WebviewWindow,
    service: tauri::State<'_, DesktopService>,
    target: OpenTarget,
) -> Result<OpenResult> {
    run_blocking(window, service, move |service| service.open(target)).await
}

pub fn run() {
    #[cfg(target_os = "linux")]
    {
        let args: Vec<_> = std::env::args().collect();
        let restoring = args.get(1).is_some_and(|a| a == "--show-window");
        if !restoring && !args.iter().any(|arg| arg == "--tray-fallback") {
            if let Ok(runtime) = DesktopService::system() {
                if args.iter().any(|a| a == "--silent-start")
                    || runtime.ui_setting("silentStart") == true
                {
                    runtime.initialize_watch(&args);
                    if let Some(watch) = runtime.watch_resume_arg() {
                        linux_idle::start_tray(&watch);
                    }
                }
            }
        }
        linux_exec::reap_inherited_children();
    }
    let stop = Arc::new(AtomicBool::new(false));
    let shutdown = Arc::clone(&stop);
    let context = tauri::generate_context!();
    #[cfg(windows)]
    let Some((windows_runtime, was_shown)) = windows_tray::startup(&context.config().identifier) else {
        return;
    };
    #[cfg(any(windows, target_os = "linux"))]
    let context = {
        let mut context = context;
        context.config_mut().app.windows[0].create = false;
        context
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            restore_main_window(app);
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--silent-start"])
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Pending::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            get_startup_status,
            set_autostart_enabled,
            hide_to_tray,
            set_dock_hidden,
            desktop_reveal,
            desktop_quit,
            updates::desktop_update_info,
            updates::desktop_test_update_proxy,
            updates::desktop_prepare_update,
            updates::desktop_install_update,
            desktop_notifications_ready,
            desktop_config_read,
            desktop_config_patch,
            desktop_env_status,
            desktop_paths,
            desktop_hook_status,
            desktop_hook_action,
            desktop_hook_preview,
            desktop_notification_history,
            desktop_notification_content,
            desktop_watch_start,
            desktop_watch_stop,
            desktop_sound_test,
            desktop_notification_test,
            desktop_telegram_check,
            desktop_summary_test,
            desktop_open,
        ])
        .setup(move |app| {
            #[cfg(not(windows))]
            let runtime = DesktopService::system()?;
            #[cfg(windows)]
            let runtime = windows_runtime?;
            app.manage(runtime.clone());
            let launch_state = LaunchState {
                silent_start_requested: std::env::args().any(|arg| arg == "--silent-start"),
            };
            let should_stay_hidden =
                launch_state.silent_start_requested || runtime.ui_setting("silentStart") == true;
            #[cfg(target_os = "linux")]
            let should_stay_hidden =
                should_stay_hidden && std::env::args().nth(1).as_deref() != Some("--show-window");

            #[cfg(target_os = "macos")]
            let hide_dock = runtime.ui_setting("hideDockIcon") == true;
            #[cfg(target_os = "macos")]
            apply_dock_policy(hide_dock);

            app.manage(launch_state);

            #[cfg(any(windows, target_os = "linux"))]
            app.manage(TrayDeadline::default());
            #[cfg(windows)]
            app.manage(windows_tray::Handoff::default());
            #[cfg(target_os = "linux")]
            {
                runtime.initialize_watch(&std::env::args().collect::<Vec<_>>());
                linux_tray::install(app.handle().clone());
            }
            #[cfg(not(target_os = "linux"))]
            build_standard_tray(app.handle())?;

            // Never wait for the webview, log files or configuration refresh
            // while renewing the daemon's 12-second lease. Keep just the latest
            // snapshot if the status consumer falls behind.
            let latest = Arc::new(std::sync::Mutex::new(None::<WatchUpdate>));
            let outgoing = latest.clone();
            let lease = runtime.clone();
            let lease_stop = stop.clone();
            std::thread::Builder::new()
                .name("desktop-lease".into())
                .spawn(move || {
                    while !lease_stop.load(Ordering::Acquire) {
                        let status = lease.watch_tick();
                        let mut slot = outgoing.lock().expect("watch snapshot");
                        if slot
                            .as_ref()
                            .is_none_or(|old| old.revision != status.revision)
                        {
                            *slot = Some(status);
                        }
                        drop(slot);
                        std::thread::sleep(Duration::from_secs(1));
                    }
                })?;

            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("desktop-status".into())
                .spawn(move || {
                    let mut previous = None;
                    let mut cursor = service::LogCursor::default();
                    while !stop.load(Ordering::Acquire) {
                        #[cfg(any(windows, target_os = "linux"))]
                        release_idle_window(&handle);
                        let snapshot = latest.lock().expect("watch snapshot").take();
                        if let Some(mut status) = snapshot {
                            if status.running {
                                status.lines.extend(runtime.watch_logs(&mut cursor));
                            }
                            if previous != Some(status.revision) || !status.lines.is_empty() {
                                let _ = handle.emit_to("main", "desktop-watch-status", &status);
                                previous = Some(status.revision);
                            }
                        }
                        if let Some(revision) = runtime.config_change() {
                            let _ = handle.emit_to("main", "desktop-config-changed", revision);
                        }
                        for notice in runtime.desktop_notifications() {
                            let _ = handle.emit_to("main", "desktop-platform-notice", notice);
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                })?;

            #[cfg(windows)]
            let should_stay_hidden = should_stay_hidden && !was_shown;
            if !should_stay_hidden {
                restore_main_window(app.handle());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if window.label() == "main"
                && matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. })
            {
                // Read the new monitor after Windows applies its suggested bounds.
                if let Some(win) = window.app_handle().get_webview_window("main") {
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = fit_main_window(&win);
                    });
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();

                let setting = window.state::<DesktopService>().ui_setting("closeBehavior");
                match CloseBehavior::from_config_value(setting.as_str().unwrap_or_default()) {
                    CloseBehavior::Tray => {
                        let _ = hide_main_window_to_tray(window.app_handle());
                    }
                    CloseBehavior::Exit => {
                        window.app_handle().exit(0);
                    }
                    CloseBehavior::Ask => {
                        let _ = window.emit("app-close-requested", ());
                    }
                }
            }
        })
        .build(context)
        .expect("error while building tauri application")
        .run(move |app, event| {
            // Destroying the last WebView must not terminate the tray or lease.
            #[cfg(any(windows, target_os = "linux"))]
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                api.prevent_exit();
            }
            if matches!(event, tauri::RunEvent::Exit) {
                shutdown.store(true, Ordering::Release);
                if let Some(service) = app.try_state::<DesktopService>() {
                    #[cfg(windows)]
                    if app.state::<windows_tray::Handoff>().active() {
                        return;
                    }
                    service.close();
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = event
            {
                if !has_visible_windows {
                    restore_main_window(app);
                }
            }

            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
