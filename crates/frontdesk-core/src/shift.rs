use std::fmt;

use chrono::{DateTime, Datelike, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::America::Toronto;
use thiserror::Error;

const DEFAULT_SHIFT_CODE: u8 = 2;

#[derive(Debug, Error)]
pub enum ShiftError {
    #[error("use a report date in YYYY-MM-DD format")]
    Date,
    #[error("the shift code must be one digit from 0 to 9")]
    Code,
    #[error("use HH:MM or an RFC 3339 timestamp with an explicit offset")]
    Time,
    #[error("this time did not occur on the report date in Toronto")]
    MissingTime,
    #[error(
        "this time occurred twice in Toronto. Use an RFC 3339 timestamp with the intended offset"
    )]
    AmbiguousTime,
}

/// The report date and shift-code digit used to identify a shift.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shift {
    date: NaiveDate,
    code: u8,
}

impl Shift {
    pub fn current() -> Self {
        Self::for_instant(Utc::now())
    }

    pub fn for_instant(now: DateTime<Utc>) -> Self {
        Self {
            date: now.with_timezone(&Toronto).date_naive(),
            code: DEFAULT_SHIFT_CODE,
        }
    }

    pub fn parse(date: &str, code: u8) -> Result<Self, ShiftError> {
        let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| ShiftError::Date)?;
        if !(1..=9999).contains(&parsed.year()) || parsed.to_string() != date {
            return Err(ShiftError::Date);
        }
        if code > 9 {
            return Err(ShiftError::Code);
        }
        Ok(Self { date: parsed, code })
    }

    /// Resolve a clock time on the Toronto report date, or use an explicit instant.
    pub fn parse_activity_time(self, input: &str) -> Result<DateTime<Utc>, ShiftError> {
        if let Ok(timestamp) = DateTime::parse_from_rfc3339(input) {
            if timestamp.timestamp_subsec_nanos() >= 1_000_000_000 {
                return Err(ShiftError::Time);
            }
            return Ok(timestamp.to_utc());
        }
        let time = parse_clock_time(input)?;
        match Toronto.from_local_datetime(&self.date.and_time(time)) {
            LocalResult::Single(timestamp) => Ok(timestamp.to_utc()),
            LocalResult::None => Err(ShiftError::MissingTime),
            LocalResult::Ambiguous(_, _) => Err(ShiftError::AmbiguousTime),
        }
    }

    pub fn date(self) -> NaiveDate {
        self.date
    }

    pub fn code(self) -> u8 {
        self.code
    }
}

/// Parse a 24-hour clock time written as exactly HH:MM.
pub(crate) fn parse_clock_time(input: &str) -> Result<NaiveTime, ShiftError> {
    let time = NaiveTime::parse_from_str(input, "%H:%M").map_err(|_| ShiftError::Time)?;
    if time.format("%H:%M").to_string() != input {
        return Err(ShiftError::Time);
    }
    Ok(time)
}

impl fmt::Display for Shift {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} / Shift {}", self.date, self.code)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Activity {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    pub message: String,
}

impl Activity {
    pub fn toronto_time(&self) -> String {
        self.occurred_at
            .with_timezone(&Toronto)
            .format("%H:%M")
            .to_string()
    }
    /// Include the date for overnight activities and the offset for repeated clock times.
    pub fn label_for_shift(&self, shift: Shift) -> String {
        let local = self.occurred_at.with_timezone(&Toronto);
        let ambiguous = matches!(
            Toronto.from_local_datetime(&local.naive_local()),
            LocalResult::Ambiguous(_, _)
        );
        let format = match (local.date_naive() == shift.date(), ambiguous) {
            (true, false) => "%H:%M",
            (true, true) => "%H:%M %:z",
            (false, false) => "%Y-%m-%d %H:%M",
            (false, true) => "%Y-%m-%d %H:%M %:z",
        };
        local.format(format).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_noncanonical_shift_dates_and_codes() {
        assert!(Shift::parse("2026-08-15", 9).is_ok());
        assert!(matches!(
            Shift::parse("2026-8-15", 2),
            Err(ShiftError::Date)
        ));
        assert!(matches!(
            Shift::parse("0000-01-01", 2),
            Err(ShiftError::Date)
        ));
        assert!(matches!(
            Shift::parse("2026-08-15", 10),
            Err(ShiftError::Code)
        ));
    }

    #[test]
    fn resolves_toronto_clock_times_and_rejects_dst_gaps_and_folds() {
        let summer = Shift::parse("2026-08-15", 2).unwrap();
        assert_eq!(
            summer.parse_activity_time("10:30").unwrap(),
            "2026-08-15T14:30:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert!(matches!(
            summer.parse_activity_time("1:30"),
            Err(ShiftError::Time)
        ));

        let spring = Shift::parse("2026-03-08", 2).unwrap();
        assert!(matches!(
            spring.parse_activity_time("02:30"),
            Err(ShiftError::MissingTime)
        ));
        let fall = Shift::parse("2026-11-01", 2).unwrap();
        assert!(matches!(
            fall.parse_activity_time("01:30"),
            Err(ShiftError::AmbiguousTime)
        ));
        let first = fall
            .parse_activity_time("2026-11-01T01:30:00-04:00")
            .unwrap();
        let second = fall
            .parse_activity_time("2026-11-01T01:30:00-05:00")
            .unwrap();
        assert_eq!((second - first).num_hours(), 1);
        let activity = |occurred_at| Activity {
            id: 1,
            occurred_at,
            message: String::new(),
        };
        assert_eq!(activity(first).label_for_shift(fall), "01:30 -04:00");
        assert_eq!(activity(second).label_for_shift(fall), "01:30 -05:00");
        assert_eq!(
            activity(second).label_for_shift(summer),
            "2026-11-01 01:30 -05:00"
        );
        assert!(matches!(
            summer.parse_activity_time("2016-12-31T23:59:60Z"),
            Err(ShiftError::Time)
        ));
    }

    #[test]
    fn toronto_work_date_can_differ_from_utc_date() {
        let instant = "2026-01-01T04:30:00Z".parse().unwrap();
        let shift = Shift::for_instant(instant);
        assert_eq!(shift.date(), NaiveDate::from_ymd_opt(2025, 12, 31).unwrap());
        assert_eq!(shift.code(), 2);
    }

    #[test]
    fn activity_time_uses_toronto_daylight_offset() {
        let activity = Activity {
            id: 1,
            occurred_at: "2026-08-15T14:00:00Z".parse().unwrap(),
            message: "Checked lobby".to_owned(),
        };
        assert_eq!(activity.toronto_time(), "10:00");
    }
}
