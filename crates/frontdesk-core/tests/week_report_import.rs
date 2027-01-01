use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use frontdesk_core::history::{HistoryError, HistoryRow, WeekReports};
use frontdesk_core::publication::PublicationQueue;
use frontdesk_core::{GuardDetails, Shift, ShiftLog};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// A Friday in the week of 2026-12-28.
const TODAY: &str = "2027-01-01";

fn write_report(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut docx = ZipWriter::new(File::create(path).unwrap());
    docx.start_file("word/document.xml", SimpleFileOptions::default())
        .unwrap();
    write!(
        docx,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    )
    .unwrap();
    docx.finish().unwrap();
}

fn shift(date: &str, code: u8) -> Shift {
    Shift::parse(date, code).unwrap()
}

struct Fixture {
    directory: tempfile::TempDir,
    log: ShiftLog,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        Self { directory, log }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.directory.path().join(relative)
    }

    /// Write a report into one of the fixture's folders.
    fn report(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.path(relative);
        write_report(&path, text);
        path
    }

    /// Queue a Word report for publication, leaving only the queue's copy.
    fn publish(&self, name: &str, text: &str) {
        let source = self.report(&format!("outbox/{name}"), text);
        PublicationQueue::new(&self.log, self.path("publication"))
            .enqueue_word(&source, &self.path("reports"), &self.path("archive"))
            .unwrap();
        fs::remove_file(source).unwrap();
    }

    fn week(&mut self, date: Option<&str>) -> WeekReports {
        let roots = [self.path("desktop"), self.path("downloads")];
        let spool = self.path("publication");
        self.log
            .import_week_reports(date, TODAY.parse::<NaiveDate>().unwrap(), &spool, &roots)
            .unwrap()
    }

    fn load(&mut self) -> WeekReports {
        self.week(None)
    }

    /// The stored texts of a shift, newest first.
    fn texts(&self, shift: Shift) -> Vec<String> {
        let detail = self.log.history_detail(shift).unwrap();
        detail
            .imported_reports
            .into_iter()
            .map(|report| report.text)
            .collect()
    }
}

fn row(reports: &WeekReports, shift: Shift) -> &HistoryRow {
    reports
        .week
        .rows
        .iter()
        .find(|row| row.shift == shift)
        .unwrap()
}

#[test]
fn unpublished_reports_are_imported_for_empty_shifts_and_left_unchanged() {
    let mut fixture = Fixture::new();
    let yesterday = fixture.report("desktop/202612313.docx", "Yesterday evening");
    let today = fixture.report("downloads/reports/202701011.docx", "This morning");
    // A report for a day still to come has no shift to go to yet.
    fixture.report("desktop/202701024.docx", "Tomorrow");
    let bytes = [fs::read(&yesterday).unwrap(), fs::read(&today).unwrap()];
    let [third, first] = [shift("2026-12-31", 3), shift("2027-01-01", 1)];

    let loaded = fixture.load();
    assert_eq!(loaded.changed, [first, third]);
    assert!(loaded.unreadable.is_empty());
    assert!(!loaded.incomplete);
    assert_eq!(loaded.week.shift_count, 2);
    assert_eq!(row(&loaded, first).imported_count, 1);
    assert_eq!(row(&loaded, shift("2027-01-01", 2)).imported_count, 0);
    assert_eq!(fixture.texts(third), ["Yesterday evening"]);
    assert_eq!(fixture.texts(first), ["This morning"]);
    assert!(fixture.texts(shift("2027-01-02", 4)).is_empty());
    assert_eq!(
        [fs::read(&yesterday).unwrap(), fs::read(&today).unwrap()],
        bytes
    );

    let again = fixture.load();
    assert!(again.changed.is_empty());
    assert_eq!(again.week, loaded.week);
    assert_eq!(fixture.texts(third), ["Yesterday evening"]);
}

#[test]
fn a_week_is_filled_from_recorded_copies_and_every_search_folder() {
    let mut fixture = Fixture::new();
    let published = shift("2026-12-28", 1);
    fixture.publish("202612281.docx", "Recorded copy");
    fixture.report("desktop/202612281.docx", "Loose file");
    fixture.report("downloads/202612292.docx", "Downloaded file");
    // A guard's own folder, as saved in a preset.
    fixture.report("night-reports/202612303.docx", "Preset folder file");
    fixture
        .log
        .save_guard_preset(
            None,
            &GuardDetails {
                on_duty: "Casey Example".into(),
                relieved: "Jordan Example".into(),
                relieving: "Taylor Example".into(),
                start_time: "23:00".into(),
                end_time: "07:00".into(),
            },
            fixture.path("night-reports").to_str().unwrap(),
        )
        .unwrap();
    // Typed records win over a file.
    let typed = shift("2026-12-31", 2);
    fixture.log.add_note(typed, "Typed note").unwrap();
    fixture.report("desktop/202612312.docx", "Word version");

    let loaded = fixture.load();
    assert_eq!(
        loaded.changed,
        [shift("2026-12-30", 3), shift("2026-12-29", 2), published]
    );
    assert_eq!(fixture.texts(published), ["Recorded copy"]);
    assert_eq!(fixture.texts(shift("2026-12-29", 2)), ["Downloaded file"]);
    assert_eq!(
        fixture.texts(shift("2026-12-30", 3)),
        ["Preset folder file"]
    );
    assert!(fixture.texts(typed).is_empty());
    assert_eq!(row(&loaded, typed).note_count, 1);
    assert_eq!(row(&loaded, published).publication_count, 1);
}

#[test]
fn a_report_that_cannot_be_read_does_not_stop_the_others() {
    let mut fixture = Fixture::new();
    let broken = fixture.path("desktop/202612311.docx");
    fs::create_dir_all(broken.parent().unwrap()).unwrap();
    fs::write(&broken, b"broken").unwrap();
    fixture.report("desktop/202612312.docx", "Readable report");

    let loaded = fixture.load();
    assert_eq!(loaded.unreadable, [shift("2026-12-31", 1)]);
    assert_eq!(loaded.changed, [shift("2026-12-31", 2)]);
    assert_eq!(fs::read(&broken).unwrap(), b"broken");

    // A readable copy elsewhere takes its place.
    fixture.report("downloads/202612311.docx", "Readable copy");
    let loaded = fixture.load();
    assert!(loaded.unreadable.is_empty());
    assert_eq!(loaded.changed, [shift("2026-12-31", 1)]);
}

#[test]
fn any_week_can_be_loaded_and_a_partial_search_is_reported() {
    let mut fixture = Fixture::new();
    fixture.report("desktop/202612182.docx", "Two weeks back");

    let loaded = fixture.week(Some("2026-12-18"));
    assert_eq!(loaded.week.week.weeks_ago, 2);
    assert_eq!(loaded.changed, [shift("2026-12-18", 2)]);
    assert!(!loaded.incomplete);

    // A file where a folder is expected cannot be searched.
    fs::write(fixture.path("downloads"), b"").unwrap();
    assert!(fixture.load().incomplete);
    // A week with nothing to look for is not searched at all.
    assert!(!fixture.week(Some("2027-01-04")).incomplete);

    let spool = fixture.path("publication");
    assert!(matches!(
        fixture
            .log
            .import_week_reports(Some("2027-1-4"), TODAY.parse().unwrap(), &spool, &[]),
        Err(HistoryError::InvalidWeekDate)
    ));
}
