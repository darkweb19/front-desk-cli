use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::local_reports::{ReadReport, read_report};
use crate::native_path::{decode_path, encode_path};
use crate::{Shift, ShiftLog};

use super::{HistoryError, ReportRecords, records};

pub(crate) const MAX_IMPORTS_PER_SHIFT: usize = 20;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedReport {
    pub id: i64,
    pub file_name: String,
    pub text: String,
    /// `None` when the text cannot be shown as activities and notes.
    pub records: Option<ReportRecords>,
}

impl ImportedReport {
    pub(super) fn read_records(file_name: &str, text: &str) -> Option<ReportRecords> {
        // PDF text follows the page layout: wrapped lines cut header values short
        // and can leave a time from a sentence alone on a line.
        let pdf = Path::new(file_name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
        if pdf { None } else { records::parse(text) }
    }
}

pub struct ReportImport {
    pub shift: Shift,
    pub imported: bool,
}

/// Why a report is being stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ImportKind {
    /// The user chose the file.
    Chosen,
    /// FrontDesk found it for a shift with nothing saved or imported.
    Found,
    /// FrontDesk found another version of a shift's imported report.
    Changed,
}

/// One stored import and what is known of its file.
pub(super) struct StoredImport {
    pub(super) id: i64,
    pub(super) file_name: String,
    pub(super) text: String,
    /// `None` for an import that did not record its file.
    pub(super) source: Option<PathBuf>,
    pub(super) automatic: bool,
}

impl ShiftLog {
    /// Extract a local report and keep its text as a separate History record.
    pub fn import_local_report(&mut self, path: &Path) -> Result<ReportImport, HistoryError> {
        let report = read_report(path)?;
        let shift = report.shift;
        let imported = self.store_local_report(report, path, ImportKind::Chosen)?;
        Ok(ReportImport { shift, imported })
    }

    pub fn history_is_imported_only(&self, shift: Shift) -> Result<bool, HistoryError> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM imported_report WHERE shift_date = ?1 AND shift_code = ?2)
                AND NOT EXISTS(SELECT 1 FROM activity WHERE shift_date = ?1 AND shift_code = ?2)
                AND NOT EXISTS(SELECT 1 FROM handover_note WHERE shift_date = ?1 AND shift_code = ?2)",
            params![shift.date().to_string(), shift.code()],
            |row| row.get(0),
        )?)
    }

    /// Store a report read from `source`, unless the shift already holds the
    /// same one. A report FrontDesk found is not stored for a shift that has
    /// something to show by now, and a changed one not for a shift with saved
    /// activities or notes. Returns whether it was added.
    pub(super) fn store_local_report(
        &mut self,
        report: ReadReport,
        source: &Path,
        kind: ImportKind,
    ) -> Result<bool, HistoryError> {
        let date = report.shift.date().to_string();
        let code = report.shift.code();
        let source = std::path::absolute(source)
            .ok()
            .map(|source| encode_path(&source));
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A shift can gain records while its report is looked for and read.
        let overtaken = match kind {
            ImportKind::Chosen => false,
            ImportKind::Found => has_history_content(&tx, report.shift)?,
            ImportKind::Changed => has_saved_records(&tx, report.shift)?,
        };
        if overtaken {
            return Ok(false);
        }
        let (count, duplicate) = {
            let mut statement = tx.prepare(
                "SELECT id, text, file_name = ?3 COLLATE NOCASE
                 FROM imported_report WHERE shift_date = ?1 AND shift_code = ?2
                 ORDER BY id",
            )?;
            let mut rows = statement.query(params![date, code, report.file_name])?;
            let (mut count, mut duplicate) = (0, None);
            while let Some(row) = rows.next()? {
                count += 1;
                if row.get::<_, bool>(2)? && same_text(&row.get::<_, String>(1)?, &report.text) {
                    duplicate = Some(row.get::<_, i64>(0)?);
                }
            }
            (count, duplicate)
        };
        match duplicate {
            // Choosing a stored report makes it the user's own.
            Some(id) if kind == ImportKind::Chosen => {
                tx.execute(
                    "UPDATE imported_report SET source_path = ?2, automatic = 0 WHERE id = ?1",
                    params![id, source],
                )?;
            }
            // An earlier version did not record where its imports came from.
            Some(id) => {
                tx.execute(
                    "UPDATE imported_report SET source_path = ?2
                     WHERE id = ?1 AND source_path IS NULL",
                    params![id, source],
                )?;
            }
            None => {
                if count >= MAX_IMPORTS_PER_SHIFT {
                    return Err(HistoryError::ImportLimit);
                }
                tx.execute(
                    "INSERT INTO imported_report
                     (shift_date, shift_code, file_name, text, source_path, automatic)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        date,
                        code,
                        report.file_name,
                        report.text,
                        source,
                        kind != ImportKind::Chosen
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(duplicate.is_none())
    }

    /// Replace the text of one import with what its file holds now. Returns
    /// `false` for a shift with saved activities or notes, which is left alone.
    pub(super) fn replace_imported_text(
        &mut self,
        id: i64,
        report: &ReadReport,
    ) -> Result<bool, HistoryError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if has_saved_records(&tx, report.shift)? {
            return Ok(false);
        }
        tx.execute(
            "UPDATE imported_report SET text = ?2 WHERE id = ?1",
            params![id, report.text],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

/// Spacing depends on how the app version that stored a text laid out tables,
/// so it does not make two reports different.
pub(super) fn same_text(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

/// Whether the shift has saved activities or notes, which win over any report.
pub(super) fn has_saved_records(connection: &Connection, shift: Shift) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM activity WHERE shift_date = ?1 AND shift_code = ?2)
             OR EXISTS(SELECT 1 FROM handover_note WHERE shift_date = ?1 AND shift_code = ?2)",
        params![shift.date().to_string(), shift.code()],
        |row| row.get(0),
    )
}

/// Whether the shift has saved activities or notes, or an imported report.
pub(super) fn has_history_content(connection: &Connection, shift: Shift) -> rusqlite::Result<bool> {
    Ok(has_saved_records(connection, shift)? || newest_import(connection, shift)?.is_some())
}

pub(super) fn newest_import(
    connection: &Connection,
    shift: Shift,
) -> rusqlite::Result<Option<StoredImport>> {
    connection
        .query_row(
            "SELECT id, file_name, text, source_path, automatic FROM imported_report
             WHERE shift_date = ?1 AND shift_code = ?2 ORDER BY id DESC LIMIT 1",
            params![shift.date().to_string(), shift.code()],
            |row| {
                Ok(StoredImport {
                    id: row.get(0)?,
                    file_name: row.get(1)?,
                    text: row.get(2)?,
                    source: row.get::<_, Option<Vec<u8>>>(3)?.and_then(decode_path),
                    automatic: row.get(4)?,
                })
            },
        )
        .optional()
}

pub(super) fn newest_records(
    connection: &Connection,
    shift: Shift,
) -> Result<Option<ReportRecords>, HistoryError> {
    Ok(newest_import(connection, shift)?
        .and_then(|report| ImportedReport::read_records(&report.file_name, &report.text)))
}

pub(super) fn reports_for_shift(
    connection: &Connection,
    shift: Shift,
) -> Result<Vec<ImportedReport>, HistoryError> {
    let mut statement = connection.prepare(
        "SELECT id, file_name, text FROM imported_report
         WHERE shift_date = ?1 AND shift_code = ?2 ORDER BY id DESC",
    )?;
    let reports = statement.query_map(params![shift.date().to_string(), shift.code()], |row| {
        let file_name: String = row.get(1)?;
        let text: String = row.get(2)?;
        Ok(ImportedReport {
            id: row.get(0)?,
            records: ImportedReport::read_records(&file_name, &text),
            file_name,
            text,
        })
    })?;
    Ok(reports.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(text: &str) -> ReadReport {
        ReadReport {
            shift: Shift::parse("2026-08-15", 2).unwrap(),
            file_name: "202608152.docx".to_owned(),
            text: text.to_owned(),
        }
    }

    fn log() -> (tempfile::TempDir, ShiftLog) {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("history.sqlite3")).unwrap();
        (directory, log)
    }

    /// Each stored import's source and whether FrontDesk imported it.
    fn sources(log: &ShiftLog) -> Vec<(Option<PathBuf>, bool)> {
        let mut statement = log
            .connection
            .prepare("SELECT source_path, automatic FROM imported_report ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| {
                let source: Option<Vec<u8>> = row.get(0)?;
                Ok((source.and_then(decode_path), row.get(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_report_stored_with_other_spacing_is_not_imported_again() {
        let (directory, mut log) = log();
        let path = directory.path().join("202608152.docx");
        let flat = "Time\nDescription of Duties Performed\n09:00\nSample lobby inspection";
        let tabbed = "Time\tDescription of Duties Performed\n09:00\tSample lobby inspection";
        let mut store = |report| {
            log.store_local_report(report, &path, ImportKind::Chosen)
                .unwrap()
        };

        assert!(store(report(flat)));
        assert!(!store(report(tabbed)));
        assert!(store(report("09:00 Sample lobby re-inspection")));
        let mut renamed = report(tabbed);
        renamed.file_name = "202608152.pdf".to_owned();
        assert!(store(renamed));
    }

    #[test]
    fn each_import_records_its_file_and_whether_the_user_chose_it() {
        let (directory, mut log) = log();
        let [found, moved, chosen] =
            ["found", "moved", "chosen"].map(|name| directory.path().join(name));
        let mut store = |source: &Path, kind| {
            log.store_local_report(report("Sample text"), source, kind)
                .unwrap();
            sources(&log)
        };

        assert_eq!(
            store(&found, ImportKind::Found),
            [(Some(found.clone()), true)]
        );
        // Finding the same text elsewhere changes nothing.
        assert_eq!(
            store(&moved, ImportKind::Found),
            [(Some(found.clone()), true)]
        );
        // The user choosing it does.
        assert_eq!(
            store(&chosen, ImportKind::Chosen),
            [(Some(chosen.clone()), false)]
        );
        assert_eq!(
            store(&found, ImportKind::Found),
            [(Some(chosen.clone()), false)]
        );
    }

    #[test]
    fn a_found_report_is_not_stored_for_a_shift_that_has_gained_records() {
        let (directory, mut log) = log();
        let path = directory.path().join("202608152.docx");
        log.add_note(Shift::parse("2026-08-15", 2).unwrap(), "Typed note")
            .unwrap();

        assert!(
            !log.store_local_report(report("Sample text"), &path, ImportKind::Found)
                .unwrap()
        );
        assert!(sources(&log).is_empty());
        assert!(
            log.store_local_report(report("Sample text"), &path, ImportKind::Chosen)
                .unwrap()
        );
    }

    #[test]
    fn a_changed_report_joins_a_shifts_imports_but_not_its_saved_records() {
        let (directory, mut log) = log();
        let path = directory.path().join("202608152.docx");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let store = |log: &mut ShiftLog, text| {
            log.store_local_report(report(text), &path, ImportKind::Changed)
                .unwrap()
        };

        assert!(store(&mut log, "First version"));
        assert!(store(&mut log, "Second version"));
        let newest = newest_import(&log.connection, shift).unwrap().unwrap();
        assert!(newest.automatic);
        assert!(
            log.replace_imported_text(newest.id, &report("Third version"))
                .unwrap()
        );

        log.add_note(shift, "Typed note").unwrap();
        assert!(!store(&mut log, "Fourth version"));
        assert!(
            !log.replace_imported_text(newest.id, &report("Fourth version"))
                .unwrap()
        );
        let texts: Vec<_> = log
            .history_detail(shift)
            .unwrap()
            .imported_reports
            .into_iter()
            .map(|report| report.text)
            .collect();
        assert_eq!(texts, ["Third version", "First version"]);
    }

    #[test]
    fn version_ten_imports_are_kept_and_learn_their_file_when_chosen() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("history.sqlite3");
        let schema = |log: &ShiftLog| -> String {
            log.connection
                .query_row(
                    "SELECT group_concat(sql, ';' ORDER BY name) FROM sqlite_schema",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let log = ShiftLog::open(&database).unwrap();
        let fresh = schema(&log);
        log.connection
            .execute_batch(
                "ALTER TABLE imported_report DROP COLUMN source_path;
                 ALTER TABLE imported_report DROP COLUMN automatic;
                 INSERT INTO imported_report (shift_date, shift_code, file_name, text)
                 VALUES ('2026-08-15', 2, '202608152.docx', 'Sample text');
                 PRAGMA user_version = 10;",
            )
            .unwrap();
        drop(log);

        let mut log = ShiftLog::open(&database).unwrap();
        // A backup is only accepted from a database with this same schema.
        assert_eq!(schema(&log), fresh);
        assert_eq!(sources(&log), [(None, false)]);
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let detail = log.history_detail(shift).unwrap();
        assert_eq!(detail.imported_reports[0].text, "Sample text");

        let source = directory.path().join("202608152.docx");
        assert!(
            !log.store_local_report(report("Sample text"), &source, ImportKind::Chosen)
                .unwrap()
        );
        assert_eq!(sources(&log), [(Some(source), false)]);
    }
}
