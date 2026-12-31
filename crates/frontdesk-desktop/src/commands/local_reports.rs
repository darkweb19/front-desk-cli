use std::path::PathBuf;

use frontdesk_core::local_reports::find_reports;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::dto::ShiftKey;
use crate::runtime::{blocking, run_with_log};
use crate::state::AppState;

#[derive(Serialize)]
pub(crate) struct LocalReportSearch {
    paths: Vec<String>,
    incomplete: bool,
}

/// Where a report is looked for when no folder is given.
pub(crate) fn default_report_roots(app: &AppHandle) -> Vec<PathBuf> {
    let paths = app.path();
    [
        paths.desktop_dir(),
        paths.document_dir(),
        paths.download_dir(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[tauri::command]
pub(crate) async fn find_local_reports(
    name: String,
    folder: Option<String>,
    app: AppHandle,
) -> Result<LocalReportSearch, String> {
    let roots = if let Some(folder) = folder {
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() {
            return Err("Choose an absolute folder location to search.".to_owned());
        }
        vec![folder]
    } else {
        default_report_roots(&app)
    };

    blocking(move || {
        let result = find_reports(&name, &roots).map_err(|error| error.to_string())?;
        let mut incomplete = result.incomplete || roots.is_empty();
        let paths = result
            .paths
            .into_iter()
            .filter_map(|path| match path.into_os_string().into_string() {
                Ok(path) => Some(path),
                Err(_) => {
                    incomplete = true;
                    None
                }
            })
            .collect();
        Ok(LocalReportSearch { paths, incomplete })
    })
    .await
}

#[derive(Serialize)]
pub(crate) struct LocalReportImport {
    shift: ShiftKey,
    imported: bool,
}

#[tauri::command]
pub(crate) async fn import_local_report(
    path: String,
    state: State<'_, AppState>,
) -> Result<LocalReportImport, String> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Choose a report from the search results.".to_owned());
    }
    run_with_log(state.database_path.clone(), move |mut log| {
        let report = log
            .import_local_report(&path)
            .map_err(|error| error.to_string())?;
        Ok(LocalReportImport {
            shift: report.shift.into(),
            imported: report.imported,
        })
    })
    .await
}
