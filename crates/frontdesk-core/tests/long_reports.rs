use frontdesk_core::local_reports::read_report;
use frontdesk_core::reporting::ReportSnapshot;
use frontdesk_core::{Shift, ShiftLog};

#[test]
fn a_shift_past_24_activities_is_complete_in_preview_word_and_pdf() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("frontdesk.sqlite3");
    let shift = Shift::parse("2026-08-15", 2).unwrap();
    let log = ShiftLog::open(&database).unwrap();
    let activities: Vec<_> = (0..40)
        .map(|index| {
            let time = format!("10:{index:02}");
            let message = format!("Round {index:02}: checked Gate A & <B>");
            log.record_at(shift, shift.parse_activity_time(&time).unwrap(), &message)
                .unwrap();
            (time, message)
        })
        .collect();
    log.add_note(shift, "Check the parcel log").unwrap();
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
        let mut rest = compact.as_str();
        // Each entry must follow the one before it, ending with the handoffs.
        let entries = activities
            .iter()
            .map(|(time, message)| format!("{time}{message}"));
        for expected in entries.chain([
            "off duty, handed over the keys".to_owned(),
            "Check the parcel log".to_owned(),
        ]) {
            let expected: String = expected.split_whitespace().collect();
            rest = rest
                .split_once(&expected)
                .unwrap_or_else(|| panic!("{format} missing or misordering {expected}"))
                .1;
        }
    }
}
