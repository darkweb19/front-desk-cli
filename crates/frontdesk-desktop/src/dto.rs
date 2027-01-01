use frontdesk_core::Shift;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShiftKey {
    pub(crate) date: String,
    pub(crate) code: u8,
}

impl ShiftKey {
    pub(crate) fn parse(&self) -> Result<Shift, String> {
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
pub(crate) struct ActivityView {
    pub(crate) id: i64,
    pub(crate) time: String,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NoteView {
    pub(crate) id: i64,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TemplateView {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShiftView {
    pub(crate) shift: ShiftKey,
    pub(crate) label: String,
    pub(crate) activities: Vec<ActivityView>,
    pub(crate) notes: Vec<NoteView>,
    pub(crate) templates: Vec<TemplateView>,
    pub(crate) draft: frontdesk_core::ShiftDraft,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MutationResult {
    pub(crate) view: Option<ShiftView>,
    pub(crate) warning: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppInfo {
    pub(crate) version: String,
    pub(crate) build_revision: Option<String>,
    pub(crate) quick_capture: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportPreviewView {
    pub(crate) shift: ShiftKey,
    pub(crate) text: String,
    pub(crate) preview_id: u64,
    pub(crate) pdf_available: bool,
    pub(crate) pdf_error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicationJobView {
    pub(crate) id: i64,
    pub(crate) file_name: String,
    pub(crate) stage: String,
    pub(crate) can_retry: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryRowView {
    pub(crate) shift: ShiftKey,
    pub(crate) activity_count: usize,
    pub(crate) note_count: usize,
    pub(crate) publication_count: usize,
    pub(crate) published_count: usize,
    pub(crate) imported_count: usize,
    pub(crate) report_activity_count: usize,
    pub(crate) report_note_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryPageView {
    pub(crate) rows: Vec<HistoryRowView>,
    pub(crate) has_more: bool,
    pub(crate) offset: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WeekSpanView {
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) weeks_ago: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryWeekView {
    pub(crate) today: String,
    pub(crate) week: WeekSpanView,
    pub(crate) recent: Vec<WeekSpanView>,
    pub(crate) earlier: Option<String>,
    pub(crate) later: Option<String>,
    pub(crate) rows: Vec<HistoryRowView>,
    pub(crate) shift_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WeekReportsView {
    pub(crate) week: HistoryWeekView,
    pub(crate) changed: Vec<ShiftKey>,
    pub(crate) unreadable: Vec<ShiftKey>,
    pub(crate) incomplete: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MonthWeekView {
    #[serde(flatten)]
    pub(crate) span: WeekSpanView,
    pub(crate) shift_count: usize,
    pub(crate) available: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryMonthView {
    pub(crate) month: String,
    pub(crate) previous: Option<String>,
    pub(crate) next: Option<String>,
    pub(crate) weeks: Vec<MonthWeekView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryDetailView {
    pub(crate) shift: ShiftKey,
    pub(crate) activities: Vec<ActivityView>,
    pub(crate) notes: Vec<NoteView>,
    pub(crate) publications: Vec<PublicationJobView>,
    pub(crate) imported_reports: Vec<frontdesk_core::history::ImportedReport>,
    pub(crate) details: Option<frontdesk_core::history::ShiftDetails>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShiftReportView {
    pub(crate) status: &'static str,
    pub(crate) file_name: Option<String>,
    pub(crate) reason: Option<String>,
    pub(crate) incomplete: bool,
}
