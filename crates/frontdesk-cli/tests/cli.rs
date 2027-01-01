use std::fs;
use std::process::Command;

use frontdesk_core::local_reports::read_report;
use frontdesk_core::reporting::ReportSnapshot;
use frontdesk_core::{GuardDetails, Shift, ShiftLog};

#[test]
fn separate_invocations_record_and_list_the_same_activity() {
    let directory = tempfile::tempdir().unwrap();
    let cli = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_frontdesk-cli"));
        command.env("FRONTDESK_DATA_DIR", directory.path());
        command
    };

    let saved = cli()
        .args(["--", "Checked the service entrance"])
        .output()
        .unwrap();
    assert!(saved.status.success(), "{saved:?}");
    let listed = cli().arg("--list").output().unwrap();
    assert!(listed.status.success(), "{listed:?}");
    assert_eq!(saved.stdout, listed.stdout);
    assert!(
        String::from_utf8(listed.stdout)
            .unwrap()
            .contains("Checked the service entrance")
    );
}

#[test]
fn unknown_option_returns_an_error_without_creating_the_database() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_frontdesk-cli"))
        .env("FRONTDESK_DATA_DIR", directory.path())
        .arg("--typo")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("unknown option")
    );
    assert!(!directory.path().join("frontdesk.sqlite3").exists());
}

fn run(directory: &tempfile::TempDir, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_frontdesk-cli"))
        .env("FRONTDESK_DATA_DIR", directory.path())
        .args(args)
        .output()
        .unwrap()
}

fn command(directory: &tempfile::TempDir, args: &[&str]) -> String {
    let output = run(directory, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn edits_shift_activities_and_disambiguates_overnight_and_dst_times() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-11-01", "7"]);
    let bad_time = run(&data, &["--add-at", "01:30", "Ambiguous entry"]);
    assert!(!bad_time.status.success());
    assert!(
        String::from_utf8(bad_time.stderr)
            .unwrap()
            .contains("occurred twice")
    );
    assert!(command(&data, &["--list"]).is_empty());

    command(
        &data,
        &["--add-at", "2026-11-01T01:30:00-05:00", "Second check"],
    );
    command(
        &data,
        &["--add-at", "2026-11-01T01:30:00-04:00", "First check"],
    );
    let timeline = command(&data, &["--list"]);
    assert_eq!(
        timeline,
        "2  01:30 -04:00  First check\n1  01:30 -05:00  Second check\n"
    );

    command(&data, &["--edit", "2", "First lobby check"]);
    command(
        &data,
        &["--edit-at", "1", "2026-11-02T00:05:00-05:00", "Late check"],
    );
    assert_eq!(
        command(&data, &["--list"]),
        "2  01:30 -04:00  First lobby check\n1  2026-11-02 00:05  Late check\n"
    );

    command(&data, &["--delete", "2"]);
    command(&data, &["--follow-today"]);
    assert!(command(&data, &["--list"]).is_empty());
    command(&data, &["--shift", "2026-11-01", "7"]);
    assert!(command(&data, &["--list"]).contains("Late check"));
}

#[test]
fn keeps_handover_separate_and_supports_templates_and_legacy_clock_edit() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-08-15", "2"]);
    command(&data, &["--note", "Original note"]);
    command(&data, &["--edit-note", "1", "Updated note\nSecond line"]);
    command(&data, &["--edit", "10:00", "Initial clock capture"]);
    command(&data, &["--edit", "10:00", "Edited clock capture"]);
    assert_eq!(
        command(&data, &["--list"]),
        "1  10:00  Edited clock capture\n"
    );
    command(&data, &["--delete", "10:00"]);
    assert!(command(&data, &["--list"]).is_empty());

    command(&data, &["--save-template", "Parcel", "Accepted a parcel"]);
    command(&data, &["--use-template", "1"]);
    assert!(command(&data, &["--list"]).contains("Accepted a parcel"));
    command(&data, &["--clear"]);
    assert!(command(&data, &["--list"]).is_empty());
    assert_eq!(
        command(&data, &["--handover"]),
        "1  Updated note\nSecond line\n"
    );
    command(&data, &["--delete-note", "1"]);
    assert!(command(&data, &["--handover"]).is_empty());
}

#[test]
fn previews_and_imports_a_legacy_directory_once() {
    let data = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let source_path = source.path().to_str().unwrap();
    let task = br#"[{"Time":"2026-08-15T14:00:00-04:00","Message":"Saved activity"}]"#;
    let note = br#"[{"Time":"2026-08-15T16:00:00-04:00","Message":"Saved note"}]"#;
    fs::write(source.path().join("tasks.json"), task).unwrap();
    fs::write(source.path().join("notes.json"), note).unwrap();

    command(&data, &["--shift", "2026-08-15", "2"]);
    let preview = command(&data, &["--preview-import", source_path]);
    assert!(preview.contains("2026-08-15 / Shift 2"));
    assert!(preview.contains("1 activity and 1 handover note"));
    assert!(command(&data, &["--list"]).is_empty());
    assert!(command(&data, &["--handover"]).is_empty());

    command(&data, &["--import", source_path]);
    assert!(command(&data, &["--import", source_path]).contains("already imported"));
    assert_eq!(command(&data, &["--list"]), "1  14:00  Saved activity\n");
    assert_eq!(command(&data, &["--handover"]), "1  Saved note\n");
    assert_eq!(fs::read(source.path().join("tasks.json")).unwrap(), task);
    assert_eq!(fs::read(source.path().join("notes.json")).unwrap(), note);
}

#[test]
fn report_preview_prints_shift_activities_notes_and_weather() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-08-15", "2"]);
    command(&data, &["--add-at", "11:20", "Checked the north entrance"]);
    command(&data, &["--note", "Parcel expected for the next shift"]);

    let preview = command(&data, &["--report-preview"]);
    assert!(preview.contains("Shift: 2026-08-15 / Shift 2"));
    assert!(preview.contains("11:20  Checked the north entrance"));
    assert!(preview.contains("Parcel expected for the next shift"));
    assert!(preview.lines().any(|line| {
        line.strip_prefix("Weather: ")
            .is_some_and(|value| !value.trim().is_empty())
    }));
}

#[test]
fn generates_word_and_pdf_reports_past_24_activities() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-08-15", "2"]);
    for index in 0..30 {
        let time = format!("10:{index:02}");
        command(
            &data,
            &["--add-at", &time, &format!("Round {index:02} done")],
        );
    }

    let output = tempfile::tempdir().unwrap();
    let directory = output.path().to_str().unwrap();
    for (flag, name) in [
        ("--generate", "202608152.docx"),
        ("--generate-pdf", "202608152.pdf"),
    ] {
        command(&data, &[flag, directory]);
        // PDF text runs can wrap or split at any character.
        let text: String = read_report(&output.path().join(name))
            .unwrap()
            .text
            .split_whitespace()
            .collect();
        let mut rest = text.as_str();
        for index in 0..30 {
            let entry = format!("Round{index:02}done");
            rest = rest
                .split_once(&entry)
                .unwrap_or_else(|| panic!("{name} missing or misordering {entry}"))
                .1;
        }
    }
}

#[test]
fn help_lists_report_and_publication_commands() {
    let data = tempfile::tempdir().unwrap();
    let help = command(&data, &["--help"]);
    for usage in [
        "--report-preview",
        "--generate [DIRECTORY]",
        "--generate-pdf [DIRECTORY]",
        "--publish-word FILE REPORT_ROOT ARCHIVE_ROOT",
        "--generate-and-publish REPORT_ROOT ARCHIVE_ROOT",
        "--retry-publication ID",
        "--publication-jobs",
    ] {
        assert!(help.contains(usage), "missing {usage} in help:\n{help}");
    }
}

#[test]
fn history_filters_and_details_leave_the_active_shift_unchanged() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-08-15", "2"]);
    command(
        &data,
        &["--add-at", "18:00", "Checked the service entrance"],
    );
    command(&data, &["--note", "Leave the keys at the desk"]);
    command(&data, &["--shift", "2026-08-16", "3"]);
    command(&data, &["--note", "A later handover"]);

    let results = command(
        &data,
        &[
            "--history",
            "KEYS",
            "--through",
            "2026-08-15",
            "--code",
            "2",
        ],
    );
    assert!(results.contains("2026-08-15 / Shift 2"));
    assert!(!results.contains("2026-08-16"));
    let details = command(&data, &["--history-shift", "2026-08-15", "2"]);
    assert!(details.contains("18:00  Checked the service entrance"));
    assert!(details.contains("Leave the keys at the desk"));
    assert!(command(&data, &["--shift"]).contains("2026-08-16 / Shift 3"));
}

#[test]
fn history_details_label_the_header_of_a_logged_shift() {
    let data = tempfile::tempdir().unwrap();
    command(&data, &["--shift", "2026-08-15", "2"]);
    command(&data, &["--note", "Sample handover"]);

    let details = command(&data, &["--history-shift", "2026-08-15", "2"]);
    for line in [
        "Guard: Not set",
        "Relieved: Not set",
        "Relieved by: Not set",
        "Shift time: Not set",
        "Weather: Not recorded",
    ] {
        assert!(details.lines().any(|found| found == line), "{details}");
    }
    assert!(details.contains("Address: "));

    ShiftLog::open(data.path().join("frontdesk.sqlite3"))
        .unwrap()
        .save_shift_guards(
            Shift::parse("2026-08-15", 2).unwrap(),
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
    let details = command(&data, &["--history-shift", "2026-08-15", "2"]);
    assert!(details.contains("Guard: Casey Example\n"));
    assert!(details.contains("Relieved by: Taylor Example\n"));
    assert!(details.contains("Shift time: 23:00 to 07:00\n"));
}

#[test]
fn history_details_show_an_imported_report_until_the_shift_has_records() {
    let data = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let shift = Shift::parse("2026-08-15", 2).unwrap();
    let mut source = ShiftLog::open(elsewhere.path().join("source.sqlite3")).unwrap();
    let at = shift.parse_activity_time("09:00").unwrap();
    source
        .record_at(shift, at, "Sample lobby inspection")
        .unwrap();
    source.add_note(shift, "Sample handover").unwrap();
    let word = ReportSnapshot::load_with_weather(&mut source, shift, || "Test weather".to_owned())
        .unwrap()
        .export_word(elsewhere.path())
        .unwrap();
    ShiftLog::open(data.path().join("frontdesk.sqlite3"))
        .unwrap()
        .import_local_report(&word)
        .unwrap();

    let details = command(&data, &["--history-shift", "2026-08-15", "2"]);
    assert!(details.contains("Imported report 202608152.docx"));
    assert!(details.contains("    09:00  Sample lobby inspection"));
    assert!(details.contains("    Sample handover"));
    assert!(!details.contains("Guard:"));

    command(&data, &["--shift", "2026-08-15", "2"]);
    command(&data, &["--note", "Saved here"]);
    let details = command(&data, &["--history-shift", "2026-08-15", "2"]);
    assert!(details.contains("Saved here"));
    assert!(!details.contains("Imported report"));
}
