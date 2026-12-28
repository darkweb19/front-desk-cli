use frontdesk_core::local_reports::read_report;
use frontdesk_core::reporting::ReportSnapshot;
use frontdesk_core::{GuardDetails, Shift, ShiftLog};

#[test]
fn saved_shift_uses_its_own_handoff_in_preview_word_and_pdf() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("frontdesk.sqlite3");
    let shift = Shift::parse("2026-08-15", 2).unwrap();
    let other = Shift::parse("2026-08-15", 3).unwrap();
    let mut log = ShiftLog::open(&database).unwrap();
    let profile = log.create_guard_profile("Casey Example").unwrap();
    let mut details = GuardDetails {
        on_duty: "Ignored input".into(),
        relieved: "Morgan".into(),
        relieving: "Taylor".into(),
        start_time: "15:00".into(),
        end_time: "23:00".into(),
    };
    let preset = log
        .save_profile_guard_preset(None, profile.id, "Evening", &details, "")
        .unwrap();
    log.save_shift_guards(shift, &preset.details, Some(preset.id))
        .unwrap();
    log.add_note(shift, "Check the parcel log").unwrap();

    // An edit to the shared preset and its use on a different shift must not
    // redirect an earlier report, even after reopening the database.
    details.relieving = "Avery".into();
    details.start_time = "23:00".into();
    details.end_time = "07:00".into();
    let updated = log
        .save_profile_guard_preset(Some(preset.id), profile.id, "Evening", &details, "")
        .unwrap();
    log.save_shift_guards(other, &updated.details, Some(updated.id))
        .unwrap();
    drop(log);

    let mut log = ShiftLog::open(&database).unwrap();
    let snapshot = ReportSnapshot::load_with_weather(&mut log, shift, String::new).unwrap();
    let word = snapshot.export_word(directory.path()).unwrap();
    let pdf = snapshot.export_pdf(directory.path()).unwrap();
    for (format, text) in [
        ("preview", snapshot.preview_text()),
        ("Word", read_report(&word).unwrap().text),
        ("PDF", read_report(&pdf).unwrap().text),
    ] {
        // PDF text runs can wrap or split at any character.
        let compact: String = text.split_whitespace().collect();
        let header: &[&str] = if format == "preview" {
            &["On duty: Casey Example", "Hours: 15:00 to 23:00"]
        } else {
            &[
                "Security Guard: Casey Example",
                "Shift Start time: 1500",
                "Shift End time: 2300",
                "14:50 S/G Casey Example on site;",
                "15:15 Got updates from Morgan",
                "22:30 In the front desk",
                "23:00 S/G Casey Example off duty,",
            ]
        };
        for expected in header.iter().copied().chain([
            "Relieved: Morgan",
            "Relieved by: Taylor",
            "S/G Casey Example on site; on duty. Met S/G Morgan;",
            "S/G Casey Example off duty, handed over the keys and site cell phone to Taylor.",
            "Note to S/O Taylor: Check the parcel log",
        ]) {
            assert!(
                compact.contains(&expected.replace(' ', "")),
                "{format} missing {expected}"
            );
        }
        assert!(!compact.contains("Avery"), "{format} mixed shifts");
    }
    let other = ReportSnapshot::load_with_weather(&mut log, other, String::new).unwrap();
    assert!(other.preview_text().contains("Note to S/O Avery:"));
    assert!(other.preview_text().contains("Hours: 23:00 to 07:00"));
    assert!(!other.preview_text().contains("Check the parcel log"));
}
