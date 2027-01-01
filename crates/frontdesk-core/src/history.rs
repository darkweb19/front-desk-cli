//! Shift history from saved log records, publication jobs, and imported reports.

mod details;
mod imported;
mod lookup;
pub mod records;
mod week_import;
mod weeks;
pub use details::ShiftDetails;
pub(crate) use imported::MAX_IMPORTS_PER_SHIFT;
pub use imported::{ImportedReport, ReportImport};
pub use lookup::ShiftReportLookup;
pub use records::{ReportActivity, ReportRecords};
pub use week_import::WeekReports;
pub use weeks::{HistoryMonth, HistoryWeek, MonthWeek, WeekSpan};

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use thiserror::Error;

use crate::publication::{JobStatus, PublicationStage};
use crate::publisher::ReportName;
use crate::{Activity, Error, Note, Shift, ShiftError, ShiftLog};

const MAX_PAGE_SIZE: usize = 100;

/// Which publication states qualify a shift for history search.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PublicationFilter {
    /// Include shifts regardless of their publication jobs.
    #[default]
    Any,
    /// Include shifts with no publication jobs.
    NoJobs,
    /// Include shifts with at least one job at stage 0 or 1.
    Pending,
    /// Include shifts with at least one job at stage 2 or 3.
    Published,
}

/// Parsed history filters. Date and shift-code values are validated once so
/// callers can reuse the query across multiple pages.
#[derive(Clone, Debug, Default)]
pub struct HistoryQuery {
    text: Option<String>,
    from: Option<NaiveDate>,
    through: Option<NaiveDate>,
    shift_code: Option<u8>,
    publication: PublicationFilter,
}

impl HistoryQuery {
    /// Parse optional filters. Date fields must be canonical `YYYY-MM-DD`
    /// strings and a shift code must be one ASCII digit from 0 through 9.
    pub fn parse(
        text: &str,
        from: &str,
        through: &str,
        shift_code: &str,
        publication: PublicationFilter,
    ) -> Result<Self, HistoryError> {
        let from = parse_date(from, HistoryError::InvalidFromDate)?;
        let through = parse_date(through, HistoryError::InvalidThroughDate)?;
        if matches!((from, through), (Some(start), Some(end)) if start > end) {
            return Err(HistoryError::InvalidDateRange);
        }

        let shift_code = if shift_code.trim().is_empty() {
            None
        } else if shift_code.len() == 1 && shift_code.as_bytes()[0].is_ascii_digit() {
            Some(shift_code.as_bytes()[0] - b'0')
        } else {
            return Err(HistoryError::InvalidShiftCode);
        };

        Ok(Self {
            text: (!text.trim().is_empty()).then(|| text.to_owned()),
            from,
            through,
            shift_code,
            publication,
        })
    }
}

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("use a start date in YYYY-MM-DD format")]
    InvalidFromDate,
    #[error("use an end date in YYYY-MM-DD format")]
    InvalidThroughDate,
    #[error("the start date must be on or before the end date")]
    InvalidDateRange,
    #[error("the shift code must be one digit from 0 to 9")]
    InvalidShiftCode,
    #[error("use a date in YYYY-MM-DD format")]
    InvalidWeekDate,
    #[error("use a month in YYYY-MM format")]
    InvalidMonth,
    #[error("page size must be greater than zero")]
    InvalidPageSize,
    #[error("invalid publication stage {0} in the history database")]
    InvalidPublicationStage(i64),
    #[error("This shift already has 20 imported reports.")]
    ImportLimit,
    #[error(transparent)]
    Import(#[from] crate::local_reports::LocalReportError),
    #[error(transparent)]
    Publication(#[from] crate::publication::PublicationError),
    #[error("invalid count in the history database")]
    InvalidCount,
    #[error(transparent)]
    Store(#[from] Error),
    #[error("could not read history: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("invalid stored shift in history: {0}")]
    InvalidStoredShift(#[from] ShiftError),
}

/// One shift's stored history counts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryRow {
    pub shift: Shift,
    pub activity_count: usize,
    pub note_count: usize,
    pub publication_count: usize,
    pub published_count: usize,
    pub imported_count: usize,
    /// What the newest imported report holds, for a shift with imports and no
    /// saved activities or notes of its own. Zero otherwise.
    pub report_activity_count: usize,
    pub report_note_count: usize,
}

/// A bounded page of matching shifts, ordered newest report date first and
/// then by ascending shift code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryPage {
    pub rows: Vec<HistoryRow>,
    pub has_more: bool,
}

/// All stored records for one shift, read from a single SQLite snapshot.
pub struct HistoryDetail {
    pub activities: Vec<Activity>,
    pub notes: Vec<Note>,
    pub publications: Vec<JobStatus>,
    pub imported_reports: Vec<ImportedReport>,
}

#[derive(Default)]
struct ShiftSummary {
    activity_count: usize,
    note_count: usize,
    publication_count: usize,
    published_count: usize,
    imported_count: usize,
    text_matches: bool,
}

impl ShiftLog {
    /// Find shifts with stored activities, notes, publications, or imported reports.
    /// The returned page never exceeds 100 rows, even if a larger page size is
    /// requested. A zero page size is invalid.
    pub fn search_history(
        &self,
        query: &HistoryQuery,
        offset: usize,
        page_size: usize,
    ) -> Result<HistoryPage, HistoryError> {
        if page_size == 0 {
            return Err(HistoryError::InvalidPageSize);
        }
        let page_size = page_size.min(MAX_PAGE_SIZE);
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Deferred)?;
        let summaries = gather_summaries(&transaction, query)?;

        let mut matching: Vec<HistoryRow> = summaries
            .into_iter()
            .filter_map(|((date, code), summary)| {
                let shift = Shift::parse(&date.to_string(), code).ok()?;
                query_matches_shift(query, shift)
                    .then_some(summary)
                    .filter(|summary| {
                        query.publication == PublicationFilter::Any
                            || match query.publication {
                                PublicationFilter::Any => true,
                                PublicationFilter::NoJobs => summary.publication_count == 0,
                                PublicationFilter::Pending => {
                                    summary.publication_count > summary.published_count
                                }
                                PublicationFilter::Published => summary.published_count > 0,
                            }
                    })
                    .filter(|summary| query.text.is_none() || summary.text_matches)
                    .map(|summary| summary_row(shift, &summary))
            })
            .collect();
        sort_rows(&mut matching);

        let has_more = matching.len().saturating_sub(offset) > page_size;
        let mut page_rows: Vec<HistoryRow> =
            matching.into_iter().skip(offset).take(page_size).collect();
        fill_report_counts(&transaction, &mut page_rows)?;
        transaction.commit()?;
        Ok(HistoryPage {
            rows: page_rows,
            has_more,
        })
    }

    /// Read the records and imported text for one shift from a single database snapshot.
    pub fn history_detail(&self, shift: Shift) -> Result<HistoryDetail, HistoryError> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Deferred)?;
        let activities = self.activities(shift)?;
        let notes = self.notes(shift)?;
        let mut statement = transaction
            .prepare("SELECT id, file_name, stage FROM publication_job ORDER BY id DESC")?;
        let mut rows = statement.query([])?;
        let mut publications = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row.get::<_, i64>(0)?;
            let file_name = row.get::<_, String>(1)?;
            let stage_value = row.get::<_, i64>(2)?;
            let Some(name) = ReportName::parse(Path::new(&file_name)) else {
                continue;
            };
            if name.date() != shift.date() || name.shift_code() != shift.code() {
                continue;
            }
            let stage = PublicationStage::try_from(stage_value)
                .map_err(|_| HistoryError::InvalidPublicationStage(stage_value))?;
            publications.push(JobStatus {
                id,
                file_name,
                stage,
            });
        }
        drop(rows);
        drop(statement);
        let imported_reports = imported::reports_for_shift(&transaction, shift)?;
        transaction.commit()?;
        Ok(HistoryDetail {
            activities,
            notes,
            publications,
            imported_reports,
        })
    }
}

/// Every shift with saved records that passes the query's date and code
/// filters, keyed by report date and code. This is what History calls a shift.
/// The text and publication filters are left to the caller.
fn gather_summaries(
    connection: &Connection,
    query: &HistoryQuery,
) -> Result<BTreeMap<(NaiveDate, u8), ShiftSummary>, HistoryError> {
    let mut summaries = BTreeMap::<(NaiveDate, u8), ShiftSummary>::new();
    let pattern = query.text.as_deref().map(like_literal_pattern);

    for source in [
        HistoryContent::Activity,
        HistoryContent::Note,
        HistoryContent::Import,
    ] {
        read_content_counts(
            connection,
            source,
            pattern.as_deref(),
            query,
            &mut summaries,
        )?;
    }

    let mut jobs =
        connection.prepare("SELECT file_name, stage FROM publication_job ORDER BY id DESC")?;
    let mut rows = jobs.query([])?;
    while let Some(row) = rows.next()? {
        let file_name = row.get::<_, String>(0)?;
        let stage_value = row.get::<_, i64>(1)?;
        let Some(name) = ReportName::parse(Path::new(&file_name)) else {
            // Old queues can contain unrelated or incomplete filenames.
            // Only names accepted by the shared legacy parser identify a
            // report shift.
            continue;
        };
        let shift = Shift::parse(&name.date().to_string(), name.shift_code())?;
        if !query_matches_shift(query, shift) {
            continue;
        }
        let stage = PublicationStage::try_from(stage_value)
            .map_err(|_| HistoryError::InvalidPublicationStage(stage_value))?;
        let summary = summaries.entry((shift.date(), shift.code())).or_default();
        summary.publication_count += 1;
        if stage as i64 >= PublicationStage::ArchivePending as i64 {
            summary.published_count += 1;
        }
        if query.text.as_deref().is_none_or(|text| {
            contains_case_insensitive(&file_name, text)
                || contains_case_insensitive(&shift.date().to_string(), text)
                || contains_case_insensitive(&shift.date().format("%Y%m%d").to_string(), text)
        }) {
            summary.text_matches = true;
        }
    }
    Ok(summaries)
}

fn summary_row(shift: Shift, summary: &ShiftSummary) -> HistoryRow {
    HistoryRow {
        shift,
        activity_count: summary.activity_count,
        note_count: summary.note_count,
        publication_count: summary.publication_count,
        published_count: summary.published_count,
        imported_count: summary.imported_count,
        report_activity_count: 0,
        report_note_count: 0,
    }
}

/// Newest report date first, then ascending shift code.
fn sort_rows(rows: &mut [HistoryRow]) {
    rows.sort_by(|left, right| {
        right
            .shift
            .date()
            .cmp(&left.shift.date())
            .then_with(|| left.shift.code().cmp(&right.shift.code()))
    });
}

/// Parsing imported text is costly, so call this only with the rows to be shown.
fn fill_report_counts(
    connection: &Connection,
    rows: &mut [HistoryRow],
) -> Result<(), HistoryError> {
    for row in rows {
        if row.imported_count > 0
            && row.activity_count == 0
            && row.note_count == 0
            && let Some(records) = imported::newest_records(connection, row.shift)?
        {
            row.report_activity_count = records.activities.len();
            row.report_note_count = records.notes.len();
        }
    }
    Ok(())
}

fn parse_date(value: &str, error: HistoryError) -> Result<Option<NaiveDate>, HistoryError> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let shift = Shift::parse(value, 0).map_err(|_| error)?;
    Ok(Some(shift.date()))
}

fn query_matches_shift(query: &HistoryQuery, shift: Shift) -> bool {
    query.from.is_none_or(|date| shift.date() >= date)
        && query.through.is_none_or(|date| shift.date() <= date)
        && query.shift_code.is_none_or(|code| shift.code() == code)
}

enum HistoryContent {
    Activity,
    Note,
    Import,
}

fn read_content_counts(
    connection: &Connection,
    source: HistoryContent,
    pattern: Option<&str>,
    query: &HistoryQuery,
    summaries: &mut BTreeMap<(NaiveDate, u8), ShiftSummary>,
) -> Result<(), HistoryError> {
    let (table, content) = match source {
        HistoryContent::Activity => ("activity", "message"),
        HistoryContent::Note => ("handover_note", "message"),
        HistoryContent::Import => ("imported_report", "(file_name || char(10) || text)"),
    };
    let sql = format!(
        "SELECT shift_date, shift_code, COUNT(*),
                MAX(CASE WHEN ?1 IS NULL OR {content} COLLATE NOCASE LIKE ?1 ESCAPE '\\'
                         THEN 1 ELSE 0 END)
         FROM {table}
         WHERE (?2 IS NULL OR shift_date >= ?2)
           AND (?3 IS NULL OR shift_date <= ?3)
           AND (?4 IS NULL OR shift_code = ?4)
         GROUP BY shift_date, shift_code"
    );
    let from = query.from.map(|date| date.to_string());
    let through = query.through.map(|date| date.to_string());
    let mut statement = connection.prepare(&sql)?;
    let mut rows = statement.query(params![pattern, from, through, query.shift_code])?;
    while let Some(row) = rows.next()? {
        let date = row.get::<_, String>(0)?;
        let code = row.get::<_, u8>(1)?;
        let shift = Shift::parse(&date, code)?;
        let count =
            usize::try_from(row.get::<_, i64>(2)?).map_err(|_| HistoryError::InvalidCount)?;
        let text_matches = row.get::<_, i64>(3)? != 0;
        let summary = summaries.entry((shift.date(), shift.code())).or_default();
        match source {
            HistoryContent::Activity => summary.activity_count = count,
            HistoryContent::Note => summary.note_count = count,
            HistoryContent::Import => summary.imported_count = count,
        }
        summary.text_matches |= text_matches;
    }
    Ok(())
}

fn like_literal_pattern(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 2);
    escaped.push('%');
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped.push('%');
    escaped
}

fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn log() -> (tempfile::TempDir, ShiftLog) {
        let directory = tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("history.sqlite3")).unwrap();
        (directory, log)
    }

    fn add_job(log: &ShiftLog, file_name: &str, stage: i64) {
        log.connection
            .execute(
                "INSERT INTO publication_job
                 (file_name, spool_name, report_root, archive_root, stage)
                 VALUES (?1, ?2, X'', X'', ?3)",
                params![file_name, format!("job-{file_name}"), stage],
            )
            .unwrap();
    }

    #[test]
    fn parses_strict_optional_filters_and_inclusive_date_range() {
        let query = HistoryQuery::parse(
            " lobby ",
            "2026-08-15",
            "2026-08-16",
            "0",
            PublicationFilter::Pending,
        )
        .unwrap();
        assert_eq!(query.text.as_deref(), Some(" lobby "));
        assert_eq!(query.from.unwrap().to_string(), "2026-08-15");
        assert_eq!(query.through.unwrap().to_string(), "2026-08-16");
        assert_eq!(query.shift_code, Some(0));

        assert!(HistoryQuery::parse("", "", "", "", PublicationFilter::Any).is_ok());
        assert!(matches!(
            HistoryQuery::parse("", "2026-8-15", "", "", PublicationFilter::Any),
            Err(HistoryError::InvalidFromDate)
        ));
        assert!(matches!(
            HistoryQuery::parse("", "2026-08-17", "2026-08-16", "", PublicationFilter::Any),
            Err(HistoryError::InvalidDateRange)
        ));
        for code in ["10", "A", "٢", " 2 "] {
            assert!(matches!(
                HistoryQuery::parse("", "", "", code, PublicationFilter::Any),
                Err(HistoryError::InvalidShiftCode)
            ));
        }
    }

    #[test]
    fn search_includes_legacy_publication_only_and_notes_only_shifts() {
        let (_directory, log) = log();
        let activity_shift = Shift::parse("2026-08-15", 2).unwrap();
        let note_shift = Shift::parse("2026-08-16", 4).unwrap();
        log.record(activity_shift, "Checked lobby").unwrap();
        log.add_note(note_shift, "Handover details").unwrap();
        add_job(
            &log,
            "202608173.DOC",
            PublicationStage::ArchivePending as i64,
        );
        // Malformed and Office lock names do not identify history shifts.
        add_job(&log, "202613183.docx", PublicationStage::Complete as i64);
        add_job(&log, "~$202608184.docx", PublicationStage::Queued as i64);
        // A configured shift with no stored rows is not returned.
        log.set_active_shift(Some(Shift::parse("2026-08-18", 5).unwrap()))
            .unwrap();

        let page = log
            .search_history(
                &HistoryQuery::parse("", "", "", "", PublicationFilter::Any).unwrap(),
                0,
                10,
            )
            .unwrap();
        assert_eq!(page.rows.len(), 3);
        assert!(page.rows.iter().any(|row| {
            row.shift == Shift::parse("2026-08-17", 3).unwrap()
                && row.publication_count == 1
                && row.published_count == 1
        }));
        assert!(page.rows.iter().any(|row| {
            row.shift == note_shift && row.note_count == 1 && row.activity_count == 0
        }));
        assert!(
            !page
                .rows
                .iter()
                .any(|row| row.shift == Shift::parse("2026-08-18", 5).unwrap())
        );
    }

    #[test]
    fn publication_filters_overlap_archive_pending_with_published() {
        let (_directory, log) = log();
        let mixed = Shift::parse("2026-08-15", 2).unwrap();
        let pending_only = Shift::parse("2026-08-15", 3).unwrap();
        let published_only = Shift::parse("2026-08-15", 4).unwrap();
        log.add_note(mixed, "mixed").unwrap();
        log.add_note(pending_only, "pending").unwrap();
        log.add_note(published_only, "published").unwrap();
        add_job(&log, "202608152.docx", PublicationStage::Queued as i64);
        add_job(
            &log,
            "202608152.doc",
            PublicationStage::ArchivePending as i64,
        );
        add_job(&log, "202608153.docx", PublicationStage::PdfReady as i64);
        add_job(&log, "202608154.docx", PublicationStage::Complete as i64);

        let search = |filter| {
            log.search_history(&HistoryQuery::parse("", "", "", "", filter).unwrap(), 0, 10)
                .unwrap()
                .rows
        };
        let shifts = |rows: Vec<HistoryRow>| {
            rows.into_iter()
                .map(|row| row.shift.code())
                .collect::<Vec<_>>()
        };
        assert_eq!(shifts(search(PublicationFilter::Pending)), vec![2, 3]);
        assert_eq!(shifts(search(PublicationFilter::Published)), vec![2, 4]);
        assert!(search(PublicationFilter::NoJobs).is_empty());
    }

    #[test]
    fn literal_case_insensitive_search_matches_activity_notes_and_report_names() {
        let (_directory, log) = log();
        let activity_shift = Shift::parse("2026-08-15", 2).unwrap();
        let note_shift = Shift::parse("2026-08-16", 2).unwrap();
        let publication_shift = Shift::parse("2026-08-17", 2).unwrap();
        log.record(activity_shift, "Use 100%_safe\\path").unwrap();
        log.add_note(note_shift, "Called the FRONT DESK").unwrap();
        add_job(&log, "202608172.docx", PublicationStage::Complete as i64);

        let search = |text| {
            log.search_history(
                &HistoryQuery::parse(text, "", "", "", PublicationFilter::Any).unwrap(),
                0,
                10,
            )
            .unwrap()
            .rows
        };
        assert_eq!(search("100%_SAFE\\path").len(), 1);
        assert!(search("100xxsafe").is_empty());
        assert_eq!(search("front desk")[0].shift, note_shift);
        assert_eq!(search("20260817")[0].shift, publication_shift);
    }

    #[test]
    fn inclusive_filters_and_deterministic_paging_use_newest_dates_then_codes() {
        let (_directory, log) = log();
        let shifts = [
            Shift::parse("2026-08-15", 9).unwrap(),
            Shift::parse("2026-08-16", 2).unwrap(),
            Shift::parse("2026-08-16", 0).unwrap(),
            Shift::parse("2026-08-17", 4).unwrap(),
        ];
        for shift in shifts {
            log.add_note(shift, "saved").unwrap();
        }
        let query = HistoryQuery::parse("", "2026-08-16", "2026-08-17", "", PublicationFilter::Any)
            .unwrap();
        let first = log.search_history(&query, 0, 2).unwrap();
        assert_eq!(
            first
                .rows
                .iter()
                .map(|row| row.shift.code())
                .collect::<Vec<_>>(),
            vec![4, 0]
        );
        assert!(first.has_more);
        let second = log.search_history(&query, 2, 2).unwrap();
        assert_eq!(
            second
                .rows
                .iter()
                .map(|row| row.shift.code())
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert!(!second.has_more);
        assert!(log.search_history(&query, 50, 2).unwrap().rows.is_empty());
        assert!(matches!(
            log.search_history(&query, 0, 0),
            Err(HistoryError::InvalidPageSize)
        ));
    }

    #[test]
    fn history_detail_reads_existing_records_and_publications_without_opening_files() {
        let (_directory, log) = log();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        log.record(shift, "Previous saved activity").unwrap();
        log.add_note(shift, "Previous handover").unwrap();
        add_job(&log, "202608152.docx", PublicationStage::Complete as i64);

        let detail = log.history_detail(shift).unwrap();
        assert_eq!(detail.activities[0].message, "Previous saved activity");
        assert_eq!(detail.notes[0].message, "Previous handover");
        assert_eq!(detail.publications.len(), 1);
        assert_eq!(detail.publications[0].stage, PublicationStage::Complete);
        assert_eq!(detail.publications[0].file_name, "202608152.docx");
    }

    #[test]
    fn legacy_date_filter_and_code_exclude_outside_publication_jobs() {
        let (_directory, log) = log();
        add_job(&log, "202608152.doc", PublicationStage::Queued as i64);
        add_job(&log, "202608163.docx", PublicationStage::Complete as i64);
        let query =
            HistoryQuery::parse("", "2026-08-15", "2026-08-15", "2", PublicationFilter::Any)
                .unwrap();
        let rows = log.search_history(&query, 0, 10).unwrap().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].shift, Shift::parse("2026-08-15", 2).unwrap());
    }

    #[test]
    fn literal_like_pattern_escapes_sql_wildcards_and_backslash() {
        assert_eq!(like_literal_pattern("a%_\\b"), "%a\\%\\_\\\\b%");
    }

    #[test]
    fn current_database_schema_version_is_readable() {
        let (_directory, log) = log();
        let version: i64 = log
            .connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, crate::schema::CURRENT_VERSION);
    }
}
