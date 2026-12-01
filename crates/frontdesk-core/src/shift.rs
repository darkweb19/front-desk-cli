use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::America::Toronto;

const DEFAULT_SHIFT_CODE: u8 = 2;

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

    pub fn date(self) -> NaiveDate {
        self.date
    }

    pub fn code(self) -> u8 {
        self.code
    }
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
