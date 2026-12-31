use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use frontdesk_core::backup::{self, BackupError};
use frontdesk_core::history::{HistoryQuery, PublicationFilter};
use frontdesk_core::{Shift, ShiftLog};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn write_report(path: &Path, text: &str) {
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

#[test]
fn imported_reports_are_searchable_and_stay_with_the_shift_after_the_file_is_removed() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("frontdesk.sqlite3");
    let source = directory.path().join("202612093.docx");
    let shift = Shift::parse("2026-12-09", 3).unwrap();
    let current = Shift::parse("2026-12-10", 2).unwrap();
    let mut log = ShiftLog::open(&database).unwrap();
    log.set_active_shift(Some(current)).unwrap();

    write_report(&source, "Recorded the sample lobby inspection");
    let result = log.import_local_report(&source).unwrap();
    assert_eq!(result.shift, shift);
    assert!(result.imported);
    assert!(log.history_is_imported_only(shift).unwrap());
    assert!(!log.import_local_report(&source).unwrap().imported);

    write_report(&source, "Follow-up inspection");
    assert!(log.import_local_report(&source).unwrap().imported);
    fs::remove_file(&source).unwrap();
    log.add_note(shift, "Existing handover note").unwrap();
    assert!(!log.history_is_imported_only(shift).unwrap());
    drop(log);

    let log = ShiftLog::open(&database).unwrap();
    assert_eq!(log.active_shift().unwrap(), current);
    for text in ["SAMPLE LOBBY", "202612093.DOCX", "handover"] {
        let query = HistoryQuery::parse(text, "", "", "", PublicationFilter::NoJobs).unwrap();
        let page = log.search_history(&query, 0, 10).unwrap();
        assert_eq!(page.rows.len(), 1);
        let row = &page.rows[0];
        assert_eq!(row.shift, shift);
        assert_eq!(row.activity_count, 0);
        assert_eq!(row.note_count, 1);
        assert_eq!(row.publication_count, 0);
        assert_eq!(row.imported_count, 2);
    }
    let detail = log.history_detail(shift).unwrap();
    assert_eq!(detail.imported_reports[0].text, "Follow-up inspection");
    assert_eq!(
        detail.imported_reports[1].text,
        "Recorded the sample lobby inspection"
    );
    assert_eq!(detail.notes[0].message, "Existing handover note");
    assert!(detail.activities.is_empty());
    assert!(detail.publications.is_empty());
}

#[test]
fn backup_preserves_imported_only_history_without_the_original_file() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("original.sqlite3");
    let restored = directory.path().join("restored.sqlite3");
    let archive = directory.path().join("reports.frontdesk-backup");
    let source = directory.path().join("202612093.docx");
    write_report(&source, "Sample report in the archive");

    let mut log = ShiftLog::open(&database).unwrap();
    let shift = log.import_local_report(&source).unwrap().shift;
    drop(log);
    fs::remove_file(&source).unwrap();
    backup::export(&database, &archive).unwrap();
    assert!(matches!(
        backup::restore(&database, &archive),
        Err(BackupError::NotEmpty)
    ));
    backup::restore(&restored, &archive).unwrap();

    let log = ShiftLog::open(&restored).unwrap();
    let detail = log.history_detail(shift).unwrap();
    assert_eq!(detail.imported_reports[0].file_name, "202612093.docx");
    assert_eq!(
        detail.imported_reports[0].text,
        "Sample report in the archive"
    );
}

#[test]
fn rows_count_the_newest_report_until_the_shift_has_records_of_its_own() {
    let directory = tempfile::tempdir().unwrap();
    let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
    let source = directory.path().join("202612093.docx");
    let shift = Shift::parse("2026-12-09", 3).unwrap();
    let counts = |log: &ShiftLog| {
        let query = HistoryQuery::parse("", "", "", "", PublicationFilter::Any).unwrap();
        let row = log.search_history(&query, 0, 10).unwrap().rows.remove(0);
        (
            row.activity_count,
            row.note_count,
            row.report_activity_count,
            row.report_note_count,
        )
    };

    write_report(
        &source,
        "Description of Duties Performed</w:t><w:br/><w:t>09:00</w:t><w:br/><w:t>Entry\
         </w:t><w:br/><w:t>10:00</w:t><w:br/><w:t>Entry</w:t><w:br/><w:t>Note to S/O Guard B:\
         </w:t><w:br/><w:t>Sample note",
    );
    log.import_local_report(&source).unwrap();
    assert_eq!(counts(&log), (0, 0, 2, 1));
    let records = log.history_detail(shift).unwrap().imported_reports[0]
        .records
        .clone()
        .unwrap();
    assert_eq!(records.activities.len(), 2);

    write_report(&source, "A newer report without an activity table");
    log.import_local_report(&source).unwrap();
    assert_eq!(counts(&log), (0, 0, 0, 0));

    write_report(
        &source,
        "Description of Duties Performed</w:t><w:br/><w:t>11:00</w:t><w:br/><w:t>Entry",
    );
    log.import_local_report(&source).unwrap();
    assert_eq!(counts(&log), (0, 0, 1, 0));
    log.add_note(shift, "Saved handover note").unwrap();
    assert_eq!(counts(&log), (0, 1, 0, 0));
}
