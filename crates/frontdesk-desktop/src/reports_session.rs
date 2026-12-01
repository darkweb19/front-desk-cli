use std::path::{Path, PathBuf};

use frontdesk_core::publication::{JobStatus, PublicationQueue};
use frontdesk_core::report::MAX_ACTIVITIES;
use frontdesk_core::reporting::{ReportSnapshot, WEATHER_UNAVAILABLE};
use frontdesk_core::{Shift, ShiftLog};

pub(crate) struct ReportsSession {
    database_path: PathBuf,
    shift: Shift,
    snapshot: Option<ReportSnapshot>,
}

pub(crate) struct ReportPreview {
    pub(crate) text: String,
    pub(crate) can_generate: bool,
}

pub(crate) enum ReportAction {
    ExportWord(PathBuf),
    ExportPdf(PathBuf),
    GenerateAndPublish {
        reports: PathBuf,
        archive: PathBuf,
    },
    PublishWord {
        source: PathBuf,
        reports: PathBuf,
        archive: PathBuf,
    },
    Retry(i64),
}

impl ReportsSession {
    pub(crate) fn new(database_path: PathBuf, shift: Shift) -> Self {
        Self {
            database_path,
            shift,
            snapshot: None,
        }
    }

    /// Reload the selected shift and replace the snapshot used by report actions.
    pub(crate) fn refresh(&mut self) -> Result<ReportPreview, String> {
        // A failed refresh must not leave an older snapshot available to actions.
        self.snapshot = None;
        let mut log = self.open_log()?;
        let snapshot = ReportSnapshot::load(&mut log, self.shift)
            .map_err(|error| format!("Could not refresh the report preview: {error}"))?;
        let can_generate = snapshot.activities.len() <= MAX_ACTIVITIES;
        let text = render_preview(&snapshot, can_generate);
        self.snapshot = Some(snapshot);
        Ok(ReportPreview { text, can_generate })
    }

    /// Publication history is read independently of whether a preview was refreshed.
    pub(crate) fn jobs(&self) -> Result<Vec<JobStatus>, String> {
        let log = self.open_log()?;
        let queue = self.publication_queue(&log);
        queue
            .jobs()
            .map_err(|error| format!("Could not load publication jobs: {error}"))
    }

    pub(crate) fn perform(&self, action: ReportAction) -> Result<String, String> {
        match action {
            ReportAction::ExportWord(directory) => {
                let snapshot = self.snapshot_for_generation()?;
                let path = snapshot
                    .export_word(&directory)
                    .map_err(|error| format!("Could not create the Word report: {error}"))?;
                Ok(format!("Created Word report: {}", path.display()))
            }
            ReportAction::ExportPdf(directory) => {
                let snapshot = self.snapshot_for_generation()?;
                let path = snapshot
                    .export_pdf(&directory)
                    .map_err(|error| format!("Could not create the PDF report: {error}"))?;
                Ok(format!("Created PDF report: {}", path.display()))
            }
            ReportAction::GenerateAndPublish { reports, archive } => {
                let snapshot = self.snapshot_for_generation()?;
                let log = self.open_log()?;
                let queue = self.publication_queue(&log);
                let id = queue
                    .enqueue_snapshot(snapshot, &reports, &archive)
                    .map_err(|error| {
                        format!("Could not queue the report for publication: {error}")
                    })?;
                finish_publication(&queue, id)
            }
            ReportAction::PublishWord {
                source,
                reports,
                archive,
            } => {
                let log = self.open_log()?;
                let queue = self.publication_queue(&log);
                let id = queue
                    .enqueue_word(&source, &reports, &archive)
                    .map_err(|error| {
                        format!("Could not queue the Word report for publication: {error}")
                    })?;
                finish_publication(&queue, id)
            }
            ReportAction::Retry(id) => {
                let log = self.open_log()?;
                let queue = self.publication_queue(&log);
                queue
                    .resume(id)
                    .map_err(|error| {
                        format!(
                            "Publication job {id} could not finish: {error}. Retry job {id} to continue."
                        )
                    })
                    .map(|published| format_published(id, &published.pdf, &published.archive))
            }
        }
    }

    fn snapshot_for_generation(&self) -> Result<&ReportSnapshot, String> {
        let snapshot = self
            .snapshot
            .as_ref()
            .ok_or_else(|| "Refresh the report preview before generating a report.".to_owned())?;
        validate_activity_count(snapshot)?;
        Ok(snapshot)
    }

    fn open_log(&self) -> Result<ShiftLog, String> {
        ShiftLog::open(&self.database_path)
            .map_err(|error| format!("Could not open local activity storage: {error}"))
    }

    fn publication_queue<'a>(&self, log: &'a ShiftLog) -> PublicationQueue<'a> {
        PublicationQueue::new(log, self.database_path.with_file_name("publication"))
    }
}

fn finish_publication(queue: &PublicationQueue<'_>, id: i64) -> Result<String, String> {
    queue
        .resume(id)
        .map_err(|error| {
            format!(
                "Publication job {id} was queued but could not finish: {error}. Retry job {id} to continue."
            )
        })
        .map(|published| format_published(id, &published.pdf, &published.archive))
}

fn format_published(id: i64, pdf: &Path, archive: &Path) -> String {
    format!(
        "Publication job {id} completed.\nPublished PDF: {}\nArchived Word report: {}",
        pdf.display(),
        archive.display()
    )
}

fn validate_activity_count(snapshot: &ReportSnapshot) -> Result<(), String> {
    let count = snapshot.activities.len();
    if count > MAX_ACTIVITIES {
        Err(format!(
            "This report contains {count} activities. A maximum of {MAX_ACTIVITIES} activities is allowed. Remove activities and refresh the preview before generating it."
        ))
    } else {
        Ok(())
    }
}

fn render_preview(snapshot: &ReportSnapshot, can_generate: bool) -> String {
    let mut text = format!(
        "Shift: {}\nWeather: {WEATHER_UNAVAILABLE}\nActivities:\n",
        snapshot.shift
    );
    if snapshot.activities.is_empty() {
        text.push_str("  (none)\n");
    } else {
        for activity in &snapshot.activities {
            text.push_str(&format!(
                "  {}  {}\n",
                activity.label_for_shift(snapshot.shift),
                activity.message
            ));
        }
    }
    text.push_str("Handover notes:\n");
    if snapshot.notes.is_empty() {
        text.push_str("  (none)\n");
    } else {
        for note in &snapshot.notes {
            text.push_str(&format!("  {}\n", note.message));
        }
    }
    if !can_generate {
        text.push_str(&format!(
            "\nValidation: this report has {} activities. The maximum is {MAX_ACTIVITIES}. Remove activities before generating the report.\n",
            snapshot.activities.len()
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_and_exports_keep_the_refreshed_snapshot_until_next_refresh() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let log = ShiftLog::open(&database_path).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        let first = log.record_at(shift, time, "Checked lobby").unwrap();
        log.add_note(shift, "First handover").unwrap();
        log.add_note(shift, "Second handover").unwrap();
        drop(log);

        let mut session = ReportsSession::new(database_path.clone(), shift);
        let preview = session.refresh().unwrap();
        assert!(preview.can_generate);
        assert!(preview.text.contains("Shift: 2026-08-15 / Shift 2"));
        assert!(preview.text.contains("Weather: Weather unavailable"));
        assert!(preview.text.contains("10:30  Checked lobby"));
        assert!(
            preview.text.find("First handover").unwrap()
                < preview.text.find("Second handover").unwrap()
        );

        let log = ShiftLog::open(&database_path).unwrap();
        log.edit_activity(shift, first.id, None, "Updated lobby check")
            .unwrap();
        log.add_note(shift, "Third handover").unwrap();
        drop(log);

        let reports = directory.path().join("reports");
        std::fs::create_dir(&reports).unwrap();
        let message = session
            .perform(ReportAction::ExportWord(reports.clone()))
            .unwrap();
        assert!(message.contains("Created Word report:"));
        assert!(reports.join("202608152.docx").is_file());
        let cached = session.snapshot.as_ref().unwrap();
        assert_eq!(cached.activities[0].message, "Checked lobby");
        assert_eq!(cached.notes.len(), 2);

        let refreshed = session.refresh().unwrap();
        assert!(refreshed.can_generate);
        assert!(refreshed.text.contains("Updated lobby check"));
        assert!(refreshed.text.contains("Third handover"));
    }

    #[test]
    fn activity_limit_is_reported_in_preview_and_blocks_generation() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let log = ShiftLog::open(&database_path).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        for index in 0..MAX_ACTIVITIES {
            log.record_at(shift, time, &format!("Activity {index}"))
                .unwrap();
        }
        drop(log);

        let mut session = ReportsSession::new(database_path.clone(), shift);
        assert!(session.refresh().unwrap().can_generate);

        let log = ShiftLog::open(&database_path).unwrap();
        log.record_at(shift, time, "One activity too many").unwrap();
        drop(log);

        let preview = session.refresh().unwrap();
        assert!(!preview.can_generate);
        assert!(preview.text.contains("25 activities"));
        assert!(preview.text.contains("maximum is 24"));
        let error = session
            .perform(ReportAction::ExportWord(directory.path().to_path_buf()))
            .unwrap_err();
        assert!(error.contains("maximum of 24 activities is allowed"));
    }

    #[test]
    fn publication_history_can_be_loaded_without_a_preview() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let session = ReportsSession::new(database_path, shift);
        assert!(session.jobs().unwrap().is_empty());
    }
}
