//! History one Monday-to-Sunday week at a time, chosen by week or by month.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate, TimeDelta, Weekday};
use rusqlite::{Transaction, TransactionBehavior};

use super::{
    HistoryError, HistoryQuery, HistoryRow, ShiftSummary, fill_report_counts, gather_summaries,
    sort_rows, summary_row,
};
use crate::{Shift, ShiftLog};

/// The range of dates a shift can have, as accepted by `Shift::parse`.
const FIRST_DATE: NaiveDate = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
const LAST_DATE: NaiveDate = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();

/// How many weeks, ending with this one, can always be opened.
const RECENT_WEEKS: i64 = 4;

/// A Monday-to-Sunday week.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WeekSpan {
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Zero for the week holding today, negative for a future week.
    pub weeks_ago: i64,
}

/// The shifts of one week, with the weeks that can be reached from it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryWeek {
    /// The Toronto date the weeks are counted from.
    pub today: NaiveDate,
    pub week: WeekSpan,
    /// The last four weeks, oldest first and ending with this week.
    pub recent: Vec<WeekSpan>,
    /// The Monday of the week before, when there is a reason to go back.
    pub earlier: Option<NaiveDate>,
    /// The Monday of the week after, when there is a reason to go forward.
    pub later: Option<NaiveDate>,
    /// Newest day first, then ascending shift code. Each day through today lists
    /// its regular shifts, with every count zero for one nothing is stored for.
    pub rows: Vec<HistoryRow>,
    /// The rows with stored records.
    pub shift_count: usize,
}

/// One week of a month's week list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonthWeek {
    pub span: WeekSpan,
    /// Counts the whole week, including days in a neighbouring month.
    pub shift_count: usize,
    /// False only for a future week with no shifts.
    pub available: bool,
}

/// The weeks touching one month. Months are written `YYYY-MM`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryMonth {
    pub month: String,
    pub previous: Option<String>,
    pub next: Option<String>,
    /// Oldest first.
    pub weeks: Vec<MonthWeek>,
}

/// The shift numbers a date always has, whether or not anything is stored.
fn regular_codes(date: NaiveDate) -> &'static [u8] {
    match date.weekday() {
        Weekday::Sat | Weekday::Sun => &[4, 5],
        _ => &[1, 2, 3],
    }
}

/// Add days, stopping at chrono's limits instead of overflowing.
fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(days))
        .unwrap_or(if days < 0 {
            NaiveDate::MIN
        } else {
            NaiveDate::MAX
        })
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    add_days(date, -i64::from(date.weekday().num_days_from_monday()))
}

/// The span starting on the Monday `start`. The last week a shift can be dated
/// in is cut short at the last supported date.
fn week_span(start: NaiveDate, this_monday: NaiveDate) -> WeekSpan {
    WeekSpan {
        start,
        end: add_days(start, 6).min(LAST_DATE),
        weeks_ago: this_monday.signed_duration_since(start).num_days() / 7,
    }
}

fn recent_weeks(this_monday: NaiveDate) -> Vec<WeekSpan> {
    (0..RECENT_WEEKS)
        .rev()
        .map(|weeks| week_span(add_days(this_monday, -7 * weeks), this_monday))
        .collect()
}

/// The recent weeks can always be reached. Beyond them, only saved shifts give
/// a reason to go further back.
fn earlier_week(week: WeekSpan, earliest_shift: Option<NaiveDate>) -> Option<NaiveDate> {
    let wanted =
        week.weeks_ago < RECENT_WEEKS - 1 || earliest_shift.is_some_and(|date| date < week.start);
    Some(add_days(week.start, -7)).filter(|start| wanted && *start >= FIRST_DATE)
}

fn later_week(week: WeekSpan, latest_shift: Option<NaiveDate>) -> Option<NaiveDate> {
    let wanted = week.weeks_ago > 0 || latest_shift.is_some_and(|date| date > week.end);
    Some(add_days(week.start, 7)).filter(|start| wanted && *start <= LAST_DATE)
}

/// The Mondays of every week with a day between `first` and `last`, which are
/// the ends of one month. A month touches six weeks at most.
fn month_mondays(first: NaiveDate, last: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    let monday = monday_of(first);
    (0..6)
        .map(move |week| add_days(monday, 7 * week))
        .take_while(move |start| *start <= last)
}

fn month_name(date: NaiveDate) -> String {
    date.format("%Y-%m").to_string()
}

/// The dates of the earliest and latest shift, without reading any report.
fn shift_date_range(
    summaries: &BTreeMap<(NaiveDate, u8), ShiftSummary>,
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    (
        summaries.keys().next().map(|&(date, _)| date),
        summaries.keys().next_back().map(|&(date, _)| date),
    )
}

impl ShiftLog {
    /// Read the week holding `date`, or holding `today` when no date is given,
    /// from a single database snapshot. `today` is the current Toronto date.
    /// A week is never cut into pages.
    pub fn history_week(
        &self,
        date: Option<&str>,
        today: NaiveDate,
    ) -> Result<HistoryWeek, HistoryError> {
        let today = today.clamp(FIRST_DATE, LAST_DATE);
        let day = match date {
            Some(date) => Shift::parse(date, 0)
                .map_err(|_| HistoryError::InvalidWeekDate)?
                .date(),
            None => today,
        };
        let this_monday = monday_of(today);
        let week = week_span(monday_of(day), this_monday);

        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Deferred)?;
        let summaries = gather_summaries(&transaction, &HistoryQuery::default())?;
        let (earliest, latest) = shift_date_range(&summaries);
        let mut rows = summaries
            .range((week.start, 0)..=(week.end, u8::MAX))
            .map(|(&(date, code), summary)| {
                let shift = Shift::parse(&date.to_string(), code)?;
                Ok(summary_row(shift, summary))
            })
            .collect::<Result<Vec<_>, HistoryError>>()?;
        let shift_count = rows.len();
        let last_day = week.end.min(today);
        for day in week.start.iter_days().take_while(|day| *day <= last_day) {
            for &code in regular_codes(day) {
                if !summaries.contains_key(&(day, code)) {
                    let shift = Shift::parse(&day.to_string(), code)?;
                    rows.push(summary_row(shift, &ShiftSummary::default()));
                }
            }
        }
        sort_rows(&mut rows);
        fill_report_counts(&transaction, &mut rows)?;
        transaction.commit()?;

        Ok(HistoryWeek {
            today,
            week,
            recent: recent_weeks(this_monday),
            earlier: earlier_week(week, earliest),
            later: later_week(week, latest),
            rows,
            shift_count,
        })
    }

    /// List the weeks of `month`, or of the month holding `today` when none is
    /// given, with the number of shifts in each. `today` is the current Toronto
    /// date.
    pub fn history_month(
        &self,
        month: Option<&str>,
        today: NaiveDate,
    ) -> Result<HistoryMonth, HistoryError> {
        let today = today.clamp(FIRST_DATE, LAST_DATE);
        let this_month = add_days(today, -i64::from(today.day0()));
        let first = match month {
            // Only a canonical YYYY-MM makes a canonical date with a day added.
            Some(month) => Shift::parse(&format!("{month}-01"), 0)
                .map_err(|_| HistoryError::InvalidMonth)?
                .date(),
            None => this_month,
        };
        let next_first = first
            .checked_add_months(Months::new(1))
            .ok_or(HistoryError::InvalidMonth)?;
        let last = add_days(next_first, -1);
        let this_monday = monday_of(today);

        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Deferred)?;
        let summaries = gather_summaries(&transaction, &HistoryQuery::default())?;
        transaction.commit()?;
        let (earliest, latest) = shift_date_range(&summaries);

        let weeks = month_mondays(first, last)
            .map(|start| {
                let span = week_span(start, this_monday);
                let shift_count = summaries
                    .range((span.start, 0)..=(span.end, u8::MAX))
                    .count();
                MonthWeek {
                    span,
                    shift_count,
                    available: span.weeks_ago >= 0 || shift_count > 0,
                }
            })
            .collect();

        let oldest_recent = add_days(this_monday, -7 * (RECENT_WEEKS - 1));
        let reaches_back = oldest_recent < first || earliest.is_some_and(|date| date < first);
        let previous = first
            .checked_sub_months(Months::new(1))
            .filter(|previous| reaches_back && *previous >= FIRST_DATE);
        let reaches_forward = first < this_month || latest.is_some_and(|date| date > last);

        Ok(HistoryMonth {
            month: month_name(first),
            previous: previous.map(month_name),
            next: (reaches_forward && next_first <= LAST_DATE).then(|| month_name(next_first)),
            weeks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::PublicationFilter;
    use rusqlite::params;
    use tempfile::{TempDir, tempdir};

    /// A Thursday in the week of 2026-12-28.
    const TODAY: &str = "2026-12-31";

    fn date(value: &str) -> NaiveDate {
        value.parse().unwrap()
    }

    fn log() -> (TempDir, ShiftLog) {
        let directory = tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("history.sqlite3")).unwrap();
        (directory, log)
    }

    fn note(log: &ShiftLog, day: &str, code: u8) {
        log.add_note(Shift::parse(day, code).unwrap(), "Sample handover")
            .unwrap();
    }

    fn job(log: &ShiftLog, file_name: &str) {
        log.connection
            .execute(
                "INSERT INTO publication_job
                 (file_name, spool_name, report_root, archive_root, stage)
                 VALUES (?1, ?1, X'', X'', 3)",
                params![file_name],
            )
            .unwrap();
    }

    fn imported(log: &ShiftLog, day: &str, code: u8, text: &str) {
        let file_name = format!("{}{code}.docx", day.replace('-', ""));
        log.connection
            .execute(
                "INSERT INTO imported_report (shift_date, shift_code, file_name, text)
                 VALUES (?1, ?2, ?3, ?4)",
                params![day, code, file_name, text],
            )
            .unwrap();
    }

    fn week(log: &ShiftLog, day: &str) -> HistoryWeek {
        log.history_week(Some(day), date(TODAY)).unwrap()
    }

    fn month(log: &ShiftLog, month: &str) -> HistoryMonth {
        log.history_month(Some(month), date(TODAY)).unwrap()
    }

    fn is_empty(row: &HistoryRow) -> bool {
        row.activity_count + row.note_count + row.publication_count + row.imported_count == 0
    }

    fn keys<'a>(rows: impl IntoIterator<Item = &'a HistoryRow>) -> Vec<(String, u8)> {
        rows.into_iter()
            .map(|row| (row.shift.date().to_string(), row.shift.code()))
            .collect()
    }

    fn recorded_rows(week: &HistoryWeek) -> Vec<HistoryRow> {
        week.rows
            .iter()
            .filter(|row| !is_empty(row))
            .cloned()
            .collect()
    }

    /// Each day's shift numbers, in the order the rows list them.
    fn by_day(week: &HistoryWeek) -> Vec<(String, Vec<u8>)> {
        let mut days = Vec::<(String, Vec<u8>)>::new();
        for (day, code) in keys(&week.rows) {
            match days.last_mut() {
                Some((last, codes)) if *last == day => codes.push(code),
                _ => days.push((day, vec![code])),
            }
        }
        days
    }

    fn expected(days: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
        days.iter()
            .map(|&(day, codes)| (day.to_owned(), codes.to_vec()))
            .collect()
    }

    fn counts(month: &HistoryMonth) -> Vec<usize> {
        month.weeks.iter().map(|week| week.shift_count).collect()
    }

    fn available(month: &HistoryMonth) -> Vec<bool> {
        month.weeks.iter().map(|week| week.available).collect()
    }

    #[test]
    fn a_week_holds_monday_through_sunday_newest_day_first() {
        let (_directory, log) = log();
        for (day, code) in [
            ("2026-12-27", 2),
            ("2026-12-28", 3),
            ("2026-12-28", 1),
            ("2027-01-03", 2),
            ("2027-01-04", 2),
        ] {
            note(&log, day, code);
        }

        let current = log.history_week(None, date(TODAY)).unwrap();
        assert_eq!(current.week.start, date("2026-12-28"));
        assert_eq!(current.week.end, date("2027-01-03"));
        assert_eq!(current.week.weeks_ago, 0);
        assert_eq!(
            keys(&recorded_rows(&current)),
            [("2027-01-03", 2), ("2026-12-28", 1), ("2026-12-28", 3)]
                .map(|(day, code)| (day.to_owned(), code))
        );
        assert_eq!(current.shift_count, 3);
        for day in ["2026-12-28", "2027-01-01", "2027-01-03"] {
            assert_eq!(week(&log, day), current);
        }
        assert_eq!(current.earlier, Some(date("2026-12-21")));
        assert_eq!(current.later, Some(date("2027-01-04")));
    }

    #[test]
    fn a_week_with_every_shift_code_on_every_day_is_complete() {
        let (_directory, log) = log();
        for day in 21..=27 {
            for code in 0..=9 {
                note(&log, &format!("2026-12-{day}"), code);
            }
        }
        let full = week(&log, "2026-12-21");
        assert_eq!((full.rows.len(), full.shift_count), (70, 70));
        assert_eq!(counts(&month(&log, "2026-12")), [0, 0, 0, 70, 0]);
    }

    #[test]
    fn an_empty_history_still_reaches_the_last_four_weeks() {
        let (_directory, log) = log();
        for (day, earlier) in [
            ("2026-12-28", Some("2026-12-21")),
            ("2026-12-14", Some("2026-12-07")),
            ("2026-12-07", None),
            ("2025-01-06", None),
        ] {
            let week = week(&log, day);
            assert!(week.rows.iter().all(is_empty));
            assert_eq!(week.shift_count, 0);
            assert_eq!(week.earlier, earlier.map(date), "{day}");
            assert_eq!(week.recent.len(), 4);
        }
        assert_eq!(week(&log, TODAY).later, None);
        assert_eq!(week(&log, "2026-12-21").later, Some(date("2026-12-28")));
        // A future week with nothing in it only offers the way back.
        let future = week(&log, "2027-02-01");
        assert!(future.rows.is_empty());
        assert_eq!(future.week.weeks_ago, -5);
        assert_eq!(future.earlier, Some(date("2027-01-25")));
        assert_eq!(future.later, None);

        let current = log.history_month(None, date(TODAY)).unwrap();
        assert_eq!(current.month, "2026-12");
        // The last four weeks all fall within December.
        assert_eq!(current.previous, None);
        // Early in January they reach back into it.
        let january = log.history_month(None, date("2027-01-05")).unwrap();
        assert_eq!(january.previous.as_deref(), Some("2026-12"));
        assert_eq!(current.next, None);
        assert_eq!(counts(&current), [0; 5]);
        assert_eq!(available(&current), [true; 5]);
        assert_eq!(month(&log, "2026-11").previous, None);
        assert_eq!(month(&log, "2026-11").next.as_deref(), Some("2026-12"));
        let ahead = month(&log, "2027-02");
        assert_eq!(ahead.next, None);
        assert_eq!(available(&ahead), [false; 4]);
    }

    #[test]
    fn older_shifts_keep_earlier_weeks_and_months_reachable() {
        let (_directory, log) = log();
        note(&log, "2026-09-15", 2);

        assert_eq!(week(&log, "2026-09-21").earlier, Some(date("2026-09-14")));
        assert_eq!(week(&log, "2026-09-14").earlier, None);
        assert_eq!(month(&log, "2026-10").previous.as_deref(), Some("2026-09"));
        assert_eq!(month(&log, "2026-09").previous, None);
    }

    #[test]
    fn future_dated_shifts_can_be_reached() {
        let (_directory, log) = log();
        note(&log, "2027-03-10", 2);

        assert_eq!(week(&log, TODAY).later, Some(date("2027-01-04")));
        assert_eq!(week(&log, "2027-03-08").later, None);
        assert_eq!(month(&log, "2026-12").next.as_deref(), Some("2027-01"));
        let march = month(&log, "2027-03");
        assert_eq!(march.next, None);
        assert_eq!(counts(&march), [0, 1, 0, 0, 0]);
        assert_eq!(available(&march), [false, true, false, false, false]);
    }

    #[test]
    fn publication_and_imported_only_shifts_match_what_search_lists() {
        let (_directory, log) = log();
        job(&log, "202612292.docx");
        job(&log, "~$202612303.docx");
        imported(
            &log,
            "2026-11-30",
            4,
            "Time\nDescription of Duties Performed\n09:00\nSample entry",
        );
        imported(
            &log,
            "2026-12-30",
            1,
            "Time\nDescription of Duties Performed\n09:00\nSample entry",
        );

        let current = week(&log, TODAY);
        let rows = recorded_rows(&current);
        assert_eq!((rows.len(), current.shift_count), (2, 2));
        assert_eq!(rows[0].imported_count, 1);
        assert_eq!(rows[0].report_activity_count, 1);
        assert_eq!(rows[1].published_count, 1);
        let search =
            HistoryQuery::parse("", "2026-12-28", "2027-01-03", "", PublicationFilter::Any)
                .unwrap();
        // Search never lists an empty shift.
        assert_eq!(log.search_history(&search, 0, 100).unwrap().rows, rows);
        // The first week listed for December began in November.
        assert_eq!(counts(&month(&log, "2026-12")), [1, 0, 0, 0, 2]);
    }

    #[test]
    fn shifts_at_the_supported_date_limits_do_not_overflow() {
        let (_directory, log) = log();
        note(&log, "0001-01-01", 2);
        note(&log, "9999-12-31", 2);

        // A past week of five weekdays and a weekend holds 19 regular shifts.
        let first = week(&log, "0001-01-07");
        assert_eq!((first.rows.len(), first.shift_count), (19, 1));
        assert_eq!(first.earlier, None);
        assert_eq!(first.later, Some(date("0001-01-08")));
        let last = week(&log, "9999-12-31");
        assert_eq!((last.rows.len(), last.shift_count), (1, 1));
        assert_eq!(last.week.end, LAST_DATE);
        assert_eq!(last.later, None);
        // The last week a shift can be dated in ends on a Friday.
        let reached = log.history_week(None, LAST_DATE).unwrap();
        assert_eq!((reached.rows.len(), reached.shift_count), (15, 1));
        assert_eq!(log.history_week(None, FIRST_DATE).unwrap().rows.len(), 3);

        assert_eq!(month(&log, "0001-01").previous, None);
        assert_eq!(month(&log, "9999-12").next, None);
        assert_eq!(counts(&month(&log, "9999-12")).iter().sum::<usize>(), 1);
        for today in [NaiveDate::MIN, NaiveDate::MAX] {
            assert_eq!(log.history_week(None, today).unwrap().recent.len(), 4);
            log.history_month(None, today).unwrap();
        }
    }

    #[test]
    fn each_day_through_today_lists_its_regular_shifts() {
        let (_directory, log) = log();
        let weekdays: &[(&str, &[u8])] = &[
            ("2027-01-01", &[1, 2, 3]),
            ("2026-12-31", &[1, 2, 3]),
            ("2026-12-30", &[1, 2, 3]),
            ("2026-12-29", &[1, 2, 3]),
            ("2026-12-28", &[1, 2, 3]),
        ];
        let on = |today: &str| log.history_week(Some("2026-12-28"), date(today)).unwrap();

        let friday = on("2027-01-01");
        assert_eq!(by_day(&friday), expected(weekdays));
        assert!(friday.rows.iter().all(is_empty));
        assert_eq!(friday.shift_count, 0);

        let mut all = expected(&[("2027-01-03", &[4, 5]), ("2027-01-02", &[4, 5])]);
        all.extend(expected(weekdays));
        assert_eq!(by_day(&on("2027-01-03")), all);
        // A week long past is listed in full.
        assert_eq!(by_day(&on("2027-03-01")), all);

        let monday = on("2026-12-28");
        assert_eq!(by_day(&monday), expected(&weekdays[4..]));
        // Nothing is listed for days still to come.
        assert!(on("2026-12-27").rows.is_empty());
    }

    #[test]
    fn stored_shifts_join_the_regular_ones_without_repeating_them() {
        let (_directory, log) = log();
        for (day, code) in [("2026-12-29", 2), ("2026-12-29", 7), ("2027-01-02", 5)] {
            note(&log, day, code);
        }

        let week = log.history_week(None, date("2026-12-29")).unwrap();
        assert_eq!(
            by_day(&week),
            expected(&[
                // A shift dated ahead shows without the rest of its day.
                ("2027-01-02", &[5]),
                ("2026-12-29", &[1, 2, 3, 7]),
                ("2026-12-28", &[1, 2, 3]),
            ])
        );
        assert_eq!(week.shift_count, 3);
        assert_eq!(recorded_rows(&week).len(), 3);
    }

    #[test]
    fn dates_and_months_must_be_canonical() {
        let (_directory, log) = log();
        for value in ["", "2026-1-05", "2026-13-01", "2026-12", "0000-01-01"] {
            assert!(
                matches!(
                    log.history_week(Some(value), date(TODAY)),
                    Err(HistoryError::InvalidWeekDate)
                ),
                "{value}"
            );
        }
        for value in ["", "2026-1", "2026-13", "2026-12-01", "0000-01"] {
            assert!(
                matches!(
                    log.history_month(Some(value), date(TODAY)),
                    Err(HistoryError::InvalidMonth)
                ),
                "{value}"
            );
        }
    }

    #[test]
    fn weeks_run_from_monday_to_sunday_across_the_year_end() {
        for day in ["2026-12-28", "2026-12-31", "2027-01-03"] {
            assert_eq!(monday_of(date(day)), date("2026-12-28"));
        }
        assert_eq!(monday_of(date("2027-01-04")), date("2027-01-04"));
        let span = week_span(date("2026-12-28"), date("2027-01-11"));
        assert_eq!(span.end, date("2027-01-03"));
        assert_eq!(span.weeks_ago, 2);
        assert_eq!(
            week_span(date("2027-01-04"), date("2026-12-28")).weeks_ago,
            -1
        );
    }

    #[test]
    fn daylight_saving_weeks_still_hold_seven_dates() {
        // Toronto changes clocks on 2026-03-08 and 2026-11-01, both Sundays.
        for (day, monday) in [("2026-03-08", "2026-03-02"), ("2026-11-01", "2026-10-26")] {
            let span = week_span(monday_of(date(day)), date("2026-12-28"));
            assert_eq!((span.start, span.end), (date(monday), date(day)));
            assert_eq!(
                span.weeks_ago,
                (date("2026-12-28") - date(monday)).num_days() / 7
            );
        }
    }

    #[test]
    fn recent_weeks_are_four_and_end_with_this_week() {
        let recent = recent_weeks(date("2027-01-11"));
        assert_eq!(
            recent
                .iter()
                .map(|week| (week.start, week.weeks_ago))
                .collect::<Vec<_>>(),
            vec![
                (date("2026-12-21"), 3),
                (date("2026-12-28"), 2),
                (date("2027-01-04"), 1),
                (date("2027-01-11"), 0),
            ]
        );
    }

    #[test]
    fn a_month_lists_each_week_that_touches_it() {
        let mondays = |first, last| month_mondays(date(first), date(last)).collect::<Vec<_>>();
        // December 2026 starts on a Tuesday, in a week that began in November.
        assert_eq!(
            mondays("2026-12-01", "2026-12-31"),
            [
                "2026-11-30",
                "2026-12-07",
                "2026-12-14",
                "2026-12-21",
                "2026-12-28"
            ]
            .map(date)
        );
        assert_eq!(mondays("2027-02-01", "2027-02-28").len(), 4);
        assert_eq!(mondays("2026-08-01", "2026-08-31").len(), 6);
    }

    #[test]
    fn supported_date_limits_end_navigation_without_overflowing() {
        let first = week_span(monday_of(FIRST_DATE), date("2026-12-28"));
        assert_eq!(first.start, FIRST_DATE);
        assert_eq!(earlier_week(first, Some(FIRST_DATE)), None);

        let last = week_span(monday_of(LAST_DATE), date("2026-12-28"));
        assert_eq!(last.end, LAST_DATE);
        assert_eq!(later_week(last, Some(LAST_DATE)), None);

        assert_eq!(add_days(NaiveDate::MIN, -1), NaiveDate::MIN);
        assert_eq!(add_days(NaiveDate::MAX, 1), NaiveDate::MAX);
    }
}
