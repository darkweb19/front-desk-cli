use std::path::PathBuf;
use std::sync::PoisonError;

use frontdesk_core::backup;
use tauri::State;

use crate::runtime::blocking;
use crate::state::AppState;

#[tauri::command]
pub(crate) async fn export_backup(path: PathBuf, state: State<'_, AppState>) -> Result<(), String> {
    let database = state.database_path.clone();
    blocking(move || backup::export(&database, &path).map_err(|error| error.to_string())).await
}

#[tauri::command]
pub(crate) async fn restore_backup(
    path: PathBuf,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let database = state.database_path.clone();
    blocking(move || backup::restore(&database, &path).map_err(|error| error.to_string())).await?;

    // Existing report previews were prepared against the pre-restore data.
    *state
        .report_session
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    Ok(())
}
