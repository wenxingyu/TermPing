use super::{trusted, DesktopError, Result};
use std::{sync::Mutex, time::Duration};
use tauri::Manager;
use tauri::{ipc::Channel, AppHandle, State, WebviewWindow};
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

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum Progress {
    Downloading { version: String },
    Checked { version: String, ready: bool },
    Failed,
}

fn parse_proxy(value: &str) -> Result<url::Url> {
    let url = url::Url::parse(value).map_err(failure)?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(failure("Invalid update proxy"));
    }
    Ok(url)
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
enum ProxyMode {
    #[default]
    System,
    Manual,
    Direct,
}

#[derive(serde::Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct ProxySettings {
    update_proxy_mode: ProxyMode,
    update_proxy_url: String,
}

enum Route {
    System,
    Proxy(url::Url),
    Direct,
}

impl ProxySettings {
    fn route(&self, env: Option<&str>) -> Result<Route> {
        match self.update_proxy_mode {
            ProxyMode::Direct => Ok(Route::Direct),
            ProxyMode::System => match env {
                Some(value) => parse_proxy(value).map(Route::Proxy),
                None => Ok(Route::System),
            },
            ProxyMode::Manual => {
                let url = parse_proxy(&self.update_proxy_url)?;
                if !url.username().is_empty()
                    || url.password().is_some()
                    || url.path() != "/"
                    || url.query().is_some()
                    || url.fragment().is_some()
                {
                    return Err(failure("Expected an HTTP proxy origin without credentials"));
                }
                Ok(Route::Proxy(url))
            }
        }
    }
}

fn updater(app: &AppHandle, settings: &ProxySettings) -> Result<tauri_plugin_updater::Updater> {
    let env = app.state::<super::DesktopService>().update_proxy();
    let builder = app.updater_builder().timeout(Duration::from_secs(12));
    match settings.route(env.as_deref())? {
        Route::System => builder,
        Route::Proxy(url) => builder.proxy(url),
        Route::Direct => builder.no_proxy(),
    }
    .build()
    .map_err(failure)
}

#[tauri::command]
pub(crate) async fn desktop_update_info(
    window: WebviewWindow,
    app: AppHandle,
) -> Result<serde_json::Value> {
    trusted(&window)?;
    let installable = supported(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let env = app
            .state::<super::DesktopService>()
            .update_proxy()
            .is_some();
        // Never expose proxy credentials from the environment to the webview.
        serde_json::json!({"installable": installable, "environment": env})
    })
    .await
    .map_err(failure)
}

#[tauri::command]
pub(crate) async fn desktop_test_update_proxy(
    window: WebviewWindow,
    app: AppHandle,
    settings: ProxySettings,
) -> Result<u64> {
    trusted(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let client = updater(&app, &settings)?;
        let start = std::time::Instant::now();
        tauri::async_runtime::block_on(client.check()).map_err(failure)?;
        Ok(start.elapsed().as_millis() as u64)
    })
    .await
    .map_err(failure)?
}

// Return immediately so a slow network request never occupies a WebKit IPC request.
#[tauri::command]
pub(crate) fn desktop_prepare_update(
    window: WebviewWindow,
    app: AppHandle,
    progress: Channel<Progress>,
    download: bool,
) -> Result<()> {
    trusted(&window)?;
    let download = download && supported(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let result = tauri::async_runtime::block_on(prepare(&app, &progress, download));
        let _ = progress.send(match result {
            Ok((version, ready)) => Progress::Checked { version, ready },
            Err(_) => Progress::Failed,
        });
    });
    Ok(())
}

async fn prepare(
    app: &AppHandle,
    progress: &Channel<Progress>,
    download: bool,
) -> Result<(String, bool)> {
    let pending = app.state::<Pending>();
    let snapshot = app.state::<super::DesktopService>().config()?;
    let settings = serde_json::from_value(snapshot.config["ui"].clone()).map_err(failure)?;
    let updater = updater(app, &settings)?;
    let Some(mut update) = updater.check().await.map_err(failure)? else {
        return Ok((app.package_info().version.to_string(), false));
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
        return Ok((version, true));
    }
    if !download {
        return Ok((version, false));
    }
    update.timeout = Some(Duration::from_secs(300));
    progress
        .send(Progress::Downloading {
            version: version.clone(),
        })
        .map_err(failure)?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failure)?;
    *pending.0.lock().map_err(failure)? = Some((update, bytes));
    Ok((version, true))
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
    fn update_proxy_accepts_http_endpoints_and_rejects_bad_values() {
        assert_eq!(
            parse_proxy("http://127.0.0.1:7890").unwrap().port(),
            Some(7890)
        );
        assert!(parse_proxy("https://proxy.example.org").is_ok());
        assert!(parse_proxy("file:///secret").is_err());
        assert!(parse_proxy("invalid").is_err());
    }

    #[test]
    fn update_proxy_priority_and_manual_validation() {
        let env = Some("http://proxy.example:7777");
        let defaults = ProxySettings::default();
        assert!(matches!(defaults.route(None), Ok(Route::System)));
        assert!(matches!(defaults.route(env), Ok(Route::Proxy(url)) if url.port() == Some(7777)));
        let mut settings: ProxySettings = serde_json::from_value(serde_json::json!({
            "updateProxyMode":"manual", "updateProxyUrl":"http://localhost:7890"
        }))
        .unwrap();
        assert!(matches!(settings.route(env), Ok(Route::Proxy(url)) if url.port() == Some(7890)));
        for invalid in [
            "",
            "ftp://localhost",
            "http://user@host",
            "http://host/path",
        ] {
            settings.update_proxy_url = invalid.into();
            assert!(settings.route(env).is_err());
        }
        settings.update_proxy_mode = ProxyMode::Direct;
        assert!(matches!(settings.route(env), Ok(Route::Direct)));
    }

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
