use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use frontdesk_core::publication::{JobStatus, PublicationQueue};
use frontdesk_core::reporting::ReportSnapshot;
use frontdesk_core::{Shift, ShiftLog};

static NEXT_PREVIEW_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) struct ReportsSession {
    database_path: PathBuf,
    shift: Shift,
    snapshot: Option<ReportSnapshot>,
    preview_id: Option<u64>,
    preview_pdf: Option<frontdesk_core::reporting::RenderedPdf>,
    preview_pdf_error: Option<String>,
}

pub(crate) struct ReportPreview {
    pub(crate) text: String,
    pub(crate) preview_id: u64,
    pub(crate) pdf_available: bool,
    pub(crate) pdf_error: Option<String>,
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
            preview_id: None,
            preview_pdf: None,
            preview_pdf_error: None,
        }
    }

    /// Keep the prepared report until its saved data changes or a refresh is requested.
    pub(crate) fn refresh(&mut self, force: bool) -> Result<ReportPreview, String> {
        self.refresh_with(ReportSnapshot::load, true, force)
    }

    /// Prepare a fresh snapshot without rendering a PDF. Word exports only
    /// need the validated report snapshot, while PDF export requests the
    /// rendered artifact through [`Self::refresh`]. Publication converts the
    /// queued Word snapshot itself. Keeping this distinction avoids rendering
    /// a PDF the caller cannot use.
    pub(crate) fn refresh_snapshot(&mut self) -> Result<ReportPreview, String> {
        self.refresh_with(ReportSnapshot::load, false, true)
    }

    #[cfg(test)]
    fn refresh_using(
        &mut self,
        load: impl FnOnce(&mut ShiftLog, Shift) -> Result<ReportSnapshot, frontdesk_core::Error>,
    ) -> Result<ReportPreview, String> {
        self.refresh_with(load, false, true)
    }

    fn refresh_with(
        &mut self,
        load: impl FnOnce(&mut ShiftLog, Shift) -> Result<ReportSnapshot, frontdesk_core::Error>,
        render_pdf: bool,
        force: bool,
    ) -> Result<ReportPreview, String> {
        let mut log = self
            .open_log()
            .inspect_err(|_| self.invalidate_snapshot())?;
        if !force && let (Some(snapshot), Some(preview_id)) = (&self.snapshot, self.preview_id) {
            match snapshot.matches_saved_data(&mut log) {
                Ok(true) => return Ok(self.preview_view(snapshot, preview_id)),
                Ok(false) => {}
                Err(error) => {
                    self.invalidate_snapshot();
                    return Err(format!(
                        "Could not check for recent report changes: {error}"
                    ));
                }
            }
        }

        // A failed refresh must not leave an older snapshot available to actions.
        self.invalidate_snapshot();
        let snapshot = load(&mut log, self.shift)
            .map_err(|error| format!("Could not refresh the report preview: {error}"))?;
        if render_pdf {
            match snapshot.render_pdf() {
                Ok(pdf) => self.preview_pdf = Some(pdf),
                Err(error) => {
                    self.preview_pdf_error =
                        Some(format!("Could not render the PDF preview: {error}"));
                }
            }
        }
        let preview_id = NEXT_PREVIEW_ID.fetch_add(1, Ordering::Relaxed);
        let preview = self.preview_view(&snapshot, preview_id);
        self.preview_id = Some(preview_id);
        self.snapshot = Some(snapshot);
        Ok(preview)
    }

    fn preview_view(&self, snapshot: &ReportSnapshot, preview_id: u64) -> ReportPreview {
        ReportPreview {
            text: snapshot.preview_text(),
            preview_id,
            pdf_available: self.preview_pdf.is_some(),
            pdf_error: self.preview_pdf_error.clone(),
        }
    }

    pub(crate) fn preview_pdf(&mut self, preview_id: u64) -> Result<Vec<u8>, String> {
        if self.preview_id != Some(preview_id) {
            return Err("Refresh the report preview before loading its PDF.".to_owned());
        }
        self.snapshot_for_generation()?;
        let pdf = self.preview_pdf.as_ref().ok_or_else(|| {
            self.preview_pdf_error.clone().unwrap_or_else(|| {
                "The PDF preview is unavailable. Refresh the report preview and try again."
                    .to_owned()
            })
        })?;
        Ok(pdf.bytes().to_vec())
    }

    /// Publication history is read independently of whether a preview was refreshed.
    pub(crate) fn jobs(&self) -> Result<Vec<JobStatus>, String> {
        let log = self.open_log()?;
        let queue = self.publication_queue(&log);
        queue
            .jobs()
            .map_err(|error| format!("Could not load publication jobs: {error}"))
    }

    pub(crate) fn perform(&mut self, action: ReportAction) -> Result<String, String> {
        match action {
            ReportAction::ExportWord(directory) => {
                self.snapshot_for_generation()?;
                let snapshot = self.snapshot.as_ref().ok_or_else(|| {
                    "Refresh the report preview before generating a report.".to_owned()
                })?;
                let path = snapshot
                    .export_word(&directory)
                    .map_err(|error| format!("Could not create the Word report: {error}"))?;
                Ok(format!("Created Word report: {}", path.display()))
            }
            ReportAction::ExportPdf(directory) => {
                self.snapshot_for_generation()?;
                let pdf = self.preview_pdf.as_ref().ok_or_else(|| {
                    let detail = self.preview_pdf_error.as_deref().unwrap_or(
                        "The PDF preview is unavailable. Refresh the report preview and try again.",
                    );
                    format!(
                        "Could not create the PDF report: {detail} Refresh the report preview after resolving this issue."
                    )
                })?;
                let path = pdf
                    .export(&directory)
                    .map_err(|error| format!("Could not create the PDF report: {error}"))?;
                Ok(format!("Created PDF report: {}", path.display()))
            }
            ReportAction::GenerateAndPublish { reports, archive } => {
                self.snapshot_for_generation()?;
                let log = self.open_log()?;
                let queue = self.publication_queue(&log);
                let snapshot = self.snapshot.as_ref().ok_or_else(|| {
                    "Refresh the report preview before generating a report.".to_owned()
                })?;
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

    fn snapshot_for_generation(&mut self) -> Result<(), String> {
        let snapshot = self
            .snapshot
            .as_ref()
            .ok_or_else(|| "Refresh the report preview before generating a report.".to_owned())?;
        // The database is shared with the CLI and other desktop instances. Do
        // not silently export a different snapshot from the one just reviewed,
        // or export an old one after saved data has changed.
        let current = self.open_log().and_then(|mut log| {
            snapshot
                .matches_saved_data(&mut log)
                .map_err(|error| format!("Could not check for recent report changes: {error}"))
        });
        match current {
            Ok(true) => Ok(()),
            Ok(false) => {
                self.invalidate_snapshot();
                Err("The saved report details have changed since this preview. Refresh the preview and review it before generating a report.".to_owned())
            }
            Err(error) => {
                self.invalidate_snapshot();
                Err(format!(
                    "{error}. Refresh the report preview and try again."
                ))
            }
        }
    }

    fn open_log(&self) -> Result<ShiftLog, String> {
        ShiftLog::open(&self.database_path)
            .map_err(|error| format!("Could not open local activity storage: {error}"))
    }

    fn invalidate_snapshot(&mut self) {
        self.snapshot = None;
        self.preview_id = None;
        self.preview_pdf = None;
        self.preview_pdf_error = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn refresh(session: &mut ReportsSession) -> Result<ReportPreview, String> {
        session.refresh_using(|log, shift| {
            ReportSnapshot::load_with_weather(log, shift, || "Test weather".to_owned())
        })
    }

    /// Like [`refresh`], but through the PDF render path the app uses.
    fn refresh_with_pdf(session: &mut ReportsSession) -> ReportPreview {
        session
            .refresh_with(
                |log, shift| {
                    ReportSnapshot::load_with_weather(log, shift, || "Test weather".to_owned())
                },
                true,
                true,
            )
            .unwrap()
    }

    fn record_activities(
        database_path: &Path,
        shift: Shift,
        numbers: std::ops::RangeInclusive<u32>,
    ) {
        let log = ShiftLog::open(database_path).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        for number in numbers {
            log.record_at(shift, time, &format!("Activity {number}"))
                .unwrap();
        }
    }

    #[test]
    fn reopening_reuses_the_preview_until_saved_report_data_changes() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let previous = refresh(&mut session).unwrap();

        let reopened = session
            .refresh_with(
                |_, _| panic!("unchanged data must not be prepared again"),
                true,
                false,
            )
            .unwrap();
        assert_eq!(reopened.preview_id, previous.preview_id);
        assert_eq!(reopened.text, previous.text);

        ShiftLog::open(&database_path)
            .unwrap()
            .add_note(shift, "Updated handover")
            .unwrap();
        let updated = session
            .refresh_with(
                |log, shift| {
                    ReportSnapshot::load_with_weather(log, shift, || "New weather".to_owned())
                },
                false,
                false,
            )
            .unwrap();
        assert_ne!(updated.preview_id, previous.preview_id);
        assert!(updated.text.contains("Updated handover"));
        assert!(updated.text.contains("New weather"));
    }

    #[test]
    fn changing_the_handoff_invalidates_export_until_the_new_names_are_previewed() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let mut log = ShiftLog::open(&database_path).unwrap();
        let mut guards = frontdesk_core::GuardDetails {
            on_duty: "Casey Example".into(),
            relieved: "Morgan".into(),
            relieving: "Taylor".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        log.save_shift_guards(shift, &guards, None).unwrap();
        let first = refresh(&mut session).unwrap();
        assert!(first.text.contains("Note to S/O Taylor:"));

        guards.relieving = "Avery".into();
        log.save_shift_guards(shift, &guards, None).unwrap();
        let error = session
            .perform(ReportAction::ExportWord(directory.path().to_owned()))
            .unwrap_err();
        assert!(error.starts_with("The saved report details have changed"));
        assert!(!directory.path().join("202608152.docx").exists());
        let next = refresh(&mut session).unwrap();
        assert_ne!(first.preview_id, next.preview_id);
        assert!(next.text.contains("site cell phone to Avery."));
        assert!(next.text.contains("Note to S/O Avery:"));
        assert!(!next.text.contains("Taylor"));
    }

    #[test]
    fn failed_reopen_clears_the_cached_preview() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let preview = refresh(&mut session).unwrap();
        std::fs::remove_file(&database_path).unwrap();
        std::fs::create_dir(&database_path).unwrap();

        assert!(session.refresh(false).is_err());
        assert!(session.snapshot.is_none());
        assert!(session.preview_pdf(preview.preview_id).is_err());
    }

    #[test]
    fn prior_preview_id_is_rejected_after_refresh() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path, shift);

        let previous = refresh(&mut session).unwrap();
        let current = refresh(&mut session).unwrap();
        assert_ne!(previous.preview_id, current.preview_id);

        let error = session.preview_pdf(previous.preview_id).unwrap_err();
        assert_eq!(error, "Refresh the report preview before loading its PDF.");
    }

    #[test]
    fn saved_data_changes_reject_the_pdf_for_the_old_preview() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let preview = refresh(&mut session).unwrap();

        let log = ShiftLog::open(&database_path).unwrap();
        log.add_note(shift, "Updated handover").unwrap();
        drop(log);

        let error = session.preview_pdf(preview.preview_id).unwrap_err();
        assert!(error.starts_with("The saved report details have changed since this preview."));
        assert!(session.snapshot.is_none());
        assert!(session.preview_id.is_none());
        assert!(session.preview_pdf.is_none());
    }

    #[test]
    fn pdf_export_uses_the_saved_preview_error_instead_of_rerendering() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path, shift);
        refresh(&mut session).unwrap();
        session.preview_pdf_error = Some(
            "Could not render the PDF preview: Install LibreOffice or set FRONTDESK_SOFFICE to its executable"
                .to_owned(),
        );

        let error = session
            .perform(ReportAction::ExportPdf(directory.path().to_path_buf()))
            .unwrap_err();

        assert!(error.contains("Install LibreOffice"));
        assert!(error.contains("Refresh the report preview after resolving this issue."));
        assert!(!directory.path().join("202608152.pdf").exists());
    }

    #[test]
    fn changed_data_requires_a_new_preview_before_export() {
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
        let preview = refresh(&mut session).unwrap();
        assert!(preview.text.contains("Shift: 2026-08-15 / Shift 2"));
        assert!(preview.text.contains(&format!(
            "Weather: {}",
            session.snapshot.as_ref().unwrap().weather
        )));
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
        let error = session
            .perform(ReportAction::ExportWord(reports.clone()))
            .unwrap_err();
        assert!(error.starts_with("The saved report details have changed since this preview."));
        assert!(!reports.join("202608152.docx").exists());
        assert!(session.snapshot.is_none());

        let refreshed = refresh(&mut session).unwrap();
        assert!(refreshed.text.contains("Updated lobby check"));
        assert!(refreshed.text.contains("Third handover"));

        session
            .perform(ReportAction::ExportWord(reports.clone()))
            .unwrap();
        let file = std::fs::File::open(reports.join("202608152.docx")).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains("Updated lobby check"));
        assert!(xml.contains("First handover"));
        assert!(xml.contains("Second handover"));
        assert!(xml.contains("Third handover"));
        assert!(!xml.contains("Checked lobby"));
    }

    #[test]
    fn note_only_changes_block_pdf_and_activity_changes_block_publication() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        refresh(&mut session).unwrap();

        let log = ShiftLog::open(&database_path).unwrap();
        log.add_note(shift, "New handover").unwrap();
        drop(log);
        let error = session
            .perform(ReportAction::ExportPdf(directory.path().to_path_buf()))
            .unwrap_err();
        assert!(error.starts_with("The saved report details have changed since this preview."));
        assert!(!directory.path().join("202608152.pdf").exists());

        refresh(&mut session).unwrap();
        let log = ShiftLog::open(&database_path).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        log.record_at(shift, time, "New activity").unwrap();
        drop(log);
        let error = session
            .perform(ReportAction::GenerateAndPublish {
                reports: directory.path().join("reports"),
                archive: directory.path().join("archive"),
            })
            .unwrap_err();
        assert!(error.starts_with("The saved report details have changed since this preview."));
        assert!(session.jobs().unwrap().is_empty());
    }

    #[test]
    fn failed_freshness_check_invalidates_the_old_preview() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let preview = refresh(&mut session).unwrap();
        std::fs::remove_file(&database_path).unwrap();
        std::fs::create_dir(&database_path).unwrap();

        let error = session
            .perform(ReportAction::ExportWord(directory.path().to_path_buf()))
            .unwrap_err();
        assert!(error.contains("Refresh the report preview"));
        assert!(session.snapshot.is_none());
        assert_eq!(
            session.preview_pdf(preview.preview_id).unwrap_err(),
            "Refresh the report preview before loading its PDF."
        );
    }

    #[test]
    fn shifts_of_any_length_preview_and_export_the_same_pdf() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let mut recorded = 0;

        for count in [24, 25, 60] {
            record_activities(&database_path, shift, recorded + 1..=count);
            recorded = count;

            let preview = refresh_with_pdf(&mut session);
            assert_eq!(preview.pdf_error, None, "{count} activities");
            assert!(preview.pdf_available, "{count} activities");
            assert!(preview.text.contains(&format!("Activity {count}")));
            let previewed = session.preview_pdf(preview.preview_id).unwrap();
            assert!(previewed.starts_with(b"%PDF-"));

            let exports = directory.path().join(count.to_string());
            std::fs::create_dir(&exports).unwrap();
            session
                .perform(ReportAction::ExportPdf(exports.clone()))
                .unwrap();
            session
                .perform(ReportAction::ExportWord(exports.clone()))
                .unwrap();
            assert_eq!(
                std::fs::read(exports.join("202608152.pdf")).unwrap(),
                previewed
            );
            let file = std::fs::File::open(exports.join("202608152.docx")).unwrap();
            let mut xml = String::new();
            zip::ZipArchive::new(file)
                .unwrap()
                .by_name("word/document.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            assert!(xml.contains(&format!("Activity {count}")));
        }
    }

    #[test]
    fn a_new_activity_makes_a_long_report_preview_stale() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        record_activities(&database_path, shift, 1..=25);
        let mut session = ReportsSession::new(database_path.clone(), shift);
        let preview = refresh_with_pdf(&mut session);
        record_activities(&database_path, shift, 26..=26);

        let error = session
            .perform(ReportAction::ExportPdf(directory.path().to_path_buf()))
            .unwrap_err();

        assert!(error.starts_with("The saved report details have changed since this preview."));
        assert!(!directory.path().join("202608152.pdf").exists());
        assert!(session.preview_pdf(preview.preview_id).is_err());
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
