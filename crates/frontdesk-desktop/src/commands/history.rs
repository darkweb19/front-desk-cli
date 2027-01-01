use std::path::PathBuf;

use chrono::NaiveDate;

use crate::commands::HISTORY_PAGE_SIZE;
use crate::commands::local_reports::default_report_roots;
use crate::dto::{
    HistoryDetailView, HistoryMonthView, HistoryPageView, HistoryRowView, HistoryWeekView,
    ShiftKey, ShiftReportView, WeekReportsView,
};
use crate::reports_session::{ReportAction, ReportsSession};
use crate::runtime::blocking;
use crate::state::AppState;
use crate::views::{
    history_detail_view, history_month_view, history_week_view, shift_report_view,
    week_reports_view,
};
use frontdesk_core::history::{HistoryPage, HistoryQuery, PublicationFilter};
use frontdesk_core::{Shift, ShiftLog};
use tauri::{AppHandle, State};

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
            rows: rows.into_iter().map(HistoryRowView::from).collect(),
            has_more,
            offset,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn load_history_week(
    date: Option<String>,
    state: State<'_, AppState>,
) -> Result<HistoryWeekView, String> {
    let path = state.database_path.clone();
    blocking(move || {
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open shift history: {error}"))?;
        let week = log
            .history_week(date.as_deref(), Shift::current().date())
            .map_err(|error| format!("Could not load the week: {error}"))?;
        Ok(history_week_view(week))
    })
    .await
}

/// Import what the shifts of a week have in Word, so that History shows it
/// without any of them being selected.
#[tauri::command]
pub(crate) async fn load_week_reports(
    date: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WeekReportsView, String> {
    let path = state.database_path.clone();
    let default_roots = default_report_roots(&app);
    blocking(move || {
        let today = Shift::current().date();
        import_week_reports(path, date.as_deref(), today, default_roots)
    })
    .await
}

fn import_week_reports(
    database_path: PathBuf,
    date: Option<&str>,
    today: NaiveDate,
    default_roots: Vec<PathBuf>,
) -> Result<WeekReportsView, String> {
    let mut log = ShiftLog::open(&database_path)
        .map_err(|error| format!("Could not open shift history: {error}"))?;
    let spool_root = database_path.with_file_name("publication");
    let mut view = week_reports_view(
        log.import_week_reports(date, today, &spool_root, &default_roots)
            .map_err(|error| format!("Could not load the week's reports: {error}"))?,
    );
    // Without any standard folder, most places a report lands go unsearched.
    view.incomplete |= default_roots.is_empty();
    Ok(view)
}

#[tauri::command]
pub(crate) async fn list_history_weeks(
    month: Option<String>,
    state: State<'_, AppState>,
) -> Result<HistoryMonthView, String> {
    let path = state.database_path.clone();
    blocking(move || {
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open shift history: {error}"))?;
        let month = log
            .history_month(month.as_deref(), Shift::current().date())
            .map_err(|error| format!("Could not list the weeks: {error}"))?;
        Ok(history_month_view(month))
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
    blocking(move || load_history_detail(path, shift)).await
}

fn load_history_detail(database_path: PathBuf, shift: Shift) -> Result<HistoryDetailView, String> {
    let log = ShiftLog::open(&database_path)
        .map_err(|error| format!("Could not open shift history: {error}"))?;
    let load_failed = |error| format!("Could not load shift details: {error}");
    let detail = log.history_detail(shift).map_err(load_failed)?;
    let details = log
        .shift_details(shift, &database_path.with_file_name("publication"))
        .map_err(load_failed)?;
    Ok(history_detail_view(shift, detail, details))
}

/// Import the report of a shift History has nothing to show for, so that
/// selecting it is enough to see what happened.
#[tauri::command]
pub(crate) async fn load_shift_report(
    shift: ShiftKey,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ShiftReportView, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    let default_roots = default_report_roots(&app);
    blocking(move || import_shift_report(path, shift, default_roots)).await
}

fn import_shift_report(
    database_path: PathBuf,
    shift: frontdesk_core::Shift,
    default_roots: Vec<PathBuf>,
) -> Result<ShiftReportView, String> {
    let mut log = ShiftLog::open(&database_path)
        .map_err(|error| format!("Could not open shift history: {error}"))?;
    // Without any standard folder, most places a report lands go unsearched.
    let unsearched = default_roots.is_empty();
    let spool_root = database_path.with_file_name("publication");
    let mut view = shift_report_view(
        log.import_shift_report(shift, &spool_root, &default_roots)
            .map_err(|error| format!("Could not load the shift's report: {error}"))?,
    );
    view.incomplete |= view.status == "missing" && unsearched;
    Ok(view)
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
    use std::io::{Read, Write};

    #[test]
    fn a_shift_report_is_loaded_from_its_saved_word_folder() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = frontdesk_core::Shift::parse("2026-08-14", 1).unwrap();
        let folder = directory.path().join("word");
        std::fs::create_dir(&folder).unwrap();
        let mut log = ShiftLog::open(&database_path).unwrap();
        let preset = log
            .create_guard_profile("Sample profile")
            .and_then(|profile| {
                let details = log.shift_guards(shift)?.details;
                log.save_profile_guard_preset(
                    None,
                    profile.id,
                    "Sample preset",
                    &details,
                    folder.to_str().unwrap(),
                )
            })
            .unwrap();
        log.save_shift_guards(shift, &preset.details, Some(preset.id))
            .unwrap();

        let load = || import_shift_report(database_path.clone(), shift, Vec::new()).unwrap();
        let missing = load();
        assert_eq!(missing.status, "missing");
        assert!(missing.incomplete);

        let source = ShiftLog::open(directory.path().join("other.sqlite3")).unwrap();
        source.add_note(shift, "Sample handover").unwrap();
        drop(source);
        let mut session = ReportsSession::new(directory.path().join("other.sqlite3"), shift);
        session.refresh_snapshot().unwrap();
        session
            .perform(ReportAction::ExportWord(folder.clone()))
            .unwrap();

        let imported = load();
        assert_eq!(imported.status, "imported");
        assert_eq!(imported.file_name.as_deref(), Some("202608141.docx"));
        assert_eq!(load().status, "unneeded");
    }

    #[test]
    fn shift_details_and_records_use_the_field_names_the_ui_reads() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut log = ShiftLog::open(&database_path).unwrap();
        let load = || {
            serde_json::to_value(load_history_detail(database_path.clone(), shift).unwrap())
                .unwrap()
        };
        assert_eq!(load()["details"], serde_json::Value::Null);

        log.add_note(shift, "Sample handover").unwrap();
        let mut details = load()["details"].clone();
        assert!(details["address"].is_string());
        details["address"] = "address".into();
        assert_eq!(
            details,
            serde_json::json!({
                "guard": null,
                "relieved": null,
                "relievedBy": null,
                "startTime": null,
                "endTime": null,
                "address": "address",
                "weather": null,
            })
        );

        log.save_shift_guards(
            shift,
            &frontdesk_core::GuardDetails {
                on_duty: "Casey Example".into(),
                relieved: "Jordan Example".into(),
                relieving: "Taylor Example".into(),
                start_time: "07:00".into(),
                end_time: "15:00".into(),
            },
            None,
        )
        .unwrap();
        let word = directory.path().join("202608152.docx");
        frontdesk_core::reporting::ReportSnapshot::load_with_weather(&mut log, shift, || {
            "Clear / 20 °C".to_owned()
        })
        .unwrap()
        .export_word(directory.path())
        .unwrap();
        log.import_local_report(&word).unwrap();

        let records = load()["importedReports"][0]["records"].clone();
        let mut keys: Vec<_> = records.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "activities",
                "address",
                "endTime",
                "guard",
                "notes",
                "relieved",
                "relievedBy",
                "startTime",
                "weather",
            ]
        );
    }

    #[test]
    fn week_and_month_views_use_the_field_names_the_ui_reads() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-12-29", 2).unwrap();
        log.add_note(shift, "Sample handover").unwrap();
        let today = Shift::parse("2026-12-31", 2).unwrap().date();
        let span = |start: &str, end: &str, weeks_ago: i64| serde_json::json!({ "start": start, "end": end, "weeksAgo": weeks_ago });

        let week = history_week_view(log.history_week(None, today).unwrap());
        let row = |date: &str, code: u8, note_count: u8| {
            serde_json::json!({
                "shift": { "date": date, "code": code },
                "activityCount": 0,
                "noteCount": note_count,
                "publicationCount": 0,
                "publishedCount": 0,
                "importedCount": 0,
                "reportActivityCount": 0,
                "reportNoteCount": 0,
            })
        };
        // Monday through today, each with its three regular shifts.
        let rows: Vec<_> = ["2026-12-31", "2026-12-30", "2026-12-29", "2026-12-28"]
            .into_iter()
            .flat_map(|date| [1, 2, 3].map(|code| (date, code)))
            .map(|(date, code)| row(date, code, u8::from((date, code) == ("2026-12-29", 2))))
            .collect();
        assert_eq!(
            serde_json::to_value(week).unwrap(),
            serde_json::json!({
                "today": "2026-12-31",
                "week": span("2026-12-28", "2027-01-03", 0),
                "recent": [
                    span("2026-12-07", "2026-12-13", 3),
                    span("2026-12-14", "2026-12-20", 2),
                    span("2026-12-21", "2026-12-27", 1),
                    span("2026-12-28", "2027-01-03", 0),
                ],
                "earlier": "2026-12-21",
                "later": null,
                "rows": rows,
                "shiftCount": 1,
            })
        );

        let month = history_month_view(log.history_month(None, today).unwrap());
        let value = serde_json::to_value(month).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 4);
        assert_eq!(value["month"], "2026-12");
        assert_eq!(value["previous"], serde_json::Value::Null);
        assert_eq!(value["next"], serde_json::Value::Null);
        assert_eq!(value["weeks"].as_array().unwrap().len(), 5);
        assert_eq!(
            value["weeks"][4],
            serde_json::json!({
                "start": "2026-12-28",
                "end": "2027-01-03",
                "weeksAgo": 0,
                "shiftCount": 1,
                "available": true,
            })
        );
    }

    #[test]
    fn week_reports_use_the_field_names_the_ui_reads() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let folder = directory.path().join("word");
        std::fs::create_dir(&folder).unwrap();
        let file = std::fs::File::create(folder.join("202612313.docx")).unwrap();
        let mut docx = zip::ZipWriter::new(file);
        docx.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        docx.write_all(
            br#"<w:document xmlns:w="urn:word"><w:body><w:p><w:r><w:t>Sample report</w:t></w:r></w:p></w:body></w:document>"#,
        )
        .unwrap();
        docx.finish().unwrap();
        std::fs::write(folder.join("202612311.docx"), b"broken").unwrap();
        let today = Shift::parse("2027-01-01", 2).unwrap().date();

        let view = import_week_reports(database_path.clone(), None, today, vec![folder]).unwrap();
        let value = serde_json::to_value(view).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, ["changed", "incomplete", "unreadable", "week"]);
        assert_eq!(
            value["changed"],
            serde_json::json!([{ "date": "2026-12-31", "code": 3 }])
        );
        assert_eq!(
            value["unreadable"],
            serde_json::json!([{ "date": "2026-12-31", "code": 1 }])
        );
        assert_eq!(value["incomplete"], false);
        assert_eq!(value["week"]["week"]["start"], "2026-12-28");
        assert_eq!(value["week"]["shiftCount"], 1);

        // With no standard folder to search, the search is partial.
        let view = import_week_reports(database_path, None, today, Vec::new()).unwrap();
        assert!(view.incomplete);
    }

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
