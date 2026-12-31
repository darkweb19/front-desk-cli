//! History one Monday-to-Sunday week at a time.

use chrono::{Datelike, NaiveDate, TimeDelta};
use rusqlite::{Transaction, TransactionBehavior};

use super::{
    HistoryError, HistoryQuery, HistoryRow, fill_report_counts, gather_summaries, sort_rows,
    summary_row,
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

/// Every shift of one week, with the weeks that can be reached from it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryWeek {
    pub week: WeekSpan,
    /// The last four weeks, oldest first and ending with this week.
    pub recent: Vec<WeekSpan>,
    /// The Monday of the week before, when there is a reason to go back.
    pub earlier: Option<NaiveDate>,
    /// The Monday of the week after, when there is a reason to go forward.
    pub later: Option<NaiveDate>,
    /// Newest day first, then ascending shift code.
    pub rows: Vec<HistoryRow>,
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
        let earliest = summaries.keys().next().map(|&(date, _)| date);
        let latest = summaries.keys().next_back().map(|&(date, _)| date);
        let mut rows = summaries
            .range((week.start, 0)..=(week.end, u8::MAX))
            .map(|(&(date, code), summary)| {
                let shift = Shift::parse(&date.to_string(), code)?;
                Ok(summary_row(shift, summary))
            })
            .collect::<Result<Vec<_>, HistoryError>>()?;
        sort_rows(&mut rows);
        fill_report_counts(&transaction, &mut rows)?;
        transaction.commit()?;

        Ok(HistoryWeek {
            week,
            recent: recent_weeks(this_monday),
            earlier: earlier_week(week, earliest),
            later: later_week(week, latest),
            rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(value: &str) -> NaiveDate {
        value.parse().unwrap()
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
