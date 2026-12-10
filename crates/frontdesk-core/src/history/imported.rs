use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};

use crate::local_reports::{ReadReport, read_report};
use crate::{Shift, ShiftLog};

use super::HistoryError;

pub(crate) const MAX_IMPORTS_PER_SHIFT: usize = 20;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedReport {
    pub id: i64,
    pub file_name: String,
    pub text: String,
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
        let (count, duplicate): (usize, bool) = tx.query_row(
            "SELECT COUNT(*), COALESCE(MAX(file_name = ?3 COLLATE NOCASE AND text = ?4), 0)
             FROM imported_report WHERE shift_date = ?1 AND shift_code = ?2",
            params![date, code, report.file_name, report.text],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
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

pub(super) fn reports_for_shift(
    connection: &Connection,
    shift: Shift,
) -> Result<Vec<ImportedReport>, HistoryError> {
    let mut statement = connection.prepare(
        "SELECT id, file_name, text FROM imported_report
         WHERE shift_date = ?1 AND shift_code = ?2 ORDER BY id DESC",
    )?;
    let reports = statement.query_map(params![shift.date().to_string(), shift.code()], |row| {
        Ok(ImportedReport {
            id: row.get(0)?,
            file_name: row.get(1)?,
            text: row.get(2)?,
        })
    })?;
    Ok(reports.collect::<Result<_, _>>()?)
}
