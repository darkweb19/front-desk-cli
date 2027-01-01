use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use frontdesk_core::history::ShiftReportLookup;
use frontdesk_core::publication::PublicationQueue;
use frontdesk_core::{GuardDetails, Shift, ShiftLog};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const NAME: &str = "202612093.docx";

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
            shift: Shift::parse("2026-12-09", 3).unwrap(),
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.directory.path().join(relative)
    }

    /// Queue a Word report and return the queue's copy of it.
    fn enqueue(&self, text: &str) -> PathBuf {
        let source = self.path("outbox").join(NAME);
        write_report(&source, text);
        let spool = self.path("publication");
        PublicationQueue::new(&self.log, spool.clone())
            .enqueue_word(&source, &self.path("reports"), &self.path("archive"))
            .unwrap();
        fs::remove_file(&source).unwrap();
        fs::read_dir(&spool)
            .unwrap()
            .map(|entry| entry.unwrap().path().join(NAME))
            .find(|path| path.is_file() && read_text(path).contains(text))
            .unwrap()
    }

    fn import(&mut self, roots: &[&str]) -> ShiftReportLookup {
        let roots: Vec<_> = roots.iter().map(|root| self.path(root)).collect();
        let spool = self.path("publication");
        self.log
            .import_shift_report(self.shift, &spool, &roots)
            .unwrap()
    }

    fn imported_texts(&self) -> Vec<String> {
        let detail = self.log.history_detail(self.shift).unwrap();
        detail
            .imported_reports
            .into_iter()
            .map(|report| report.text)
            .collect()
    }
}

fn read_text(path: &Path) -> String {
    frontdesk_core::local_reports::read_report(path)
        .unwrap()
        .text
}

fn imported() -> ShiftReportLookup {
    ShiftReportLookup::Imported {
        file_name: NAME.to_owned(),
    }
}

#[test]
fn the_recorded_copy_is_imported_once_and_left_in_place() {
    let mut fixture = Fixture::new();
    let copy = fixture.enqueue("Recorded copy");
    write_report(&fixture.path("desktop").join(NAME), "Loose file");
    let bytes = fs::read(&copy).unwrap();

    assert_eq!(fixture.import(&["desktop"]), imported());
    assert_eq!(fixture.import(&["desktop"]), ShiftReportLookup::Unneeded);
    assert_eq!(fixture.imported_texts(), ["Recorded copy"]);
    assert_eq!(fs::read(&copy).unwrap(), bytes);
}

#[test]
fn saved_records_make_a_report_unneeded() {
    let mut fixture = Fixture::new();
    fixture.enqueue("Recorded copy");
    fixture
        .log
        .add_note(fixture.shift, "Sample handover")
        .unwrap();

    assert_eq!(fixture.import(&[]), ShiftReportLookup::Unneeded);
    assert!(fixture.imported_texts().is_empty());
}

#[test]
fn folders_are_searched_when_recorded_files_are_gone_newest_word_first() {
    let mut fixture = Fixture::new();
    fs::remove_file(fixture.enqueue("Recorded copy")).unwrap();
    let old = fixture.path("desktop").join(NAME);
    let new = fixture.path("downloads").join(NAME);
    write_report(&old, "Older file");
    write_report(&new, "Newer file");
    File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    // A newer PDF still comes after the Word files.
    fs::write(fixture.path("downloads/202612093.pdf"), b"not a PDF").unwrap();

    assert_eq!(fixture.import(&["desktop", "downloads"]), imported());
    assert_eq!(fixture.imported_texts(), ["Newer file"]);
}

#[test]
fn a_broken_file_gives_way_to_the_next_one() {
    let mut fixture = Fixture::new();
    fs::write(fixture.enqueue("Recorded copy"), b"broken").unwrap();
    write_report(&fixture.path("desktop").join(NAME), "Loose file");

    assert_eq!(fixture.import(&["desktop"]), imported());
    assert_eq!(fixture.imported_texts(), ["Loose file"]);
}

#[test]
fn reports_that_nothing_can_read_and_missing_reports_are_told_apart() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.import(&["desktop"]),
        ShiftReportLookup::Missing { incomplete: false }
    );
    // A file where a folder is expected cannot be searched.
    fs::write(fixture.path("desktop"), b"").unwrap();
    assert_eq!(
        fixture.import(&["desktop"]),
        ShiftReportLookup::Missing { incomplete: true }
    );

    fs::write(fixture.enqueue("Recorded copy"), b"broken").unwrap();
    let ShiftReportLookup::Unreadable { file_name, reason } = fixture.import(&[]) else {
        panic!("expected an unreadable report");
    };
    assert_eq!(file_name, NAME);
    assert!(reason.contains("Word archive"), "{reason}");
    assert!(fixture.imported_texts().is_empty());
}

#[test]
fn a_report_in_another_guards_preset_folder_is_found() {
    let mut fixture = Fixture::new();
    let folder = fixture.path("night-reports");
    write_report(&folder.join("december").join(NAME), "Preset folder file");
    let details = GuardDetails {
        on_duty: "Casey Example".into(),
        relieved: "Jordan Example".into(),
        relieving: "Taylor Example".into(),
        start_time: "07:00".into(),
        end_time: "15:00".into(),
    };
    fixture
        .log
        .save_guard_preset(None, &details, folder.to_str().unwrap())
        .unwrap();

    assert_eq!(fixture.import(&["desktop"]), imported());
    assert_eq!(fixture.imported_texts(), ["Preset folder file"]);
}
