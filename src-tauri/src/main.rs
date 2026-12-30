// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", test))]
fn bundled_proxy_modules(appdir: &std::path::Path, modules: &std::path::Path) -> bool {
    modules == appdir.join("usr/lib/gio/modules")
        && ["libgioenvironmentproxy.so", "libgiolibproxy.so"]
            .iter()
            .any(|module| modules.join(module).is_file())
}

#[cfg(target_os = "linux")]
fn configure_appimage_gio() {
    use std::{env, path::Path};
    if env::var_os("APPIMAGE").is_none() || env::var_os("GIO_USE_PROXY_RESOLVER").is_some() {
        return;
    }
    if let (Some(root), Some(modules)) = (env::var_os("APPDIR"), env::var_os("GIO_MODULE_DIR")) {
        if bundled_proxy_modules(Path::new(&root), Path::new(&modules)) {
            // The AppImage proxy resolvers can crash WebKitNetworkProcess in
            // libsoup. The UI is local. Rust performs updates and delivery
            // using their own proxies, so leave HTTP(S)_PROXY intact.
            env::set_var("GIO_USE_PROXY_RESOLVER", "dummy");
        }
    }
}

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
    // Set the GIO preference before GTK, WebKit or worker threads start.
    #[cfg(target_os = "linux")]
    configure_appimage_gio();
    termping_lib::run();
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_match_appimage_bundled_proxy_modules() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let modules = root.join("usr/lib/gio/modules");
        std::fs::create_dir_all(&modules).unwrap();
        std::fs::write(modules.join("libgiognutls.so"), []).unwrap();
        assert!(!bundled_proxy_modules(root, &modules));
        std::fs::write(modules.join("libgioenvironmentproxy.so"), []).unwrap();
        let doubled_separator = root.join("usr//lib/gio/modules");
        assert!(bundled_proxy_modules(root, &doubled_separator));
        assert!(!bundled_proxy_modules(&root.join("other"), &modules));
    }
}
