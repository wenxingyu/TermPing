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

#[cfg(any(target_os = "linux", test))]
fn lacks_render_node(dri: &std::path::Path) -> bool {
    match dri.read_dir() {
        Ok(mut entries) => entries.all(|entry| {
            entry.is_ok_and(|e| !e.file_name().as_encoded_bytes().starts_with(b"renderD"))
        }),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

#[cfg(target_os = "linux")]
fn configure_webkit_renderer() {
    use std::{env, path::Path};
    // On software-only X11 (e.g. TigerVNC), WebKit's DMA-BUF path can
    // retain large software-rendered buffers without a DRM render node.
    if env::var_os("DISPLAY").is_some()
        && env::var_os("WAYLAND_DISPLAY").is_none()
        && env::var_os("WAYLAND_SOCKET").is_none()
        && env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
        && env::var_os("WEBKIT_FORCE_DMABUF_RENDERER").is_none()
        && env::var_os("WEBKIT_WEB_RENDER_DEVICE_FILE").is_none()
        && lacks_render_node(Path::new("/dev/dri"))
    {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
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
    // Set process preferences before GTK, WebKit or worker threads start.
    #[cfg(target_os = "linux")]
    {
        configure_appimage_gio();
        configure_webkit_renderer();
    }
    termping_lib::run();
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_display_cards_from_render_nodes() {
        let temp = tempfile::tempdir().unwrap();
        let dri = temp.path().join("dri");
        assert!(lacks_render_node(&dri));
        std::fs::create_dir(&dri).unwrap();
        std::fs::write(dri.join("card0"), []).unwrap();
        assert!(lacks_render_node(&dri));
        std::fs::write(dri.join("renderD129"), []).unwrap();
        assert!(!lacks_render_node(&dri));
    }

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
