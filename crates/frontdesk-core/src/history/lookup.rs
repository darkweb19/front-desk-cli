//! Finding and importing the report of a shift that History has nothing to show for.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use crate::local_reports::{LocalReportError, ReadReport, find_shift_reports, read_report_as};
use crate::publication::{PublicationQueue, RecordedReport};
use crate::{Shift, ShiftLog};

use super::HistoryError;
use super::imported::{ImportKind, has_history_content};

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
pub(super) struct Lookup {
    pub(super) shift: Shift,
    /// When set, only a file of this name will do, ignoring case.
    pub(super) file_name: Option<String>,
    /// The first file that read as the shift's report.
    pub(super) found: Option<(PathBuf, ReadReport)>,
    /// The first file that exists but did not read.
    pub(super) unreadable: Option<(String, LocalReportError)>,
}

impl Lookup {
    pub(super) fn new(shift: Shift) -> Self {
        Self {
            shift,
            file_name: None,
            found: None,
            unreadable: None,
        }
    }

    /// Look only for another copy of the report called `file_name`.
    pub(super) fn named(shift: Shift, file_name: String) -> Self {
        Self {
            file_name: Some(file_name),
            ..Self::new(shift)
        }
    }

    /// Read `candidates` in order until one is the shift's report.
    fn read_first(&mut self, candidates: impl IntoIterator<Item = RecordedReport>) {
        for RecordedReport { path, file_name } in candidates {
            if self
                .file_name
                .as_ref()
                .is_some_and(|wanted| !wanted.eq_ignore_ascii_case(&file_name))
            {
                continue;
            }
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
    /// publication recorded are tried first, then the shift's saved Word folder,
    /// `search_roots`, and the guard presets' Word folders are searched for the
    /// shift's report name. Source files are left as they are.
    pub fn import_shift_report(
        &mut self,
        shift: Shift,
        spool_root: &Path,
        search_roots: &[PathBuf],
    ) -> Result<ShiftReportLookup, HistoryError> {
        if has_history_content(&self.connection, shift)? {
            return Ok(ShiftReportLookup::Unneeded);
        }

        let mut lookups = [Lookup::new(shift)];
        let incomplete = self.look_up_reports(&mut lookups, spool_root, search_roots)?;
        let [
            Lookup {
                found, unreadable, ..
            },
        ] = lookups;
        if let Some((source, report)) = found {
            let file_name = report.file_name.clone();
            let stored = self.store_local_report(report, &source, ImportKind::Found)?;
            return Ok(if stored {
                ShiftReportLookup::Imported { file_name }
            } else {
                ShiftReportLookup::Unneeded
            });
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
    pub(super) fn look_up_reports(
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
        let searches = find_shift_reports(&shifts, &self.report_folders(&shifts, search_roots)?);
        for (lookup, search) in missing.iter_mut().zip(searches) {
            incomplete |= search.incomplete;
            lookup.read_first(preferred_order(search.paths));
        }
        Ok(incomplete)
    }

    /// The folders to search for the reports of `shifts`: the Word folders saved
    /// with them, then `search_roots`, then those of the guard presets. Only a
    /// preset can point to the folder of a shift nothing was saved for. A search
    /// drops the folders past its limit, so the likeliest come first.
    fn report_folders(
        &self,
        shifts: &[Shift],
        search_roots: &[PathBuf],
    ) -> Result<Vec<PathBuf>, HistoryError> {
        let mut folders = Vec::new();
        let mut saved = self.connection.prepare(
            "SELECT word_folder FROM shift_guards WHERE shift_date = ?1 AND shift_code = ?2",
        )?;
        for shift in shifts {
            let folder = saved
                .query_row(params![shift.date().to_string(), shift.code()], |row| {
                    row.get::<_, String>(0)
                })
                .optional()?;
            folders.extend(folder.map(PathBuf::from));
        }
        folders.extend_from_slice(search_roots);
        let mut presets = self
            .connection
            .prepare("SELECT word_folder FROM guard_preset ORDER BY id")?;
        for folder in presets.query_map([], |row| row.get::<_, String>(0))? {
            folders.push(PathBuf::from(folder?));
        }
        // A preset without a folder of its own saves an empty one.
        let mut seen = HashSet::new();
        folders.retain(|folder| folder.is_absolute() && seen.insert(folder.clone()));
        Ok(folders)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GuardDetails;

    #[test]
    fn a_search_covers_the_shift_folders_then_the_roots_then_every_preset_folder() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let folder = |name: &str| directory.path().join(name);
        let details = |name: &str| GuardDetails {
            on_duty: name.into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let preset = |log: &ShiftLog, name: &str, word_folder: &str| {
            log.save_guard_preset(None, &details(name), word_folder)
                .unwrap()
        };
        let first = preset(&log, "Casey Example", folder("shift").to_str().unwrap());
        preset(&log, "Riley Example", folder("preset").to_str().unwrap());
        preset(&log, "Avery Example", folder("documents").to_str().unwrap());
        preset(&log, "Morgan Example", "");
        let shift = Shift::parse("2026-12-09", 3).unwrap();
        log.save_shift_guards(shift, &first.details, Some(first.id))
            .unwrap();
        let empty = Shift::parse("2026-12-10", 1).unwrap();

        let roots = [
            folder("desktop"),
            folder("documents"),
            PathBuf::from("relative"),
            folder("desktop"),
        ];
        assert_eq!(
            log.report_folders(&[empty, shift], &roots).unwrap(),
            ["shift", "desktop", "documents", "preset"].map(folder)
        );
        // Without a folder saved for the shift, a preset's comes after the roots.
        assert_eq!(
            log.report_folders(&[empty], &roots).unwrap(),
            ["desktop", "documents", "shift", "preset"].map(folder)
        );
    }
}
