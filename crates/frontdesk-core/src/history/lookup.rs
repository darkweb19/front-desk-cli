//! Finding and importing the report of a shift that History has nothing to show for.

use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::local_reports::{LocalReportError, find_reports, read_report_as};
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

        let mut unreadable = None;
        let recorded =
            PublicationQueue::new(self, spool_root.to_owned()).recorded_reports(shift)?;
        if let Some(found) = self.import_first(shift, recorded, &mut unreadable)? {
            return Ok(found);
        }

        let stem = format!("{}{}", shift.date().format("%Y%m%d"), shift.code());
        let search = find_reports(&stem, search_roots)?;
        let mut paths = search.paths;
        paths.sort_by_cached_key(|path| {
            let pdf = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
            let modified = fs::metadata(path).and_then(|file| file.modified()).ok();
            (pdf, Reverse(modified))
        });
        let found = paths
            .into_iter()
            .filter_map(|path| {
                let file_name = path.file_name()?.to_str()?.to_owned();
                Some(RecordedReport { path, file_name })
            })
            .collect();
        if let Some(found) = self.import_first(shift, found, &mut unreadable)? {
            return Ok(found);
        }

        Ok(unreadable.unwrap_or(ShiftReportLookup::Missing {
            incomplete: search.incomplete,
        }))
    }

    /// Store the first candidate that reads, remembering the first that exists
    /// but does not.
    fn import_first(
        &mut self,
        shift: Shift,
        candidates: Vec<RecordedReport>,
        unreadable: &mut Option<ShiftReportLookup>,
    ) -> Result<Option<ShiftReportLookup>, HistoryError> {
        for RecordedReport { path, file_name } in candidates {
            match read_report_as(&path, &file_name) {
                Ok(report) if report.shift == shift => {
                    self.store_local_report(report)?;
                    return Ok(Some(ShiftReportLookup::Imported { file_name }));
                }
                Ok(_) => {}
                Err(LocalReportError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    unreadable.get_or_insert_with(|| ShiftReportLookup::Unreadable {
                        file_name,
                        reason: error.to_string(),
                    });
                }
            }
        }
        Ok(None)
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
