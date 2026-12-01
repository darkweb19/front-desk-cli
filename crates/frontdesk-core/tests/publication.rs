use std::fs;
use std::io;
use std::path::Path;

use frontdesk_core::file_install::install_new_file;
use frontdesk_core::publisher::ReportName;

#[test]
fn creates_legacy_folders_and_never_replaces_the_published_file() {
    let directory = tempfile::tempdir().unwrap();
    let destination_root = directory.path().join("daily");
    let pdf = directory.path().join("converted.pdf");
    fs::create_dir(&destination_root).unwrap();
    fs::write(&pdf, b"first converted artifact").unwrap();
    let report = ReportName::parse(Path::new("202608152.docx")).unwrap();

    let destination = report.prepare_destination(&destination_root).unwrap();
    assert_eq!(
        destination,
        destination_root
            .join("2026 Shift Reports")
            .join("SHIFT REPORT - AUGUST 2026")
            .join("202608152.pdf")
    );
    install_new_file(&pdf, &destination).unwrap();
    fs::write(&pdf, b"another converted artifact").unwrap();

    assert_eq!(
        report.prepare_destination(&destination_root).unwrap(),
        destination
    );
    assert_eq!(
        install_new_file(&pdf, &destination).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&destination).unwrap(), b"first converted artifact");
    assert_eq!(fs::read(&pdf).unwrap(), b"another converted artifact");
}

#[test]
fn never_creates_a_missing_destination_root() {
    let directory = tempfile::tempdir().unwrap();
    let destination_root = directory.path().join("missing");
    let report = ReportName::parse(Path::new("202608152.docx")).unwrap();

    assert_eq!(
        report
            .prepare_destination(&destination_root)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
    assert!(!destination_root.exists());
}
