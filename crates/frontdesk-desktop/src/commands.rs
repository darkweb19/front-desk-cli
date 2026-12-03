use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use frontdesk_core::history::{HistoryDetail, HistoryPage, HistoryQuery, PublicationFilter};
use frontdesk_core::publication::{JobStatus, PublicationStage};
use frontdesk_core::{Activity, Shift, ShiftLog};
use serde::{Deserialize, Serialize};
use tauri::{LogicalSize, State, WebviewWindow};

use crate::reports_session::{ReportAction, ReportsSession};

const HISTORY_PAGE_SIZE: usize = 6;

pub(crate) struct AppState {
    database_path: PathBuf,
    report_session: Mutex<Option<ReportSessionSlot>>,
    quick_capture: AtomicBool,
}

struct ReportSessionSlot {
    key: String,
    session: Arc<Mutex<ReportsSession>>,
}

impl AppState {
    pub(crate) fn new(database_path: PathBuf, quick_capture: bool) -> Self {
        Self {
            database_path,
            report_session: Mutex::new(None),
            quick_capture: AtomicBool::new(quick_capture),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShiftKey {
    date: String,
    code: u8,
}

impl ShiftKey {
    fn parse(&self) -> Result<Shift, String> {
        Shift::parse(&self.date, self.code).map_err(|error| error.to_string())
    }
}

impl From<Shift> for ShiftKey {
    fn from(shift: Shift) -> Self {
        Self {
            date: shift.date().to_string(),
            code: shift.code(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivityView {
    id: i64,
    time: String,
    message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteView {
    id: i64,
    message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TemplateView {
    id: i64,
    name: String,
    message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShiftView {
    shift: ShiftKey,
    label: String,
    activities: Vec<ActivityView>,
    notes: Vec<NoteView>,
    templates: Vec<TemplateView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MutationResult {
    view: Option<ShiftView>,
    warning: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppInfo {
    version: String,
    quick_capture: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportPreviewView {
    shift: ShiftKey,
    text: String,
    can_generate: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicationJobView {
    id: i64,
    file_name: String,
    stage: String,
    can_retry: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryRowView {
    shift: ShiftKey,
    activity_count: usize,
    note_count: usize,
    publication_count: usize,
    published_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryPageView {
    rows: Vec<HistoryRowView>,
    has_more: bool,
    offset: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryDetailView {
    shift: ShiftKey,
    activities: Vec<ActivityView>,
    notes: Vec<NoteView>,
    publications: Vec<PublicationJobView>,
}

#[tauri::command]
pub(crate) fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        quick_capture: state.quick_capture.load(Ordering::Relaxed),
    }
}

#[tauri::command]
pub(crate) fn open_full_log(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<AppInfo, String> {
    window
        .set_min_size(Some(LogicalSize::new(360.0, 360.0)))
        .map_err(|error| format!("Could not resize the FrontDesk window: {error}"))?;
    window
        .set_size(LogicalSize::new(1180.0, 780.0))
        .map_err(|error| format!("Could not resize the FrontDesk window: {error}"))?;
    state.quick_capture.store(false, Ordering::Relaxed);
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        quick_capture: false,
    })
}

#[tauri::command]
pub(crate) async fn load_shift(
    date: Option<String>,
    code: Option<u8>,
    state: State<'_, AppState>,
) -> Result<ShiftView, String> {
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let shift = match (date, code) {
            (Some(date), Some(code)) => {
                Shift::parse(&date, code).map_err(|error| error.to_string())?
            }
            (None, None) => log
                .active_shift()
                .map_err(|error| format!("Could not load the selected shift: {error}"))?,
            _ => return Err("Provide both a shift date and code, or neither.".to_owned()),
        };
        shift_view(&log, shift)
    })
    .await
}

#[tauri::command]
pub(crate) async fn select_shift(
    date: String,
    code: u8,
    state: State<'_, AppState>,
) -> Result<ShiftView, String> {
    let shift = Shift::parse(&date, code).map_err(|error| error.to_string())?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        log.set_active_shift(Some(shift))
            .map_err(|error| format!("Could not select shift: {error}"))?;
        shift_view(&log, shift)
    })
    .await
}

#[tauri::command]
pub(crate) async fn follow_today(state: State<'_, AppState>) -> Result<ShiftView, String> {
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        log.set_active_shift(None)
            .map_err(|error| format!("Could not follow today's shift: {error}"))?;
        let shift = log
            .active_shift()
            .map_err(|error| format!("Could not load today's shift: {error}"))?;
        shift_view(&log, shift)
    })
    .await
}

#[tauri::command]
pub(crate) async fn probe_active_shift(
    displayed_date: String,
    displayed_code: u8,
    state: State<'_, AppState>,
) -> Result<Option<ShiftView>, String> {
    let displayed =
        Shift::parse(&displayed_date, displayed_code).map_err(|error| error.to_string())?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let active = log
            .active_shift()
            .map_err(|error| format!("Could not check the active shift: {error}"))?;
        if active == displayed {
            Ok(None)
        } else {
            shift_view(&log, active).map(Some)
        }
    })
    .await
}

#[tauri::command]
pub(crate) async fn record_activity(
    shift: ShiftKey,
    message: String,
    time: Option<String>,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            record_activity_on_shift(&log, shift, &message, time.as_deref())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn edit_activity(
    shift: ShiftKey,
    id: i64,
    message: String,
    time: Option<String>,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            let occurred_at = time
                .as_deref()
                .filter(|time| !time.trim().is_empty())
                .map(|time| {
                    shift
                        .parse_activity_time(time.trim())
                        .map_err(|error| format!("Invalid activity time: {error}"))
                })
                .transpose()?;
            log.edit_activity(shift, id, occurred_at, &message)
                .map_err(|error| format!("Could not update activity: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_activity(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_activity(shift, id)
                .map_err(|error| format!("Could not delete activity: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn add_note(
    shift: ShiftKey,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.add_note(shift, &message)
                .map_err(|error| format!("Could not save note: {error}"))?;
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn edit_note(
    shift: ShiftKey,
    id: i64,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.edit_note(shift, id, &message)
                .map_err(|error| format!("Could not update note: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_note(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_note(shift, id)
                .map_err(|error| format!("Could not delete note: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_template(
    shift: ShiftKey,
    id: Option<i64>,
    name: String,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    if let Some(id) = id {
        ensure_valid_id(id)?;
    }
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.save_template(id, &name, &message)
                .map_err(|error| format!("Could not save template: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_template(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_template(id)
                .map_err(|error| format!("Could not delete template: {error}"))
        })
    })
    .await
}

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

#[tauri::command]
pub(crate) async fn search_history(
    text: String,
    from: String,
    through: String,
    code: String,
    publication: String,
    offset: usize,
    state: State<'_, AppState>,
) -> Result<HistoryPageView, String> {
    let path = state.database_path.clone();
    blocking(move || {
        let publication = parse_publication_filter(&publication)?;
        let query = HistoryQuery::parse(&text, &from, &through, &code, publication)
            .map_err(|error| error.to_string())?;
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open shift history: {error}"))?;
        let HistoryPage { rows, has_more } = log
            .search_history(&query, offset, HISTORY_PAGE_SIZE)
            .map_err(|error| format!("Could not search shift history: {error}"))?;
        Ok(HistoryPageView {
            rows: rows
                .into_iter()
                .map(|row| HistoryRowView {
                    shift: row.shift.into(),
                    activity_count: row.activity_count,
                    note_count: row.note_count,
                    publication_count: row.publication_count,
                    published_count: row.published_count,
                })
                .collect(),
            has_more,
            offset,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn get_history_detail(
    shift: ShiftKey,
    state: State<'_, AppState>,
) -> Result<HistoryDetailView, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    blocking(move || {
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open shift history: {error}"))?;
        let detail = log
            .history_detail(shift)
            .map_err(|error| format!("Could not load shift details: {error}"))?;
        Ok(history_detail_view(shift, detail))
    })
    .await
}

fn report_action(
    shift: ShiftKey,
    action: ReportAction,
    state: &AppState,
) -> impl std::future::Future<Output = Result<String, String>> + Send + 'static {
    let shift = shift.parse();
    let session = shift.and_then(|shift| report_session(state, shift));
    async move {
        let shift = match session {
            Ok(session) => session,
            Err(error) => return Err(error),
        };
        blocking(move || {
            shift
                .lock()
                .map_err(|_| "The report operation is unavailable. Reopen Reports.".to_owned())?
                .perform(action)
        })
        .await
    }
}

fn report_session(state: &AppState, shift: Shift) -> Result<Arc<Mutex<ReportsSession>>, String> {
    let key = format!("{}:{}", shift.date(), shift.code());
    let mut slot = state
        .report_session
        .lock()
        .map_err(|_| "Reports are unavailable. Restart FrontDesk and try again.".to_owned())?;
    if slot.as_ref().is_none_or(|slot| slot.key != key) {
        *slot = Some(ReportSessionSlot {
            key,
            session: Arc::new(Mutex::new(ReportsSession::new(
                state.database_path.clone(),
                shift,
            ))),
        });
    }
    slot.as_ref()
        .map(|slot| Arc::clone(&slot.session))
        .ok_or_else(|| "Reports are unavailable. Reopen Reports.".to_owned())
}

async fn run_with_log<T, F>(path: PathBuf, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(ShiftLog) -> Result<T, String> + Send + 'static,
{
    blocking(move || {
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open local activity storage: {error}"))?;
        operation(log)
    })
    .await
}

async fn blocking<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let result = tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| format!("Background operation failed: {error}"))?;
    if let Err(error) = &result {
        log::error!("FrontDesk operation failed: {error}");
    }
    result
}

fn shift_view(log: &ShiftLog, shift: Shift) -> Result<ShiftView, String> {
    let activities = log
        .activities(shift)
        .map_err(|error| format!("Could not load activities: {error}"))?
        .into_iter()
        .map(|activity| ActivityView::from_activity(activity, shift))
        .collect();
    let notes = log
        .notes(shift)
        .map_err(|error| format!("Could not load handover notes: {error}"))?
        .into_iter()
        .map(|note| NoteView {
            id: note.id,
            message: note.message,
        })
        .collect();
    let templates = log
        .templates()
        .map_err(|error| format!("Could not load templates: {error}"))?
        .into_iter()
        .map(|template| TemplateView {
            id: template.id,
            name: template.name,
            message: template.message,
        })
        .collect();
    Ok(ShiftView {
        shift: shift.into(),
        label: format!(
            "{}  /  Shift {}",
            shift.date().format("%b %-d, %Y"),
            shift.code()
        ),
        activities,
        notes,
        templates,
    })
}

impl ActivityView {
    fn from_activity(activity: Activity, shift: Shift) -> Self {
        Self {
            id: activity.id,
            time: activity.label_for_shift(shift),
            message: activity.message,
        }
    }
}

fn committed_mutation<F>(log: &ShiftLog, shift: Shift, commit: F) -> Result<MutationResult, String>
where
    F: FnOnce() -> Result<(), String>,
{
    commit()?;
    let (view, warning) = match shift_view(log, shift) {
        Ok(view) => (Some(view), None),
        Err(error) => (
            None,
            Some(format!(
                "Your change was saved, but the updated shift could not be loaded: {error} Reload the log before making another change."
            )),
        ),
    };
    Ok(MutationResult { view, warning })
}

fn record_activity_on_shift(
    log: &ShiftLog,
    shift: Shift,
    message: &str,
    time: Option<&str>,
) -> Result<(), String> {
    if let Some(time) = time.filter(|time| !time.trim().is_empty()) {
        let occurred_at = shift
            .parse_activity_time(time.trim())
            .map_err(|error| format!("Invalid activity time: {error}"))?;
        log.record_at(shift, occurred_at, message)
            .map_err(|error| format!("Could not save activity: {error}"))?;
    } else {
        log.record(shift, message)
            .map_err(|error| format!("Could not save activity: {error}"))?;
    }
    Ok(())
}

fn ensure_valid_id(id: i64) -> Result<(), String> {
    if id > 0 {
        Ok(())
    } else {
        Err("This item has an invalid ID. Reload the log and try again.".to_owned())
    }
}

fn parse_publication_filter(value: &str) -> Result<PublicationFilter, String> {
    match value {
        "any" => Ok(PublicationFilter::Any),
        "no_jobs" => Ok(PublicationFilter::NoJobs),
        "pending" => Ok(PublicationFilter::Pending),
        "published" => Ok(PublicationFilter::Published),
        _ => Err("Choose a publication status.".to_owned()),
    }
}

fn jobs_view(jobs: Vec<JobStatus>) -> Vec<PublicationJobView> {
    jobs.into_iter()
        .map(|job| PublicationJobView {
            id: job.id,
            file_name: job.file_name,
            stage: job.stage.to_string(),
            can_retry: job.stage != PublicationStage::Complete,
        })
        .collect()
}

fn history_detail_view(shift: Shift, detail: HistoryDetail) -> HistoryDetailView {
    HistoryDetailView {
        shift: shift.into(),
        activities: detail
            .activities
            .into_iter()
            .map(|activity| ActivityView::from_activity(activity, shift))
            .collect(),
        notes: detail
            .notes
            .into_iter()
            .map(|note| NoteView {
                id: note.id,
                message: note.message,
            })
            .collect(),
        publications: jobs_view(detail.publications),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_activity_stays_on_the_displayed_shift_after_active_shift_changes() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let displayed = Shift::parse("2026-08-15", 2).unwrap();
        let active = Shift::parse("2026-08-16", 7).unwrap();
        log.set_active_shift(Some(active)).unwrap();

        record_activity_on_shift(&log, displayed, "Saved to displayed shift", None).unwrap();

        assert_eq!(log.activities(displayed).unwrap().len(), 1);
        assert!(log.activities(active).unwrap().is_empty());
        let view = shift_view(&log, displayed).unwrap();
        assert_eq!(view.shift.date, "2026-08-15");
        assert_eq!(view.shift.code, 2);
        assert_eq!(view.activities[0].message, "Saved to displayed shift");
    }
}
