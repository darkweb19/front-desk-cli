//! Importing the reports of a whole week, without a click.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::{Shift, ShiftLog};

use super::imported::ImportKind;
use super::lookup::Lookup;
use super::{HistoryError, HistoryRow, HistoryWeek};

/// A week after the reports of its shifts have been imported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeekReports {
    pub week: HistoryWeek,
    /// Shifts whose report was imported by this call.
    pub changed: Vec<Shift>,
    /// Shifts without records whose report file exists but could not be read.
    pub unreadable: Vec<Shift>,
    /// Part of the folder search could not be read.
    pub incomplete: bool,
}

impl ShiftLog {
    /// Import the report of every shift of the week that has nothing saved or
    /// imported, from the places `import_shift_report` looks, searching the
    /// folders once for all of them. Source files are left as they are.
    pub fn import_week_reports(
        &mut self,
        date: Option<&str>,
        today: NaiveDate,
        spool_root: &Path,
        search_roots: &[PathBuf],
    ) -> Result<WeekReports, HistoryError> {
        let mut lookups: Vec<_> = self
            .history_week(date, today)?
            .rows
            .iter()
            .filter(|row| has_nothing_to_show(row))
            .map(|row| Lookup::new(row.shift))
            .collect();
        let incomplete = self.look_up_reports(&mut lookups, spool_root, search_roots)?;

        let mut changed = Vec::new();
        let mut unreadable = Vec::new();
        for lookup in lookups {
            if let Some((source, report)) = lookup.found {
                if self.store_local_report(report, &source, ImportKind::Found)? {
                    changed.push(lookup.shift);
                }
            } else if lookup.unreadable.is_some() {
                unreadable.push(lookup.shift);
            }
        }

        Ok(WeekReports {
            week: self.history_week(date, today)?,
            changed,
            unreadable,
            incomplete,
        })
    }
}

/// Publication jobs alone leave nothing to read in History.
fn has_nothing_to_show(row: &HistoryRow) -> bool {
    row.activity_count == 0 && row.note_count == 0 && row.imported_count == 0
}
