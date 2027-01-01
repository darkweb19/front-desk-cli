//! Finding and importing the report of a shift that History has nothing to show for.

use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::local_reports::{LocalReportError, ReadReport, find_shift_reports, read_report_as};
use crate::publication::{PublicationQueue, RecordedReport};
use crate::{Shift, ShiftLog};

use super::HistoryError;

/// What came of looking for a shift's report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShiftReportLookup {
    Imported {
        file_name: String,
    },
    /// The shift already has activities, notes, or an imported report.
    Unneeded,
    Missing {
        /// Part of the search could not be read.
        incomplete: bool,
    },
    Unreadable {
        file_name: String,
        reason: String,
    },
}

/// A search for one shift's report, and what came of it.
struct Lookup {
    shift: Shift,
    /// The first file that read as the shift's report.
    found: Option<(PathBuf, ReadReport)>,
    /// The first file that exists but did not read.
    unreadable: Option<(String, LocalReportError)>,
}

impl Lookup {
    fn new(shift: Shift) -> Self {
        Self {
            shift,
            found: None,
            unreadable: None,
        }
    }

    /// Read `candidates` in order until one is the shift's report.
    fn read_first(&mut self, candidates: impl IntoIterator<Item = RecordedReport>) {
        for RecordedReport { path, file_name } in candidates {
            match read_report_as(&path, &file_name) {
                Ok(report) if report.shift == self.shift => {
                    self.found = Some((path, report));
                    return;
                }
                Ok(_) => {}
                Err(LocalReportError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    self.unreadable.get_or_insert((file_name, error));
                }
            }
        }
    }
}

/// Word files before PDFs, and the most recently modified of each first.
fn preferred_order(mut paths: Vec<PathBuf>) -> impl Iterator<Item = RecordedReport> {
    paths.sort_by_cached_key(|path| {
        let pdf = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
        let modified = fs::metadata(path).and_then(|file| file.modified()).ok();
        (pdf, Reverse(modified))
    });
    paths.into_iter().filter_map(|path| {
        let file_name = path.file_name()?.to_str()?.to_owned();
        Some(RecordedReport { path, file_name })
    })
}

impl ShiftLog {
    /// Import the report of a shift with nothing saved or imported. Files that
    /// publication recorded are tried first, then `search_roots` are searched
    /// for the shift's report name. Source files are left as they are.
    pub fn import_shift_report(
        &mut self,
        shift: Shift,
        spool_root: &Path,
        search_roots: &[PathBuf],
    ) -> Result<ShiftReportLookup, HistoryError> {
        if self.has_history_content(shift)? {
            return Ok(ShiftReportLookup::Unneeded);
        }

        let mut lookups = [Lookup::new(shift)];
        let incomplete = self.look_up_reports(&mut lookups, spool_root, search_roots)?;
        let [
            Lookup {
                found, unreadable, ..
            },
        ] = lookups;
        if let Some((_, report)) = found {
            let file_name = report.file_name.clone();
            self.store_local_report(report)?;
            return Ok(ShiftReportLookup::Imported { file_name });
        }
        Ok(match unreadable {
            Some((file_name, error)) => ShiftReportLookup::Unreadable {
                file_name,
                reason: error.to_string(),
            },
            None => ShiftReportLookup::Missing { incomplete },
        })
    }

    /// Try the files that publication recorded for each shift, then search the
    /// folders once for the shifts still without a report. Nothing is stored.
    /// Returns whether part of that search could not be read.
    fn look_up_reports(
        &self,
        lookups: &mut [Lookup],
        spool_root: &Path,
        search_roots: &[PathBuf],
    ) -> Result<bool, HistoryError> {
        let queue = PublicationQueue::new(self, spool_root.to_owned());
        for lookup in lookups.iter_mut() {
            lookup.read_first(queue.recorded_reports(lookup.shift)?);
        }

        let mut missing: Vec<_> = lookups
            .iter_mut()
            .filter(|lookup| lookup.found.is_none())
            .collect();
        if missing.is_empty() {
            return Ok(false);
        }
        let shifts: Vec<_> = missing.iter().map(|lookup| lookup.shift).collect();
        let mut incomplete = false;
        let searches = find_shift_reports(&shifts, search_roots);
        for (lookup, search) in missing.iter_mut().zip(searches) {
            incomplete |= search.incomplete;
            lookup.read_first(preferred_order(search.paths));
        }
        Ok(incomplete)
    }

    fn has_history_content(&self, shift: Shift) -> Result<bool, HistoryError> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM activity WHERE shift_date = ?1 AND shift_code = ?2)
                 OR EXISTS(SELECT 1 FROM handover_note WHERE shift_date = ?1 AND shift_code = ?2)
                 OR EXISTS(SELECT 1 FROM imported_report WHERE shift_date = ?1 AND shift_code = ?2)",
            params![shift.date().to_string(), shift.code()],
            |row| row.get(0),
        )?)
    }
}
