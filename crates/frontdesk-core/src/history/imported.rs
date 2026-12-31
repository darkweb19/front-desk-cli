use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::local_reports::{ReadReport, read_report};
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

impl ShiftLog {
    /// Extract a local report and keep its text as a separate History record.
    pub fn import_local_report(&mut self, path: &Path) -> Result<ReportImport, HistoryError> {
        self.store_local_report(read_report(path)?)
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

    pub(super) fn store_local_report(
        &mut self,
        report: ReadReport,
    ) -> Result<ReportImport, HistoryError> {
        let date = report.shift.date().to_string();
        let code = report.shift.code();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (count, duplicate) = {
            let mut statement = tx.prepare(
                "SELECT text, file_name = ?3 COLLATE NOCASE
                 FROM imported_report WHERE shift_date = ?1 AND shift_code = ?2",
            )?;
            let mut rows = statement.query(params![date, code, report.file_name])?;
            let (mut count, mut duplicate) = (0, false);
            while let Some(row) = rows.next()? {
                count += 1;
                // Spacing depends on how the app version that stored the text
                // laid out tables, so it does not make a report different.
                duplicate |= row.get::<_, bool>(1)?
                    && row
                        .get::<_, String>(0)?
                        .split_whitespace()
                        .eq(report.text.split_whitespace());
            }
            (count, duplicate)
        };
        if !duplicate {
            if count >= MAX_IMPORTS_PER_SHIFT {
                return Err(HistoryError::ImportLimit);
            }
            tx.execute(
                "INSERT INTO imported_report (shift_date, shift_code, file_name, text)
                 VALUES (?1, ?2, ?3, ?4)",
                params![date, code, report.file_name, report.text],
            )?;
        }
        tx.commit()?;
        Ok(ReportImport {
            shift: report.shift,
            imported: !duplicate,
        })
    }
}

pub(super) fn newest_records(
    connection: &Connection,
    shift: Shift,
) -> Result<Option<ReportRecords>, HistoryError> {
    let report = connection
        .query_row(
            "SELECT file_name, text FROM imported_report
             WHERE shift_date = ?1 AND shift_code = ?2 ORDER BY id DESC LIMIT 1",
            params![shift.date().to_string(), shift.code()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    Ok(report.and_then(|(file_name, text)| ImportedReport::read_records(&file_name, &text)))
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

    #[test]
    fn a_report_stored_with_other_spacing_is_not_imported_again() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("history.sqlite3")).unwrap();
        let flat = "Time\nDescription of Duties Performed\n09:00\nSample lobby inspection";
        let tabbed = "Time\tDescription of Duties Performed\n09:00\tSample lobby inspection";

        assert!(log.store_local_report(report(flat)).unwrap().imported);
        assert!(!log.store_local_report(report(tabbed)).unwrap().imported);
        assert!(
            log.store_local_report(report("09:00 Sample lobby re-inspection"))
                .unwrap()
                .imported
        );
        let mut renamed = report(tabbed);
        renamed.file_name = "202608152.pdf".to_owned();
        assert!(log.store_local_report(renamed).unwrap().imported);
    }
}
