//! Timed activities and handover notes read back out of a Word report's text.
//!
//! The records are only ever derived for display. Two layouts exist in stored
//! text: one line per table row with tab-separated cells, and the older one
//! with every paragraph on its own line.

use chrono::NaiveTime;
use serde::Serialize;

const ACTIVITY_HEADING: &str = "description of duties performed";
const NOTE_HEADING: &str = "note to s/o";
const SIGNATURE: &str = "signature:";
const MAX_TYPED_TIME: usize = 24;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRecords {
    pub guard: Option<String>,
    pub relieved: Option<String>,
    pub relieved_by: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub weather: Option<String>,
    pub address: Option<String>,
    pub activities: Vec<ReportActivity>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportActivity {
    /// HH:MM, or the time cell as typed when it is not a single clock time.
    pub time: String,
    pub message: String,
}

/// Returns `None` for text without the activity table of a shift report, or
/// without any activity in it, so that callers can show the text itself.
pub fn parse(text: &str) -> Option<ReportRecords> {
    let lines: Vec<&str> = text.split('\n').collect();
    let (heading, tabbed) = activity_heading(&lines)?;

    let body = &lines[heading + 1..];
    let note_heading = body
        .iter()
        .position(|line| strip_label(line.trim_start(), NOTE_HEADING).is_some());
    let mut section = &body[..note_heading.unwrap_or(body.len())];
    // The template has a stray "q" between the activity and note tables.
    while let [rest @ .., last] = section
        && last.trim().is_empty()
    {
        section = rest;
    }
    if let [rest @ .., last] = section
        && last.trim() == "q"
    {
        section = rest;
    }

    let activities = activities(section, tabbed);
    if activities.is_empty() {
        return None;
    }
    let mut records = ReportRecords {
        activities,
        notes: note_heading.map_or_else(Vec::new, |index| notes(&body[index + 1..])),
        ..ReportRecords::default()
    };
    read_header(&lines[..heading], &mut records);
    Some(records)
}

/// The weather stated above the activity table, whether or not it has entries.
pub(crate) fn header_weather(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let (heading, _) = activity_heading(&lines)?;
    let mut records = ReportRecords::default();
    read_header(&lines[..heading], &mut records);
    records.weather
}

/// The line that heads the activity table, and whether its cells are tabbed.
fn activity_heading(lines: &[&str]) -> Option<(usize, bool)> {
    lines.iter().enumerate().find_map(|(index, line)| {
        let line = line.to_ascii_lowercase();
        let at = line.find(ACTIVITY_HEADING)?;
        Some((index, line[..at].contains('\t')))
    })
}

fn activities(lines: &[&str], tabbed: bool) -> Vec<ReportActivity> {
    let mut activities = Vec::<ReportActivity>::new();
    for &line in lines {
        let start = if tabbed {
            line.split_once('\t').and_then(|(first, rest)| {
                if first.trim().is_empty() {
                    // An empty time cell carries on the entry above.
                    return None;
                }
                Some((cell_time(first).or_else(|| typed_time(first))?, rest))
            })
        } else {
            flat_time(line.trim()).map(|time| (time, ""))
        };

        if let Some((time, message)) = start {
            activities.push(ReportActivity {
                time,
                message: message.to_owned(),
            });
        } else if let Some(activity) = activities.last_mut() {
            let line = match line.split_once('\t') {
                Some((first, rest)) if tabbed && first.trim().is_empty() => rest,
                _ => line,
            };
            activity.message.push('\n');
            activity.message.push_str(line);
        }
    }
    for activity in &mut activities {
        activity.message = activity.message.trim().to_owned();
    }
    activities.retain(|activity| !activity.message.is_empty());
    activities
}

fn notes(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| line.split('\t'))
        .map(str::trim)
        .take_while(|line| strip_label(line, SIGNATURE).is_none())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn read_header(lines: &[&str], records: &mut ReportRecords) {
    for segment in lines.iter().flat_map(|line| line.split('\t')) {
        let segment = segment.trim();
        for (label, field) in [
            ("security guard:", &mut records.guard),
            ("relieved:", &mut records.relieved),
            ("relieved by:", &mut records.relieved_by),
            ("shift start time:", &mut records.start_time),
            ("shift end time:", &mut records.end_time),
            ("weather condition:", &mut records.weather),
            ("site address:", &mut records.address),
        ] {
            if let Some(value) = strip_label(segment, label) {
                let value = value.trim();
                if field.is_none() && !value.trim_matches('-').is_empty() {
                    *field = Some(value.to_owned());
                }
            }
        }
    }
    for time in [&mut records.start_time, &mut records.end_time] {
        *time = time.as_deref().and_then(cell_time);
    }
}

fn strip_label<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let start = text.get(..label.len())?;
    start
        .eq_ignore_ascii_case(label)
        .then(|| &text[label.len()..])
}

/// A time typed into a time cell, where nothing but a time is expected:
/// `14.45`, `15:00`, `1500`, `1500 hrs`, or `3:15 PM`.
fn cell_time(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    let (digits, suffix) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit() && c != ':' && c != '.')
            .unwrap_or(value.len()),
    );
    let afternoon = match suffix.trim_start().replace('.', "").as_str() {
        "" | "h" | "hr" | "hrs" => None,
        "am" => Some(false),
        "pm" => Some(true),
        _ => return None,
    };
    let (mut hour, minute) = if digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
        (digits[..2].parse().ok()?, digits[2..].parse().ok()?)
    } else {
        split_time(digits)?
    };
    if let Some(afternoon) = afternoon {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if afternoon { 12 } else { 0 };
    }
    format_time(hour, minute)
}

/// A time cell such as `15:00-16:00` still marks an entry of its own, so it is
/// kept as typed instead of joining the entry above.
fn typed_time(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() <= MAX_TYPED_TIME && value.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| value.to_owned())
}

/// A time on a line of its own among description text, so only `H[H]:MM` or
/// `H[H].MM` counts.
fn flat_time(line: &str) -> Option<String> {
    let (hour, minute) = split_time(line)?;
    format_time(hour, minute)
}

fn split_time(value: &str) -> Option<(u32, u32)> {
    let (hour, minute) = value.split_once([':', '.'])?;
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !(1..=2).contains(&hour.len()) || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    Some((hour.parse().ok()?, minute.parse().ok()?))
}

fn format_time(hour: u32, minute: u32) -> Option<String> {
    let time = NaiveTime::from_hms_opt(hour, minute, 0)?;
    Some(time.format("%H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_reports::read_report;
    use crate::reporting::ReportSnapshot;
    use crate::{GuardDetails, Shift, ShiftLog};

    fn entry(time: &str, message: &str) -> ReportActivity {
        ReportActivity {
            time: time.to_owned(),
            message: message.to_owned(),
        }
    }

    fn tabbed(rows: &str) -> Option<ReportRecords> {
        parse(&format!("Time\tDescription of Duties Performed\n{rows}"))
    }

    fn flat(lines: &str) -> Option<ReportRecords> {
        parse(&format!("Time\nDescription of Duties Performed\n{lines}"))
    }

    #[test]
    fn reads_hand_typed_times_from_time_cells() {
        for (typed, time) in [
            ("14.45", "14:45"),
            ("15:00", "15:00"),
            ("23:00 ", "23:00"),
            ("9.05", "09:05"),
            ("1500", "15:00"),
            ("1500 hrs", "15:00"),
            ("0015HRS", "00:15"),
            ("3:15 PM", "15:15"),
            ("12:05 a.m.", "00:05"),
            ("12:05pm", "12:05"),
        ] {
            assert_eq!(cell_time(typed).as_deref(), Some(time), "{typed}");
        }
        for typed in [
            "",
            "Time",
            "24:00",
            "12:60",
            "2400",
            "900",
            "12345",
            "9:5",
            "13:00 PM",
            "0:15 AM",
            "09:00-10:00",
            "2026-01-05",
            "9 - 901",
        ] {
            assert_eq!(cell_time(typed), None, "{typed}");
        }
    }

    #[test]
    fn tabbed_rows_keep_time_like_description_lines_as_content() {
        let records = tabbed(
            "09:00\tFirst line\n09:26 AM\n10:15\n2026-01-05\n12345\n\nFloor 9 - 901\n\
             \tcarried over\nnot a time\tstill content\n10.30\t\n1100 hrs\tSecond entry",
        )
        .unwrap();
        assert_eq!(
            records.activities,
            [
                entry(
                    "09:00",
                    "First line\n09:26 AM\n10:15\n2026-01-05\n12345\n\nFloor 9 - 901\n\
                     carried over\nnot a time\tstill content"
                ),
                entry("11:00", "Second entry"),
            ]
        );
        assert!(records.notes.is_empty());
    }

    #[test]
    fn time_cells_that_are_not_one_clock_time_keep_their_own_entry() {
        let records = tabbed(
            "09:00\tFirst entry\n10:00-11:00\tSecond entry\n25:00 \tThird entry\n\
             Signature: Guard A\tDate: 2026-08-15",
        )
        .unwrap();
        assert_eq!(
            records.activities,
            [
                entry("09:00", "First entry"),
                entry("10:00-11:00", "Second entry"),
                entry("25:00", "Third entry\nSignature: Guard A\tDate: 2026-08-15"),
            ]
        );
    }

    #[test]
    fn flat_text_starts_entries_only_at_a_time_alone_on_its_line() {
        let records = flat(
            "Before any time\n9.05\nFirst line\n1500\n09:26 AM\n3:15 PM\n25:00\nat 10:00\n\
             23:00 \n\n00:10\nLast entry\nq",
        )
        .unwrap();
        assert_eq!(
            records.activities,
            [
                entry(
                    "09:05",
                    "First line\n1500\n09:26 AM\n3:15 PM\n25:00\nat 10:00"
                ),
                entry("00:10", "Last entry"),
            ]
        );
    }

    #[test]
    fn notes_end_at_the_signature_and_never_include_the_recipient() {
        for text in [
            "09:00\tEntry\nq\t\nNote to S/O Guard B: not a note\nFirst note\n\n  Second note \n\
             Signature:  Guard A\nDate: 2026-08-15",
            "09:00\tEntry\nq\n\n\tNOTE TO S/O:\n\tFirst note\t\nSecond note\tSignature: Guard A",
        ] {
            let records = tabbed(text).unwrap();
            assert_eq!(records.activities, [entry("09:00", "Entry")]);
            assert_eq!(records.notes, ["First note", "Second note"]);
        }
        // Without a note section the activities run to the end.
        let records = flat("09:00\nEntry\nSignature: Guard A").unwrap();
        assert_eq!(
            records.activities,
            [entry("09:00", "Entry\nSignature: Guard A")]
        );
    }

    #[test]
    fn header_fields_are_read_by_label_and_placeholders_are_empty() {
        let records = parse(
            "Security Guard:  Guard A\tSite Address: Sample\tClient: Sample\n\
             Relieved by: Guard C\tRelieved: Guard B\tWeather Condition: -\n\
             Shift Start time:2300\nShift End time: 7:00 AM\tDate: -\n\
             Time\tDescription of Duties Performed\n23:00\tEntry",
        )
        .unwrap();
        assert_eq!(records.guard.as_deref(), Some("Guard A"));
        assert_eq!(records.relieved.as_deref(), Some("Guard B"));
        assert_eq!(records.relieved_by.as_deref(), Some("Guard C"));
        assert_eq!(records.start_time.as_deref(), Some("23:00"));
        assert_eq!(records.end_time.as_deref(), Some("07:00"));
        assert_eq!(records.weather, None);
        assert_eq!(records.address.as_deref(), Some("Sample"));

        let records = parse(
            "Security Guard:\nSite Address: -\nRelieved: \nShift Start time: soon\n\
             DESCRIPTION OF DUTIES PERFORMED\n09:00\nEntry",
        )
        .unwrap();
        assert_eq!(records.guard, None);
        assert_eq!(records.relieved, None);
        assert_eq!(records.start_time, None);
        assert_eq!(records.address, None);

        let records = parse(
            "Security Guard:\nGuard A\nsite address: 1 Sample Road\n\
             Description of Duties Performed\n09:00\nEntry",
        )
        .unwrap();
        assert_eq!(records.address.as_deref(), Some("1 Sample Road"));
    }

    #[test]
    fn header_weather_is_read_without_any_activity() {
        let text = "Weather Condition: Clear\nTime\tDescription of Duties Performed\n";
        assert_eq!(parse(text), None);
        assert_eq!(header_weather(text).as_deref(), Some("Clear"));
        assert_eq!(header_weather("Weather Condition: Clear"), None);
    }

    #[test]
    fn text_without_the_heading_or_any_entry_has_no_records() {
        assert_eq!(parse("09:00\tSample entry"), None);
        assert_eq!(parse(""), None);
        assert_eq!(flat("No times here"), None);
        assert_eq!(flat("09:00\n\n"), None);
        assert_eq!(tabbed("09:00\t \nNote to S/O Guard B:\nNote"), None);
    }

    #[test]
    fn reads_back_a_report_the_app_wrote() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        log.save_shift_guards(
            shift,
            &GuardDetails {
                on_duty: "Guard A".to_owned(),
                relieved: "Guard B".to_owned(),
                relieving: "Guard C".to_owned(),
                start_time: "07:00".to_owned(),
                end_time: "15:00".to_owned(),
            },
            None,
        )
        .unwrap();
        for (time, message) in [
            ("09:00", "Sample lobby inspection"),
            ("10:00", "First line\n09:26 AM\n12345\nFloor 9 - 901"),
            ("11:00", "| Item | Count |\n|---|---|\n| Cones | 2 |"),
        ] {
            let at = shift.parse_activity_time(time).unwrap();
            log.record_at(shift, at, message).unwrap();
        }
        log.add_note(shift, "Sample note one").unwrap();
        log.add_note(shift, "Sample note two").unwrap();
        let snapshot =
            ReportSnapshot::load_with_weather(&mut log, shift, || "Test weather".to_owned())
                .unwrap();
        let word = snapshot.export_word(directory.path()).unwrap();

        let records = parse(&read_report(&word).unwrap().text).unwrap();
        assert_eq!(records.guard.as_deref(), Some("Guard A"));
        assert_eq!(records.relieved.as_deref(), Some("Guard B"));
        assert_eq!(records.relieved_by.as_deref(), Some("Guard C"));
        assert_eq!(records.start_time.as_deref(), Some("07:00"));
        assert_eq!(records.end_time.as_deref(), Some("15:00"));
        assert_eq!(records.weather.as_deref(), Some("Test weather"));
        assert!(records.address.is_some());
        let times: Vec<_> = records.activities.iter().map(|a| a.time.as_str()).collect();
        assert_eq!(
            times,
            [
                "06:50", "07:15", "09:00", "10:00", "11:00", "14:30", "15:00"
            ]
        );
        assert_eq!(records.activities[2].message, "Sample lobby inspection");
        assert_eq!(
            records.activities[3].message,
            "First line\n09:26 AM\n12345\nFloor 9 - 901"
        );
        assert_eq!(records.activities[4].message, "Item\nCount\nCones\n2");
        assert!(records.activities[6].message.ends_with("to Guard C."));
        assert_eq!(records.notes, ["Sample note one", "Sample note two"]);
    }

    #[test]
    fn a_pdf_of_a_report_is_shown_as_text_rather_than_guessed_records() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let at = shift.parse_activity_time("09:00").unwrap();
        log.record_at(shift, at, "Sample lobby inspection").unwrap();
        let snapshot =
            ReportSnapshot::load_with_weather(&mut log, shift, || "Test weather".to_owned())
                .unwrap();
        let pdf = snapshot.export_pdf(directory.path()).unwrap();
        log.import_local_report(&pdf).unwrap();

        let report = &log.history_detail(shift).unwrap().imported_reports[0];
        assert!(report.text.contains("Sample lobby inspection"));
        assert_eq!(report.records, None);
    }
}
