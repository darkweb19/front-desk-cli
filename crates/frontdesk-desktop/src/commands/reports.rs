use std::path::PathBuf;

use crate::commands::mutations::ensure_valid_id;
use crate::dto::{PublicationJobView, ReportPreviewView, ShiftKey};
use crate::reports_session::{ReportAction, ReportsSession};
use crate::runtime::{blocking, report_action, report_session};
use crate::state::AppState;
use crate::views::jobs_view;
use tauri::State;

#[tauri::command]
pub(crate) async fn refresh_report(
    shift: ShiftKey,
    state: State<'_, AppState>,
) -> Result<ReportPreviewView, String> {
    let shift = shift.parse()?;
    let session = report_session(&state, shift)?;
    blocking(move || {
        let mut session = session
            .lock()
            .map_err(|_| "The report preview is unavailable. Reopen Reports.".to_owned())?;
        let preview = session.refresh()?;
        Ok(ReportPreviewView {
            shift: shift.into(),
            text: preview.text,
            can_generate: preview.can_generate,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn list_publication_jobs(
    shift: ShiftKey,
    state: State<'_, AppState>,
) -> Result<Vec<PublicationJobView>, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    blocking(move || {
        let session = ReportsSession::new(path, shift);
        Ok(jobs_view(session.jobs()?))
    })
    .await
}

#[tauri::command]
pub(crate) async fn export_word_report(
    shift: ShiftKey,
    directory: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    report_action(
        shift,
        ReportAction::ExportWord(PathBuf::from(directory)),
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn export_pdf_report(
    shift: ShiftKey,
    directory: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    report_action(
        shift,
        ReportAction::ExportPdf(PathBuf::from(directory)),
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn generate_and_publish_report(
    shift: ShiftKey,
    reports: String,
    archive: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    report_action(
        shift,
        ReportAction::GenerateAndPublish {
            reports: PathBuf::from(reports),
            archive: PathBuf::from(archive),
        },
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn publish_word_report(
    shift: ShiftKey,
    source: String,
    reports: String,
    archive: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    report_action(
        shift,
        ReportAction::PublishWord {
            source: PathBuf::from(source),
            reports: PathBuf::from(reports),
            archive: PathBuf::from(archive),
        },
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn retry_publication_job(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<String, String> {
    ensure_valid_id(id)?;
    report_action(shift, ReportAction::Retry(id), &state).await
}
