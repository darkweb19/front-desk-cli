use crate::commands::HISTORY_PAGE_SIZE;
use crate::dto::{HistoryDetailView, HistoryPageView, HistoryRowView, ShiftKey};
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
fn parse_publication_filter(value: &str) -> Result<PublicationFilter, String> {
    match value {
        "any" => Ok(PublicationFilter::Any),
        "no_jobs" => Ok(PublicationFilter::NoJobs),
        "pending" => Ok(PublicationFilter::Pending),
        "published" => Ok(PublicationFilter::Published),
        _ => Err("Choose a publication status.".to_owned()),
    }
}
