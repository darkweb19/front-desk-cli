//! The header details History shows for a shift logged in FrontDesk.

use std::path::Path;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::local_reports::read_report_as;
use crate::publication::PublicationQueue;
use crate::reporting::is_observation;
use crate::{Error, Shift, ShiftLog};

use super::{HistoryError, records};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftDetails {
    /// The names and hours are those saved for the shift, never the
    /// template's defaults.
    pub guard: Option<String>,
    pub relieved: Option<String>,
    pub relieved_by: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub address: Option<String>,
    pub weather: Option<String>,
}

impl ShiftLog {
    /// The details of a shift with saved activities or notes, `None` without
    /// either. The weather is the one printed in the shift's newest readable
    /// Word report, or else the observation saved with the shift.
    pub fn shift_details(
        &self,
        shift: Shift,
        spool_root: &Path,
    ) -> Result<Option<ShiftDetails>, HistoryError> {
        let logged: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM activity WHERE shift_date = ?1 AND shift_code = ?2)
                 OR EXISTS(SELECT 1 FROM handover_note WHERE shift_date = ?1 AND shift_code = ?2)",
            params![shift.date().to_string(), shift.code()],
            |row| row.get(0),
        )?;
        if !logged {
            return Ok(None);
        }

        let guards = self.shift_guards(shift)?;
        let saved = guards.saved.then_some(guards.details);
        let weather = match self.printed_weather(shift, spool_root)? {
            Some(weather) => Some(weather),
            None => self.saved_weather(shift)?,
        };
        Ok(Some(ShiftDetails {
            guard: saved.as_ref().map(|saved| saved.on_duty.clone()),
            relieved: saved.as_ref().map(|saved| saved.relieved.clone()),
            relieved_by: saved.as_ref().map(|saved| saved.relieving.clone()),
            start_time: saved.as_ref().map(|saved| saved.start_time.clone()),
            end_time: saved.map(|saved| saved.end_time),
            address: Some(crate::report::template_site_address().map_err(Error::GuardTemplate)?),
            weather,
        }))
    }

    /// The weather in the newest recorded Word copy that can be read and
    /// states it. A copy that cannot is passed over.
    fn printed_weather(
        &self,
        shift: Shift,
        spool_root: &Path,
    ) -> Result<Option<String>, HistoryError> {
        let recorded =
            PublicationQueue::new(self, spool_root.to_owned()).recorded_reports(shift)?;
        Ok(recorded
            .into_iter()
            .filter(|copy| {
                Path::new(&copy.file_name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("docx"))
            })
            .find_map(|copy| {
                let report = read_report_as(&copy.path, &copy.file_name).ok()?;
                records::header_weather(&report.text).filter(|weather| is_observation(weather))
            }))
    }

    fn saved_weather(&self, shift: Shift) -> Result<Option<String>, HistoryError> {
        Ok(self
            .connection
            .query_row(
                "SELECT weather FROM shift_weather WHERE shift_date = ?1 AND shift_code = ?2",
                params![shift.date().to_string(), shift.code()],
                |row| row.get(0),
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::GuardDetails;
    use crate::publication::PublicationStage;
    use crate::reporting::{ReportSnapshot, WEATHER_UNAVAILABLE};

    struct Fixture {
        directory: tempfile::TempDir,
        log: ShiftLog,
        shift: Shift,
    }

    impl Fixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
            Self {
                directory,
                log,
                shift: Shift::parse("2026-08-15", 2).unwrap(),
            }
        }

        fn spool(&self) -> PathBuf {
            self.directory.path().join("publication")
        }

        fn details(&self) -> Option<ShiftDetails> {
            self.log.shift_details(self.shift, &self.spool()).unwrap()
        }

        fn weather(&self) -> Option<String> {
            self.details().unwrap().weather
        }

        fn save_weather(&self, weather: &str) {
            self.log
                .connection
                .execute(
                    "INSERT INTO shift_weather VALUES (?1, ?2, ?3)",
                    params![self.shift.date().to_string(), self.shift.code(), weather],
                )
                .unwrap();
        }

        /// Queue a publication job without its files.
        fn job(&self, spool_name: &str, file_name: &str) {
            let root = self.directory.path().join("roots");
            let word = self.directory.path().join(file_name);
            fs::write(&word, b"Sample report").unwrap();
            fs::create_dir_all(&root).unwrap();
            let id = PublicationQueue::new(&self.log, self.spool())
                .enqueue_word(&word, &root, &root)
                .unwrap();
            let queued: String = self
                .log
                .connection
                .query_row(
                    "SELECT spool_name FROM publication_job WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap();
            fs::rename(self.spool().join(queued), self.spool().join(spool_name)).unwrap();
            self.log
                .connection
                .execute(
                    "UPDATE publication_job SET spool_name = ?1, stage = ?2 WHERE id = ?3",
                    params![spool_name, PublicationStage::Complete as i64, id],
                )
                .unwrap();
        }

        /// Queue a job whose Word copy is this app's report with `weather`.
        fn report_job(&mut self, spool_name: &str, weather: &str) -> PathBuf {
            self.job(spool_name, "202608152.docx");
            let snapshot =
                ReportSnapshot::load_with_weather(&mut self.log, self.shift, || weather.to_owned())
                    .unwrap();
            let output = tempfile::tempdir().unwrap();
            let word = snapshot.export_word(output.path()).unwrap();
            let copy = self.spool().join(spool_name).join("202608152.docx");
            fs::copy(word, &copy).unwrap();
            copy
        }
    }

    #[test]
    fn shifts_without_saved_activities_or_notes_have_no_details() {
        let fixture = Fixture::new();
        assert_eq!(fixture.details(), None);

        fixture
            .log
            .connection
            .execute(
                "INSERT INTO imported_report (shift_date, shift_code, file_name, text)
                 VALUES ('2026-08-15', 2, '202608152.docx', 'Sample imported text')",
                [],
            )
            .unwrap();
        fixture.job("job-a", "202608152.docx");
        fixture.save_weather("Clear / 20 °C");
        assert_eq!(fixture.details(), None);

        fixture.log.add_note(fixture.shift, "Sample note").unwrap();
        assert!(fixture.details().is_some());
    }

    #[test]
    fn guards_and_hours_come_only_from_those_saved_for_the_shift() {
        let mut fixture = Fixture::new();
        fixture
            .log
            .record(fixture.shift, "Sample activity")
            .unwrap();
        let address = crate::report::template_site_address().unwrap();
        assert_eq!(
            fixture.details().unwrap(),
            ShiftDetails {
                guard: None,
                relieved: None,
                relieved_by: None,
                start_time: None,
                end_time: None,
                address: Some(address.clone()),
                weather: None,
            }
        );

        fixture
            .log
            .save_shift_guards(
                fixture.shift,
                &GuardDetails {
                    on_duty: "Casey Example".into(),
                    relieved: "Jordan Example".into(),
                    relieving: "Taylor Example".into(),
                    start_time: "23:00".into(),
                    end_time: "07:00".into(),
                },
                None,
            )
            .unwrap();
        assert_eq!(
            fixture.details().unwrap(),
            ShiftDetails {
                guard: Some("Casey Example".into()),
                relieved: Some("Jordan Example".into()),
                relieved_by: Some("Taylor Example".into()),
                start_time: Some("23:00".into()),
                end_time: Some("07:00".into()),
                address: Some(address),
                weather: None,
            }
        );
    }

    #[test]
    fn weather_comes_from_the_newest_word_copy_that_states_it() {
        let mut fixture = Fixture::new();
        fixture.log.add_note(fixture.shift, "Sample note").unwrap();
        fixture.save_weather("Saved / 1 °C");
        assert_eq!(fixture.weather().as_deref(), Some("Saved / 1 °C"));

        // An old binary Word job has no copy that can be read.
        fixture.job("job-binary", "202608152.doc");
        assert_eq!(fixture.weather().as_deref(), Some("Saved / 1 °C"));

        fixture.report_job("job-unavailable", WEATHER_UNAVAILABLE);
        assert_eq!(fixture.weather().as_deref(), Some("Saved / 1 °C"));

        let older = fixture.report_job("job-older", "Older / 2 °C");
        let newer = fixture.report_job("job-newer", "Newer / 3 °C");
        assert_eq!(fixture.weather().as_deref(), Some("Newer / 3 °C"));

        fs::write(&newer, b"damaged").unwrap();
        assert_eq!(fixture.weather().as_deref(), Some("Older / 2 °C"));
        fs::remove_file(&newer).unwrap();
        assert_eq!(fixture.weather().as_deref(), Some("Older / 2 °C"));
        fs::create_dir(&newer).unwrap();
        assert_eq!(fixture.weather().as_deref(), Some("Older / 2 °C"));
        fs::remove_file(older).unwrap();
        assert_eq!(fixture.weather().as_deref(), Some("Saved / 1 °C"));
    }

    #[test]
    fn a_published_shift_without_readable_copies_or_saved_weather_has_none() {
        let fixture = Fixture::new();
        fixture.log.add_note(fixture.shift, "Sample note").unwrap();
        fixture.job("job-damaged", "202608152.docx");
        assert_eq!(fixture.weather(), None);
    }
}
