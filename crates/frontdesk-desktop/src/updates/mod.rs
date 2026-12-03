mod channel;
mod package;
mod transport;

use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use tauri::Manager;

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum UpdateStatus {
    Current { revision: String },
    Pending { revision: String },
    Available { revision: String },
}

fn latest_revision() -> Result<String, String> {
    let json = transport::metadata(&channel::main_ref_url())?
        .ok_or("GitHub could not find FrontDesk's main branch.")?;
    channel::main_revision(&json)
}

fn release_asset(revision: &str, name: &str) -> Result<Option<channel::Asset>, String> {
    transport::metadata(&channel::release_url(revision))?
        .map(|json| channel::installer(&json, revision, name))
        .transpose()
}

#[tauri::command]
pub(crate) async fn check_desktop_update() -> Result<UpdateStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let name = channel::installer_name()?;
        let revision = latest_revision()?;
        if option_env!("FRONTDESK_BUILD_REVISION") == Some(revision.as_str()) {
            return Ok(UpdateStatus::Current { revision });
        }
        if release_asset(&revision, name)?.is_some() {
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
    let revision = latest_revision()?;
    if revision != requested || option_env!("FRONTDESK_BUILD_REVISION") == Some(requested) {
        return Err(
            "The main revision changed or is already installed. Check for an update again.".into(),
        );
    }
    let name = channel::installer_name()?;
    let asset = release_asset(&revision, name)?.ok_or("This installer is not available yet.")?;
    let path = package::stage(cache, &revision, name, &asset)?;
    let opened = package::open(&path).is_ok();
    Ok(InstallerResult {
        path: path.display().to_string(),
        opened,
    })
}
