use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeDelta, Utc};
use rusqlite::{TransactionBehavior, params};
use serde::Deserialize;
use thiserror::Error;

use crate::{Shift, store::ShiftLog};

/// The number of records held in a parsed legacy import.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ImportCounts {
    pub activities: usize,
    pub notes: usize,
}

/// Result of importing a legacy directory into a shift log.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportOutcome {
    Imported(ImportCounts),
    AlreadyImported,
}

/// Errors raised while reading or importing legacy JSON data.
#[derive(Debug, Error)]
pub enum LegacyError {
    #[error("could not read legacy file {path}: {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not decode legacy file {file}: {source}")]
    Decode {
        file: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("both tasks.json and notes.json are missing from {directory}")]
    NoSourceFiles { directory: PathBuf },
    #[error("invalid legacy entry #{index} in {file}: {reason}")]
    InvalidEntry {
        file: &'static str,
        index: usize,
        reason: &'static str,
    },
    #[error("could not resolve legacy source directory: {0}")]
    SourcePath(#[from] io::Error),
    #[error("could not access the activity database: {0}")]
    Database(#[from] rusqlite::Error),
}

/// A validated, immutable snapshot of the old `tasks.json` and `notes.json`.
///
/// This object is also the preview batch: `counts` and `import_legacy` both use
/// the same records parsed by `read`, so previewing cannot drift from import.
pub struct LegacyImport {
    source: Vec<u8>,
    activities: Vec<LegacyEntry>,
    notes: Vec<LegacyEntry>,
}

#[derive(Clone, Debug)]
struct LegacyEntry {
    occurred_ms: i64,
    submillis_ns: i64,
    message: String,
}

#[derive(Deserialize)]
struct JsonEntry {
    #[serde(rename = "Time")]
    time: DateTime<Utc>,
    #[serde(rename = "Message")]
    message: String,
}

impl LegacyImport {
    /// Read a legacy directory containing `tasks.json`, `notes.json`, or both.
    ///
    /// A missing file contributes no records. JSON `null` is accepted for a
    /// file's top-level array, matching Go's nil-slice representation. At least
    /// one of the two source files must exist.
    pub fn read(directory: &Path) -> Result<Self, LegacyError> {
        let canonical_directory = match directory.canonicalize() {
            Ok(directory) => directory,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                return Err(LegacyError::NoSourceFiles {
                    directory: directory.to_path_buf(),
                });
            }
            Err(source) => return Err(LegacyError::SourcePath(source)),
        };
        let source = canonical_directory.as_os_str().as_encoded_bytes().to_vec();
        let activities = read_file(&canonical_directory, "tasks.json")?;
        let notes = read_file(&canonical_directory, "notes.json")?;

        if activities.is_none() && notes.is_none() {
            return Err(LegacyError::NoSourceFiles {
                directory: directory.to_path_buf(),
            });
        }

        Ok(Self {
            source,
            activities: activities.unwrap_or_default(),
            notes: notes.unwrap_or_default(),
        })
    }

    /// Return the activity and handover-note counts for this parsed batch.
    pub fn counts(&self) -> ImportCounts {
        ImportCounts {
            activities: self.activities.len(),
            notes: self.notes.len(),
        }
    }
}

impl ShiftLog {
    /// Import a parsed legacy batch atomically and only once per source path.
    ///
    /// The immediate transaction serializes concurrent import attempts. The
    /// canonical native source path is bound to the parsed batch by `read`, so
    /// later working-directory or symlink changes cannot change its receipt key.
    pub fn import_legacy(
        &mut self,
        shift: Shift,
        import: &LegacyImport,
    ) -> Result<ImportOutcome, LegacyError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let already_imported: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM legacy_import WHERE source = ?1)",
            params![import.source.as_slice()],
            |row| row.get(0),
        )?;
        if already_imported {
            transaction.commit()?;
            return Ok(ImportOutcome::AlreadyImported);
        }

        let counts = import.counts();
        if counts == ImportCounts::default() {
            transaction.commit()?;
            return Ok(ImportOutcome::Imported(counts));
        }

        let shift_date = shift.date().to_string();
        for activity in &import.activities {
            transaction.execute(
                "INSERT INTO activity
                    (shift_date, shift_code, occurred_ms, submillis_ns, message)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    shift_date,
                    shift.code(),
                    activity.occurred_ms,
                    activity.submillis_ns,
                    activity.message,
                ],
            )?;
        }

        // Insert in source order. The handover-note reader uses row id order,
        // preserving the sequence from notes.json even if timestamps differ.
        for note in &import.notes {
            transaction.execute(
                "INSERT INTO handover_note
                    (shift_date, shift_code, occurred_ms, submillis_ns, message)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    shift_date,
                    shift.code(),
                    note.occurred_ms,
                    note.submillis_ns,
                    note.message,
                ],
            )?;
        }

        transaction.execute(
            "INSERT INTO legacy_import (source) VALUES (?1)",
            params![import.source.as_slice()],
        )?;
        transaction.commit()?;

        Ok(ImportOutcome::Imported(counts))
    }
}

fn read_file(
    directory: &Path,
    file: &'static str,
) -> Result<Option<Vec<LegacyEntry>>, LegacyError> {
    let path = directory.join(file);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(LegacyError::ReadFile { path, source }),
    };

    let parsed: Option<Vec<JsonEntry>> =
        serde_json::from_slice(&data).map_err(|source| LegacyError::Decode { file, source })?;
    let mut entries = Vec::with_capacity(parsed.as_ref().map_or(0, Vec::len));
    for (index, entry) in parsed.unwrap_or_default().into_iter().enumerate() {
        if entry.message.trim().is_empty() {
            return Err(LegacyError::InvalidEntry {
                file,
                index: index + 1,
                reason: "message is blank",
            });
        }

        let (occurred_ms, submillis_ns) =
            timestamp_parts(entry.time).ok_or(LegacyError::InvalidEntry {
                file,
                index: index + 1,
                reason: "timestamp cannot be represented by the activity database",
            })?;
        entries.push(LegacyEntry {
            occurred_ms,
            submillis_ns,
            message: entry.message,
        });
    }
    Ok(Some(entries))
}

fn timestamp_parts(time: DateTime<Utc>) -> Option<(i64, i64)> {
    let (occurred_ms, fraction) = crate::store::encode_timestamp(time).ok()?;
    let submillis_ns = i64::from(fraction);
    let base = DateTime::from_timestamp_millis(occurred_ms)?;
    let reconstructed = base.checked_add_signed(TimeDelta::nanoseconds(submillis_ns))?;
    (reconstructed == time).then_some((occurred_ms, submillis_ns))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    fn write_json(directory: &Path, file: &str, data: &str) -> Vec<u8> {
        let bytes = data.as_bytes().to_vec();
        fs::write(directory.join(file), &bytes).unwrap();
        bytes
    }

    #[test]
    fn reads_go_entry_fields_and_allows_one_missing_file() {
        let directory = tempdir().unwrap();
        write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00.123456789Z","Message":"  Checked lobby  "}]"#,
        );

        let import = LegacyImport::read(directory.path()).unwrap();
        assert_eq!(
            import.counts(),
            ImportCounts {
                activities: 1,
                notes: 0,
            }
        );
        let expected: DateTime<Utc> = "2026-08-15T14:00:00.123456789Z".parse().unwrap();
        assert_eq!(
            import.activities[0].occurred_ms,
            expected.timestamp_millis()
        );
        assert_eq!(import.activities[0].submillis_ns, 456_789);
        assert_eq!(import.activities[0].message, "  Checked lobby  ");
    }

    #[test]
    fn allows_null_arrays_and_errors_when_both_files_are_missing() {
        let directory = tempdir().unwrap();
        write_json(directory.path(), "notes.json", "null");
        let import = LegacyImport::read(directory.path()).unwrap();
        assert_eq!(import.counts(), ImportCounts::default());

        let empty = tempdir().unwrap();
        assert!(matches!(
            LegacyImport::read(empty.path()),
            Err(LegacyError::NoSourceFiles { .. })
        ));
    }

    #[test]
    fn malformed_blank_and_unrepresentable_entries_fail_before_import() {
        let directory = tempdir().unwrap();
        write_json(directory.path(), "tasks.json", "[{\"Time\":");
        assert!(matches!(
            LegacyImport::read(directory.path()),
            Err(LegacyError::Decode { .. })
        ));

        write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00Z","Message":"  "}]"#,
        );
        assert!(matches!(
            LegacyImport::read(directory.path()),
            Err(LegacyError::InvalidEntry { .. })
        ));

        let leap = DateTime::from_timestamp(1_483_228_799, 1_000_000_000).unwrap();
        assert!(timestamp_parts(leap).is_none());

        write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2016-12-31T23:59:60Z","Message":"leap second"}]"#,
        );
        assert!(LegacyImport::read(directory.path()).is_err());
    }

    #[test]
    fn imports_once_atomically_and_preserves_source_and_note_order() {
        let directory = tempdir().unwrap();
        let task_bytes = write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00.123456789Z","Message":"activity"}]"#,
        );
        let note_bytes = write_json(
            directory.path(),
            "notes.json",
            r#"[
                {"Time":"2026-08-15T14:20:00Z","Message":"First note"},
                {"Time":"2026-08-15T14:10:00Z","Message":"Second note"}
            ]"#,
        );
        let import = LegacyImport::read(directory.path()).unwrap();
        let database = tempdir().unwrap();
        let mut log = ShiftLog::open(database.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());

        assert_eq!(
            log.import_legacy(shift, &import).unwrap(),
            ImportOutcome::Imported(ImportCounts {
                activities: 1,
                notes: 2,
            })
        );

        let imported_activity: (i64, i64, String) = log
            .connection
            .query_row(
                "SELECT occurred_ms, submillis_ns, message FROM activity",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        let expected: DateTime<Utc> = "2026-08-15T14:00:00.123456789Z".parse().unwrap();
        assert_eq!(imported_activity.0, expected.timestamp_millis());
        assert_eq!(imported_activity.1, 456_789);
        assert_eq!(imported_activity.2, "activity");

        let mut note_statement = log
            .connection
            .prepare("SELECT message FROM handover_note ORDER BY id")
            .unwrap();
        let notes = note_statement
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        drop(note_statement);
        assert_eq!(notes, ["First note", "Second note"]);

        assert_eq!(
            log.import_legacy(shift, &import).unwrap(),
            ImportOutcome::AlreadyImported
        );
        let activity_count: i64 = log
            .connection
            .query_row("SELECT count(*) FROM activity", [], |row| row.get(0))
            .unwrap();
        let note_count: i64 = log
            .connection
            .query_row("SELECT count(*) FROM handover_note", [], |row| row.get(0))
            .unwrap();
        assert_eq!(activity_count, 1);
        assert_eq!(note_count, 2);

        assert_eq!(
            fs::read(directory.path().join("tasks.json")).unwrap(),
            task_bytes
        );
        assert_eq!(
            fs::read(directory.path().join("notes.json")).unwrap(),
            note_bytes
        );
    }

    #[test]
    fn transaction_rolls_back_both_kinds_if_any_insert_fails() {
        let directory = tempdir().unwrap();
        write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00Z","Message":"activity"}]"#,
        );
        write_json(
            directory.path(),
            "notes.json",
            r#"[{"Time":"2026-08-15T14:10:00Z","Message":"note"}]"#,
        );
        let import = LegacyImport::read(directory.path()).unwrap();
        let database = tempdir().unwrap();
        let mut log = ShiftLog::open(database.path().join("frontdesk.sqlite3")).unwrap();
        // Force note insertion to fail after the activity insert has run.
        log.connection
            .execute_batch(
                "CREATE TRIGGER fail_note_insert BEFORE INSERT ON handover_note
                 BEGIN SELECT RAISE(FAIL, 'forced failure'); END;",
            )
            .unwrap();
        let shift = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());
        assert!(log.import_legacy(shift, &import).is_err());

        let activity_count: i64 = log
            .connection
            .query_row("SELECT count(*) FROM activity", [], |row| row.get(0))
            .unwrap();
        let receipt_count: i64 = log
            .connection
            .query_row("SELECT count(*) FROM legacy_import", [], |row| row.get(0))
            .unwrap();
        assert_eq!(activity_count, 0);
        assert_eq!(receipt_count, 0);
    }

    #[test]
    fn empty_import_does_not_claim_the_source_directory() {
        let directory = tempdir().unwrap();
        write_json(directory.path(), "tasks.json", "[]");
        let empty_import = LegacyImport::read(directory.path()).unwrap();
        let database = tempdir().unwrap();
        let mut log = ShiftLog::open(database.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());

        assert_eq!(
            log.import_legacy(shift, &empty_import).unwrap(),
            ImportOutcome::Imported(ImportCounts::default())
        );
        let receipt_count: i64 = log
            .connection
            .query_row("SELECT count(*) FROM legacy_import", [], |row| row.get(0))
            .unwrap();
        assert_eq!(receipt_count, 0);

        write_json(
            directory.path(),
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00Z","Message":"later activity"}]"#,
        );
        let populated_import = LegacyImport::read(directory.path()).unwrap();
        assert_eq!(
            log.import_legacy(shift, &populated_import).unwrap(),
            ImportOutcome::Imported(ImportCounts {
                activities: 1,
                notes: 0,
            })
        );
    }

    #[test]
    fn parsed_snapshot_keeps_its_canonical_source_key() {
        let container = tempdir().unwrap();
        let original = container.path().join("legacy");
        let moved = container.path().join("moved");
        fs::create_dir(&original).unwrap();
        write_json(
            &original,
            "tasks.json",
            r#"[{"Time":"2026-08-15T14:00:00Z","Message":"activity"}]"#,
        );
        let import = LegacyImport::read(&original).unwrap();
        fs::rename(&original, &moved).unwrap();

        let database = tempdir().unwrap();
        let mut log = ShiftLog::open(database.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());
        assert!(matches!(
            log.import_legacy(shift, &import).unwrap(),
            ImportOutcome::Imported(ImportCounts {
                activities: 1,
                notes: 0
            })
        ));
    }
}
