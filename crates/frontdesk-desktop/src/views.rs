use crate::dto::{
    ActivityView, HistoryDetailView, HistoryMonthView, HistoryRowView, HistoryWeekView,
    MonthWeekView, NoteView, PublicationJobView, ShiftKey, ShiftReportView, ShiftView,
    TemplateView, WeekReportsView, WeekSpanView,
};
use frontdesk_core::history::{
    HistoryDetail, HistoryMonth, HistoryRow, HistoryWeek, ShiftDetails, ShiftReportLookup,
    WeekReports, WeekSpan,
};
use frontdesk_core::publication::{JobStatus, PublicationStage};
use frontdesk_core::{Activity, Shift, ShiftLog};

pub(crate) fn shift_view(log: &ShiftLog, shift: Shift) -> Result<ShiftView, String> {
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
        draft: log
            .shift_draft(shift)
            .map_err(|error| format!("Could not load the shift draft: {error}"))?,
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
pub(crate) fn jobs_view(jobs: Vec<JobStatus>) -> Vec<PublicationJobView> {
    jobs.into_iter()
        .map(|job| PublicationJobView {
            id: job.id,
            file_name: job.file_name,
            stage: job.stage.to_string(),
            can_retry: job.stage != PublicationStage::Complete,
        })
        .collect()
}

impl From<HistoryRow> for HistoryRowView {
    fn from(row: HistoryRow) -> Self {
        Self {
            shift: row.shift.into(),
            activity_count: row.activity_count,
            note_count: row.note_count,
            publication_count: row.publication_count,
            published_count: row.published_count,
            imported_count: row.imported_count,
            report_activity_count: row.report_activity_count,
            report_note_count: row.report_note_count,
        }
    }
}

impl From<WeekSpan> for WeekSpanView {
    fn from(span: WeekSpan) -> Self {
        Self {
            start: span.start.to_string(),
            end: span.end.to_string(),
            weeks_ago: span.weeks_ago,
        }
    }
}

pub(crate) fn history_week_view(week: HistoryWeek) -> HistoryWeekView {
    HistoryWeekView {
        today: week.today.to_string(),
        week: week.week.into(),
        recent: week.recent.into_iter().map(WeekSpanView::from).collect(),
        earlier: week.earlier.map(|date| date.to_string()),
        later: week.later.map(|date| date.to_string()),
        rows: week.rows.into_iter().map(HistoryRowView::from).collect(),
        shift_count: week.shift_count,
    }
}

pub(crate) fn week_reports_view(reports: WeekReports) -> WeekReportsView {
    WeekReportsView {
        week: history_week_view(reports.week),
        changed: reports.changed.into_iter().map(ShiftKey::from).collect(),
        unreadable: reports.unreadable.into_iter().map(ShiftKey::from).collect(),
        incomplete: reports.incomplete,
    }
}

pub(crate) fn history_month_view(month: HistoryMonth) -> HistoryMonthView {
    HistoryMonthView {
        month: month.month,
        previous: month.previous,
        next: month.next,
        weeks: month
            .weeks
            .into_iter()
            .map(|week| MonthWeekView {
                span: week.span.into(),
                shift_count: week.shift_count,
                available: week.available,
            })
            .collect(),
    }
}

pub(crate) fn history_detail_view(
    shift: Shift,
    detail: HistoryDetail,
    details: Option<ShiftDetails>,
) -> HistoryDetailView {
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
        imported_reports: detail.imported_reports,
        details,
    }
}

pub(crate) fn shift_report_view(lookup: ShiftReportLookup) -> ShiftReportView {
    let mut view = ShiftReportView {
        status: "unneeded",
        file_name: None,
        reason: None,
        incomplete: false,
    };
    match lookup {
        ShiftReportLookup::Unneeded => {}
        ShiftReportLookup::Imported { file_name } => {
            view.status = "imported";
            view.file_name = Some(file_name);
        }
        ShiftReportLookup::Missing { incomplete } => {
            view.status = "missing";
            view.incomplete = incomplete;
        }
        ShiftReportLookup::Unreadable { file_name, reason } => {
            view.status = "unreadable";
            view.file_name = Some(file_name);
            view.reason = Some(reason);
        }
    }
    view
}
