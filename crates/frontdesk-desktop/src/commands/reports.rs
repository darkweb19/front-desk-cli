use std::path::PathBuf;

use crate::commands::mutations::ensure_valid_id;
use crate::dto::{PublicationJobView, ReportPreviewView, ShiftKey};
use crate::reports_session::{ReportAction, ReportsSession};
use crate::runtime::{blocking, report_action, report_session};
use crate::state::AppState;
use crate::views::jobs_view;
use serde::Serialize;
use tauri::State;
use tauri::ipc::Response;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicationDefaultsView {
    reports_folder: Option<String>,
    archive_folder: String,
    discovery_error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchPublicationResultView {
    source: String,
    file_name: String,
    job_id: Option<i64>,
    success: bool,
    detail: String,
}

#[tauri::command]
pub(crate) async fn get_publication_defaults(
    state: State<'_, AppState>,
) -> Result<PublicationDefaultsView, String> {
    let database_path = state.database_path.clone();
    blocking(move || {
        let (reports_folder, discovery_error) =
            match frontdesk_core::publisher::discover_daily_reports_root() {
                Ok(path) => (Some(path), None),
                Err(error) => (None, Some(error.to_string())),
            };
        let archive_folder = database_path
            .parent()
            .map(|parent| parent.join("Archived Word Reports"))
            .ok_or_else(|| "Could not choose a default Word archive folder.".to_owned())?;
        Ok(PublicationDefaultsView {
            reports_folder: reports_folder.map(|path| path.to_string_lossy().into_owned()),
            archive_folder: archive_folder.to_string_lossy().into_owned(),
            discovery_error,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn refresh_report(
    shift: ShiftKey,
    force: bool,
    state: State<'_, AppState>,
) -> Result<ReportPreviewView, String> {
    let shift = shift.parse()?;
    let session = report_session(&state, shift)?;
    blocking(move || {
        let mut session = session
            .lock()
            .map_err(|_| "The report preview is unavailable. Reopen Reports.".to_owned())?;
        let preview = session.refresh(force)?;
        Ok(ReportPreviewView {
            shift: shift.into(),
            text: preview.text,
            can_generate: preview.can_generate,
            preview_id: preview.preview_id,
            pdf_available: preview.pdf_available,
            pdf_error: preview.pdf_error,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn get_report_preview_pdf(
    shift: ShiftKey,
    preview_id: u64,
    state: State<'_, AppState>,
) -> Result<Response, String> {
    let shift = shift.parse()?;
    let session = report_session(&state, shift)?;
    blocking(move || {
        let mut session = session
            .lock()
            .map_err(|_| "The report preview is unavailable. Reopen Reports.".to_owned())?;
        let bytes = session.preview_pdf(preview_id)?;
        Ok(Response::new(bytes))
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
pub(crate) async fn publish_word_batch(
    sources: Vec<String>,
    reports: String,
    archive: String,
    state: State<'_, AppState>,
) -> Result<Vec<BatchPublicationResultView>, String> {
    let database_path = state.database_path.clone();
    let sources: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
    let reports = PathBuf::from(reports);
    let archive = PathBuf::from(archive);
    blocking(move || {
        let items = frontdesk_core::bulk::publish_word_batch(
            &database_path,
            &sources,
            &reports,
            &archive,
            0,
        )
        .map_err(|error| format!("Could not publish the selected Word reports: {error}"))?;
        Ok(items
            .into_iter()
            .map(|item| {
                let source = item.source.to_string_lossy().into_owned();
                let file_name = item
                    .source
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| source.clone());
                let (success, detail) = match item.outcome {
                    Ok(published) => (
                        true,
                        format!(
                            "Published PDF: {}\nArchived Word report: {}",
                            published.pdf.display(),
                            published.archive.display()
                        ),
                    ),
                    Err(error) => (false, error),
                };
                BatchPublicationResultView {
                    source,
                    file_name,
                    job_id: item.job_id,
                    success,
                    detail,
                }
            })
            .collect())
    })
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
