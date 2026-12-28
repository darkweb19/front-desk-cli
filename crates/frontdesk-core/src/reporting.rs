use std::fs::File;
use std::io::{self, Cursor, Seek, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;
use thiserror::Error;

use crate::file_install::install_new_file;
use crate::pdf::{PdfError, render_word_pdf};
use crate::publisher::ReportName;
use crate::report::{ReportError, render_docx_with_guards};
use crate::weather;
use crate::{Activity, Error, Note, Shift, ShiftGuards, ShiftLog};

pub const WEATHER_UNAVAILABLE: &str = "Weather unavailable";

/// Activities and handover notes read from one SQLite snapshot.
pub struct ReportSnapshot {
    pub shift: Shift,
    pub activities: Vec<Activity>,
    pub notes: Vec<Note>,
    pub guards: ShiftGuards,
    pub weather: String,
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("the shift cannot be represented by a report filename")]
    InvalidReportName,
    #[error(transparent)]
    Document(#[from] ReportError),
    #[error(transparent)]
    Pdf(#[from] PdfError),
    #[error("could not prepare the report: {0}")]
    Workspace(#[from] io::Error),
    #[error("could not install {destination}: {source}")]
    Install {
        destination: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// A validated PDF rendered from a report snapshot.
///
/// Keeping this artifact lets the desktop show and export identical PDF bytes.
pub struct RenderedPdf {
    name: ReportName,
    bytes: Vec<u8>,
}

impl RenderedPdf {
    /// Return the validated PDF bytes for an embedded viewer.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Install these exact bytes under the snapshot's canonical report name.
    pub fn export(&self, directory: &Path) -> Result<PathBuf, ExportError> {
        let destination = directory.join(self.name.pdf_basename());
        let mut staged = NamedTempFile::new_in(directory)?;
        staged.write_all(&self.bytes)?;
        staged.as_file().sync_all()?;
        let staged = staged.into_temp_path();
        install(&staged, destination)
    }
}

impl ReportSnapshot {
    pub fn load(log: &mut ShiftLog, shift: Shift) -> Result<Self, Error> {
        Self::load_with_weather(log, shift, || weather_or_unavailable(weather::toronto))
    }

    /// Load report data and attach a weather value produced after the database
    /// snapshot is committed. The fetcher parameter also lets tests use a
    /// deterministic offline value.
    pub fn load_with_weather(
        log: &mut ShiftLog,
        shift: Shift,
        fetch_weather: impl FnOnce() -> String,
    ) -> Result<Self, Error> {
        let transaction = log.connection.unchecked_transaction()?;
        let activities = log.activities(shift)?;
        let notes = log.notes(shift)?;
        let guards = log.shift_guards(shift)?;
        transaction.commit()?;
        let weather = fetch_weather();
        Ok(Self {
            shift,
            activities,
            notes,
            guards,
            weather,
        })
    }

    /// Compare current saved report rows to this snapshot in one SQLite read
    /// transaction. Weather is intentionally excluded because it is an
    /// external observation rather than saved shift data.
    pub fn matches_saved_data(&self, log: &mut ShiftLog) -> Result<bool, Error> {
        let transaction = log.connection.unchecked_transaction()?;
        let activities = log.activities(self.shift)?;
        let notes = log.notes(self.shift)?;
        let guards = log.shift_guards(self.shift)?;
        transaction.commit()?;
        Ok(self.activities == activities
            && self.notes == notes
            && self.guards.saved == guards.saved
            && self.guards.details == guards.details)
    }

    /// Show the same guard handoff as the document without adding fixed rows to the log.
    pub fn preview_text(&self) -> String {
        let guards = &self.guards.details;
        let mut text = format!(
            "Shift: {}\nHours: {} to {}\nOn duty: {}\nRelieved: {}\nRelieved by: {}\nWeather: {}\n\n{}\nActivities:\n",
            self.shift,
            guards.start_time,
            guards.end_time,
            guards.on_duty,
            guards.relieved,
            guards.relieving,
            self.weather,
            guards.opening_description(),
        );
        if self.activities.is_empty() {
            text.push_str("  (none)\n");
        }
        for activity in &self.activities {
            text.push_str(&format!(
                "  {}  {}\n",
                activity.label_for_shift(self.shift),
                activity.message
            ));
        }
        text.push_str(&guards.closing_description());
        text.push_str("\n\n");
        text.push_str(&guards.handoff_heading());
        text.push('\n');
        if self.notes.is_empty() {
            text.push_str("  (none)\n");
        }
        for note in &self.notes {
            text.push_str(&format!("  {}\n", note.message));
        }
        text
    }

    pub fn export_word(&self, directory: &Path) -> Result<PathBuf, ExportError> {
        let name = self.report_name()?;
        let destination = directory.join(name.word_basename());
        let mut staged = NamedTempFile::new_in(directory)?;
        self.render_word(staged.as_file_mut())?;
        staged.as_file().sync_all()?;
        let staged = staged.into_temp_path();
        install(&staged, destination)
    }

    pub fn export_pdf(&self, directory: &Path) -> Result<PathBuf, ExportError> {
        self.render_pdf()?.export(directory)
    }

    /// Render and validate a PDF while retaining its bytes for display or export.
    pub fn render_pdf(&self) -> Result<RenderedPdf, ExportError> {
        let name = self.report_name()?;
        let mut word = Cursor::new(Vec::new());
        self.render_word(&mut word)?;
        let bytes = render_word_pdf(word.get_ref(), Path::new(&name.pdf_basename()))?;
        Ok(RenderedPdf { name, bytes })
    }

    pub(crate) fn report_name(&self) -> Result<ReportName, ExportError> {
        ReportName::new(self.shift.date(), self.shift.code()).ok_or(ExportError::InvalidReportName)
    }

    pub(crate) fn write_word(&self, path: &Path) -> Result<(), ExportError> {
        let mut file = File::create_new(path)?;
        self.render_word(&mut file)?;
        file.sync_all()?;
        Ok(())
    }

    fn render_word(&self, writer: impl Write + Seek) -> Result<(), ReportError> {
        // The snapshot already resolved either a shift assignment or template defaults.
        // Use those same names and hours for every export, including the PDF conversion input.
        render_docx_with_guards(
            self.shift,
            &self.activities,
            &self.notes,
            &self.weather,
            &self.guards.details,
            writer,
        )
    }
}

fn install(source_path: &Path, destination: PathBuf) -> Result<PathBuf, ExportError> {
    install_new_file(source_path, &destination).map_err(|source| ExportError::Install {
        destination: destination.clone(),
        source,
    })?;
    Ok(destination)
}

fn weather_or_unavailable<E>(fetch_weather: impl FnOnce() -> Result<String, E>) -> String {
    fetch_weather().unwrap_or_else(|_| WEATHER_UNAVAILABLE.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn pdf_fixture(page_count: usize) -> Vec<u8> {
        let mut bytes = b"%PDF-1.7\n".to_vec();
        let mut offsets = vec![0usize];
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {page_count} >>",
                (0..page_count)
                    .map(|page| format!("{} 0 R", page + 3))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
            .into_bytes(),
        ];
        for page in 0..page_count {
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> /Contents {} 0 R >>",
                    page_count + page + 3
                )
                .into_bytes(),
            );
        }
        for _ in 0..page_count {
            objects.push(b"<< /Length 0 >>\nstream\n\nendstream".to_vec());
        }

        for (index, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            bytes.extend_from_slice(object);
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref_offset = bytes.len();
        bytes.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        bytes.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        bytes
    }

    #[test]
    fn full_report_renders_two_letter_pages_without_a_converter_process() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        for index in 1..=crate::report::TEMPLATE_ACTIVITY_ROWS {
            let message = format!("Checked zone {index:02}");
            log.record_at(shift, shift.parse_activity_time("10:30").unwrap(), &message)
                .unwrap();
        }
        log.add_note(shift, "Handover résumé\nParcel expected")
            .unwrap();
        let snapshot = ReportSnapshot::load_with_weather(&mut log, shift, || {
            "Light Snow / -1.2 °C".to_owned()
        })
        .unwrap();

        let rendered = snapshot.render_pdf().unwrap();
        let document = lopdf::Document::load_mem(rendered.bytes()).unwrap();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 2);
        for id in pages.values() {
            let media_box = document
                .get_dictionary(*id)
                .unwrap()
                .get(b"MediaBox")
                .unwrap()
                .as_array()
                .unwrap();
            assert_eq!(media_box[2].as_float().unwrap(), 612.0);
            assert_eq!(media_box[3].as_float().unwrap(), 792.0);
            let content = document.get_and_decode_page_content(*id).unwrap();
            assert!(
                content
                    .operations
                    .iter()
                    .any(|operation| operation.operator == "BT")
            );
        }
    }

    #[test]
    fn a_long_report_adds_pdf_pages_without_ending_on_a_blank_one() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        let mut recorded = 0;
        // 24 entries fill the template. 60 once left a blank third page.
        for (count, expected_pages) in [(24, 2), (60, 2), (100, 3)] {
            for index in recorded + 1..=count {
                log.record_at(shift, time, &format!("Checked zone {index:03}"))
                    .unwrap();
            }
            recorded = count;
            let snapshot =
                ReportSnapshot::load_with_weather(&mut log, shift, || "Clear".to_owned()).unwrap();
            let output = tempfile::tempdir().unwrap();
            let path = snapshot.export_pdf(output.path()).unwrap();

            let document = lopdf::Document::load(&path).unwrap();
            let pages = document.get_pages();
            assert_eq!(pages.len(), expected_pages, "{count} activities");
            for (number, id) in pages {
                let content = document.get_and_decode_page_content(id).unwrap();
                assert!(
                    content
                        .operations
                        .iter()
                        .any(|operation| operation.operator == "BT"),
                    "page {number} of {count} activities is blank"
                );
            }
            // PDF text runs can wrap or split at any character.
            let text: String = crate::local_reports::read_report(&path)
                .unwrap()
                .text
                .split_whitespace()
                .collect();
            let mut after = 0;
            for index in 1..=count {
                let entry = format!("Checkedzone{index:03}");
                let found = text[after..]
                    .find(&entry)
                    .unwrap_or_else(|| panic!("{entry} missing or out of order"));
                after += found + entry.len();
            }
        }
    }

    #[test]
    fn exporting_the_retained_pdf_preserves_its_validated_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let bytes = pdf_fixture(1);
        let fixture = directory.path().join("fixture.pdf");
        std::fs::write(&fixture, &bytes).unwrap();
        crate::pdf::validate_pdf(&fixture).unwrap();

        let rendered = RenderedPdf {
            name: ReportName::new(NaiveDate::from_ymd_opt(2026, 8, 15).unwrap(), 2).unwrap(),
            bytes: bytes.clone(),
        };
        let exported = rendered.export(directory.path()).unwrap();

        assert_eq!(exported.file_name().unwrap(), "202608152.pdf");
        assert_eq!(std::fs::read(&exported).unwrap(), bytes);
        crate::pdf::validate_pdf(&exported).unwrap();
    }

    #[test]
    fn snapshot_keeps_weather_and_detects_changes_to_saved_rows() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let time = shift.parse_activity_time("10:30").unwrap();
        log.record_at(shift, time, "Checked the lobby").unwrap();
        log.add_note(shift, "Parcel expected").unwrap();

        let snapshot = ReportSnapshot::load_with_weather(&mut log, shift, || {
            "Light Snow / -1.2 °C".to_owned()
        })
        .unwrap();
        assert_eq!(snapshot.weather, "Light Snow / -1.2 °C");
        assert!(snapshot.matches_saved_data(&mut log).unwrap());

        log.add_note(shift, "Updated handover").unwrap();
        assert!(!snapshot.matches_saved_data(&mut log).unwrap());
    }

    #[test]
    fn a_guard_change_invalidates_a_snapshot_without_changing_its_captured_names() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut details = crate::GuardDetails {
            on_duty: "Casey Example".into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        log.save_shift_guards(shift, &details, None).unwrap();
        let snapshot =
            ReportSnapshot::load_with_weather(&mut log, shift, || WEATHER_UNAVAILABLE.to_owned())
                .unwrap();
        assert!(snapshot.matches_saved_data(&mut log).unwrap());

        details.relieving = "Avery Example".into();
        log.save_shift_guards(shift, &details, None).unwrap();
        assert!(!snapshot.matches_saved_data(&mut log).unwrap());
        assert_eq!(snapshot.guards.details.relieving, "Taylor Example");

        // New hours alone also need a new preview.
        let snapshot =
            ReportSnapshot::load_with_weather(&mut log, shift, || WEATHER_UNAVAILABLE.to_owned())
                .unwrap();
        details.end_time = "19:00".into();
        log.save_shift_guards(shift, &details, None).unwrap();
        assert!(!snapshot.matches_saved_data(&mut log).unwrap());
    }

    #[test]
    fn weather_request_failure_uses_the_legacy_fallback() {
        assert_eq!(
            weather_or_unavailable(|| Err::<String, _>("offline")),
            WEATHER_UNAVAILABLE
        );
    }
}
