use std::path::PathBuf;

use crate::commands::HISTORY_PAGE_SIZE;
use crate::dto::{HistoryDetailView, HistoryPageView, HistoryRowView, ShiftKey};
use crate::reports_session::{ReportAction, ReportsSession};
use crate::runtime::blocking;
use crate::state::AppState;
use crate::views::history_detail_view;
use frontdesk_core::ShiftLog;
use frontdesk_core::history::{HistoryPage, HistoryQuery, PublicationFilter};
use tauri::State;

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
                    imported_count: row.imported_count,
                    report_activity_count: row.report_activity_count,
                    report_note_count: row.report_note_count,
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

/// Run a report action for a shift selected from History.
///
/// History must never borrow the Reports page's retained preview: that preview
/// belongs to the currently selected live shift and may be stale by the time a
/// context-menu action is invoked. A new session is therefore created for the
/// captured historical key and refreshed on the blocking worker before the
/// existing report/export/publication rules are applied.
fn historical_report_action(
    shift: ShiftKey,
    action: ReportAction,
    state: &AppState,
) -> impl std::future::Future<Output = Result<String, String>> + Send + 'static {
    let shift = shift.parse();
    let database_path = state.database_path.clone();
    async move {
        let shift = shift?;
        blocking(move || perform_historical_report_action(database_path, shift, action)).await
    }
}

fn perform_historical_report_action(
    database_path: PathBuf,
    shift: frontdesk_core::Shift,
    action: ReportAction,
) -> Result<String, String> {
    let log = ShiftLog::open(&database_path)
        .map_err(|error| format!("Could not open shift history: {error}"))?;
    if log
        .history_is_imported_only(shift)
        .map_err(|error| format!("Could not check shift history: {error}"))?
    {
        return Err("Export and publication require saved activities or notes. Open the imported text in History.".to_owned());
    }
    drop(log);
    let mut session = ReportsSession::new(database_path, shift);
    match &action {
        ReportAction::ExportWord(_) => session.refresh_snapshot()?,
        ReportAction::ExportPdf(_) => session.refresh(true)?,
        ReportAction::GenerateAndPublish { .. } => session.refresh_snapshot()?,
        ReportAction::PublishWord { .. } | ReportAction::Retry(_) => session.refresh_snapshot()?,
    };
    session.perform(action)
}

#[tauri::command]
pub(crate) async fn export_history_word_report(
    shift: ShiftKey,
    directory: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    historical_report_action(
        shift,
        ReportAction::ExportWord(PathBuf::from(directory)),
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn export_history_pdf_report(
    shift: ShiftKey,
    directory: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    historical_report_action(
        shift,
        ReportAction::ExportPdf(PathBuf::from(directory)),
        &state,
    )
    .await
}

#[tauri::command]
pub(crate) async fn publish_history_report(
    shift: ShiftKey,
    reports: String,
    archive: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    historical_report_action(
        shift,
        ReportAction::GenerateAndPublish {
            reports: PathBuf::from(reports),
            archive: PathBuf::from(archive),
        },
        &state,
    )
    .await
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn historical_report_action_exports_the_captured_shift() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let historical = frontdesk_core::Shift::parse("2026-08-14", 1).unwrap();
        let current = frontdesk_core::Shift::parse("2026-08-15", 2).unwrap();
        let log = ShiftLog::open(&database_path).unwrap();
        log.add_note(historical, "Historical fixture").unwrap();
        log.add_note(current, "Current fixture").unwrap();
        drop(log);

        let output = directory.path().join("export");
        std::fs::create_dir(&output).unwrap();
        perform_historical_report_action(
            database_path,
            historical,
            ReportAction::ExportWord(output.clone()),
        )
        .unwrap();

        assert!(output.join("202608141.docx").is_file());
        assert!(!output.join("202608152.docx").exists());
        let file = std::fs::File::open(output.join("202608141.docx")).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains("Historical fixture"));
        assert!(!xml.contains("Current fixture"));
    }
}
