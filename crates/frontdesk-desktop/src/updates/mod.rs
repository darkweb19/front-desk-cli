mod channel;
pub(crate) mod package;
pub(crate) mod transport;

use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use tauri::Manager;

use crate::build_info::BUILD_REVISION;

#[derive(Serialize)]
pub(crate) struct InstalledRelease {
    title: String,
    tag: String,
}

/// Resolve the published title without delaying app startup or the About dialog.
/// Missing, offline, and invalid metadata all leave the package-version fallback.
#[tauri::command]
pub(crate) async fn get_installed_release() -> Option<InstalledRelease> {
    let revision = BUILD_REVISION?;
    let url = channel::installed_release_url(revision)?;
    tauri::async_runtime::spawn_blocking(move || {
        let json = transport::installed_release_metadata(&url).ok()??;
        let title = channel::installed_release_title(&json, revision)?;
        Some(InstalledRelease {
            title,
            tag: format!("desktop-main-{revision}"),
        })
    })
    .await
    .ok()
    .flatten()
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum UpdateStatus {
    Current { revision: String },
    Pending { revision: String },
    Available { revision: String },
}

fn latest_release() -> Result<channel::LatestRelease, String> {
    let json = transport::metadata(&channel::latest_release_url())?
        .ok_or("GitHub has no published release yet. Check again later.")?;
    channel::latest_release(&json)?.ok_or_else(|| {
        "GitHub's latest release is an older stable or legacy release. A FrontDesk main installer is not available yet."
            .to_owned()
    })
}

#[tauri::command]
pub(crate) async fn check_desktop_update() -> Result<UpdateStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let name = channel::installer_name()?;
        let release = latest_release()?;
        let revision = release.revision.clone();
        if BUILD_REVISION == Some(revision.as_str()) {
            return Ok(UpdateStatus::Current { revision });
        }
        if channel::installer(&release, name)?.is_some() {
            Ok(UpdateStatus::Available { revision })
        } else {
            Ok(UpdateStatus::Pending { revision })
        }
    })
    .await
    .map_err(|_| "The update check was interrupted.")?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InstallerResult {
    path: String,
    opened: bool,
}

#[tauri::command]
pub(crate) async fn install_desktop_update(
    app: tauri::AppHandle,
    revision: String,
) -> Result<InstallerResult, String> {
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("Could not locate the update folder: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || install(&cache, &revision))
        .await
        .map_err(|_| "The installer request was interrupted.")?
}

fn install(cache: &Path, requested: &str) -> Result<InstallerResult, String> {
    static INSTALLATION: Mutex<()> = Mutex::new(());
    let _guard = INSTALLATION
        .try_lock()
        .map_err(|_| "An installer request is already in progress.")?;
    let release = latest_release()?;
    let revision = release.revision.clone();
    if revision != requested || BUILD_REVISION == Some(requested) {
        return Err(
            "The main revision changed or is already installed. Check for an update again.".into(),
        );
    }
    let name = channel::installer_name()?;
    let asset =
        channel::installer(&release, name)?.ok_or("This installer is not available yet.")?;
    let path = package::stage(cache, &revision, name, &asset)?;
    let opened = package::open(&path).is_ok();
    Ok(InstallerResult {
        path: path.display().to_string(),
        opened,
    })
}
