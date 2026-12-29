use super::{trusted, DesktopError, Result};
use std::{sync::Mutex, time::Duration};
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_updater::{Update, UpdaterExt};

// Only verified bytes live here. Neither the package URL nor the bytes are
// accepted from the webview, and installation requires a separate command.
#[derive(Default)]
pub(crate) struct Pending(Mutex<Option<(Update, Vec<u8>)>>);

fn failure(_: impl std::fmt::Display) -> DesktopError {
    DesktopError::new(
        "UPDATE_FAILED",
        "Unable to prepare or install the update",
        true,
    )
}

fn supported(_app: &AppHandle) -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    #[cfg(target_os = "linux")]
    return _app.env().appimage.is_some();
    #[cfg(windows)]
    return std::env::current_exe()
        .ok()
        .is_some_and(|exe| exe.with_file_name("uninstall.exe").is_file());
    #[cfg(target_os = "macos")]
    return std::env::current_exe().ok().is_some_and(|exe| {
        exe.ancestors().nth(3).is_some_and(|path| {
            path.extension().is_some_and(|ext| ext == "app") && !path.starts_with("/Volumes")
        })
    });
}

fn expected_url(version: &str, target: &str) -> Option<String> {
    let suffix = match target {
        "windows" => "windows-x64-setup.exe",
        "linux" => "linux-x64.AppImage",
        "macos" => "macos-arm64.app.tar.gz",
        _ => return None,
    };
    Some(format!("https://github.com/wenxingyu/TermPing/releases/download/v{version}/termping-{version}-{suffix}"))
}

#[tauri::command]
pub(crate) async fn desktop_prepare_update(
    window: WebviewWindow,
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<String>> {
    trusted(&window)?;
    if !supported(&app) {
        return Ok(None);
    }
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(failure)?;
    let Some(mut update) = updater.check().await.map_err(failure)? else {
        return Ok(Some(app.package_info().version.to_string()));
    };
    let version = update.version.clone();
    if expected_url(&version, std::env::consts::OS).as_deref() != Some(update.download_url.as_str())
    {
        return Err(failure("Unexpected package"));
    }
    if pending
        .0
        .lock()
        .map_err(failure)?
        .as_ref()
        .is_some_and(|(cached, _)| {
            cached.version == version && cached.signature == update.signature
        })
    {
        return Ok(Some(version));
    }
    update.timeout = Some(Duration::from_secs(300));
    let _ = window.emit("desktop-update-downloading", &version);
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failure)?;
    *pending.0.lock().map_err(failure)? = Some((update, bytes));
    Ok(Some(version))
}

#[tauri::command]
pub(crate) async fn desktop_install_update(
    window: WebviewWindow,
    app: AppHandle,
    pending: State<'_, Pending>,
    version: String,
) -> Result<()> {
    trusted(&window)?;
    let (update, bytes) = {
        let mut slot = pending.0.lock().map_err(failure)?;
        if !slot
            .as_ref()
            .is_some_and(|(update, _)| update.version == version)
        {
            return Err(failure("No verified update for this version"));
        }
        slot.take().ok_or_else(|| failure("No update"))?
    };
    tauri::async_runtime::spawn_blocking(move || update.install(bytes))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    // NSIS relaunches the app itself on Windows.
    #[cfg(not(windows))]
    app.request_restart();
    #[cfg(windows)]
    let _ = app;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_official_packages_for_supported_targets() {
        assert!(expected_url("4.0.0", "windows")
            .unwrap()
            .ends_with("/v4.0.0/termping-4.0.0-windows-x64-setup.exe"));
        assert!(expected_url("4.0.0", "linux")
            .unwrap()
            .ends_with("-linux-x64.AppImage"));
        assert!(expected_url("4.0.0", "macos")
            .unwrap()
            .ends_with("-macos-arm64.app.tar.gz"));
        assert!(expected_url("4.0.0", "unknown").is_none());
    }

    // Signed with a disposable key unrelated to the release key.
    #[test]
    fn signed_updates_reject_modified_bytes_and_version() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/updater-test.json")).unwrap();
        let mut context = mock_context(noop_assets());
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        context.config_mut().plugins = serde_json::from_value(config["plugins"].clone()).unwrap();
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        for target in ["windows-x86_64", "linux-x86_64", "darwin-aarch64"] {
            let updater = app
                .updater_builder()
                .pubkey(fixture["public"].as_str().unwrap().to_owned())
                .target(target)
                .endpoints(vec!["https://example.invalid/latest.json".parse().unwrap()])
                .unwrap()
                .build()
                .unwrap();
            let mut manifest = fixture["manifest"].clone();
            let update = updater.restore_update(manifest.clone()).unwrap().unwrap();
            update.verify(b"TermPing updater test").unwrap();
            assert!(update.verify(b"modified").is_err());
            manifest["version"] = "9.8.8".into();
            let changed = updater.restore_update(manifest).unwrap().unwrap();
            assert!(changed.verify(b"TermPing updater test").is_err());
        }
    }
}
