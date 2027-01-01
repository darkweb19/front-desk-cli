//! Importing the reports of a whole week, without a click.

use std::cmp::Reverse;
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::local_reports::{LocalReportError, read_report_as};
use crate::{Shift, ShiftLog};

use super::imported::{ImportKind, newest_import, same_text};
use super::lookup::Lookup;
use super::{HistoryError, HistoryWeek};

/// For this many days after a shift's date its imported report is read again,
/// in case it was imported while it was still being written.
const REREAD_DAYS: i64 = 7;

/// A week after the reports of its shifts have been imported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeekReports {
    pub week: HistoryWeek,
    /// Shifts whose report was imported or updated by this call.
    pub changed: Vec<Shift>,
    /// Shifts without records whose report file exists but could not be read.
    pub unreadable: Vec<Shift>,
    /// Part of the folder search could not be read.
    pub incomplete: bool,
}

/// What came of reading a shift's newest import again.
enum Reread {
    Unchanged,
    Updated,
    /// Its file is unknown, or gone, so look for one with this name.
    LookFor(String),
}

impl ShiftLog {
    /// Import the report of every shift of the week that has nothing saved or
    /// imported, from the places `import_shift_report` looks, searching the
    /// folders once for all of them. The imported report of a recent shift
    /// without saved records is brought up to date with its file. Source files
    /// are left as they are.
    pub fn import_week_reports(
        &mut self,
        date: Option<&str>,
        today: NaiveDate,
        spool_root: &Path,
        search_roots: &[PathBuf],
    ) -> Result<WeekReports, HistoryError> {
        let week = self.history_week(date, today)?;
        let mut changed = Vec::new();
        let mut lookups = Vec::new();
        for row in &week.rows {
            // Saved records win over any report.
            if row.activity_count > 0 || row.note_count > 0 {
                continue;
            }
            if row.imported_count == 0 {
                lookups.push(Lookup::new(row.shift));
            } else if (week.today - row.shift.date()).num_days() <= REREAD_DAYS {
                match self.reread_newest_import(row.shift)? {
                    Reread::Unchanged => {}
                    Reread::Updated => changed.push(row.shift),
                    Reread::LookFor(file_name) => {
                        lookups.push(Lookup::named(row.shift, file_name));
                    }
                }
            }
        }
        let incomplete = self.look_up_reports(&mut lookups, spool_root, search_roots)?;

        let mut unreadable = Vec::new();
        for lookup in lookups {
            let kind = match lookup.file_name {
                None => ImportKind::Found,
                Some(_) => ImportKind::Changed,
            };
            if let Some((source, report)) = lookup.found {
                match self.store_local_report(report, &source, kind) {
                    Ok(true) => changed.push(lookup.shift),
                    // A shift holding as many imports as it can keeps those.
                    Ok(false) | Err(HistoryError::ImportLimit) => {}
                    Err(error) => return Err(error),
                }
            } else if kind == ImportKind::Found && lookup.unreadable.is_some() {
                unreadable.push(lookup.shift);
            }
        }
        changed.sort_by_key(|shift| (Reverse(shift.date()), shift.code()));

        Ok(WeekReports {
            week: self.history_week(date, today)?,
            changed,
            unreadable,
            incomplete,
        })
    }

    /// Read the file of the newest import of a shift without saved records, and
    /// replace the stored text where the file now says something else.
    fn reread_newest_import(&mut self, shift: Shift) -> Result<Reread, HistoryError> {
        let Some(stored) = newest_import(&self.connection, shift)? else {
            return Ok(Reread::Unchanged);
        };
        let Some(source) = stored.source else {
            return Ok(Reread::LookFor(stored.file_name));
        };
        match read_report_as(&source, &stored.file_name) {
            Ok(report) => {
                if report.shift == shift
                    && !same_text(&stored.text, &report.text)
                    && self.replace_imported_text(stored.id, &report)?
                {
                    return Ok(Reread::Updated);
                }
            }
            // A file the user chose is the version they wanted, even once gone.
            Err(LocalReportError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                if stored.automatic {
                    return Ok(Reread::LookFor(stored.file_name));
                }
            }
            // Word replaces a file while saving it, so try again next time.
            Err(_) => {}
        }
        Ok(Reread::Unchanged)
    }
}
