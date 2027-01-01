use std::collections::HashMap;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::Error;

pub(crate) const CURRENT_VERSION: i64 = 11;

pub(super) fn migrate(connection: &mut Connection) -> Result<(), Error> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    match version {
        0 | 1 => {
            if version == 1 {
                transaction.execute_batch(
                    "DROP INDEX activity_timeline;
                     ALTER TABLE activity RENAME TO activity_v1;",
                )?;
            }
            transaction.execute_batch(SCHEMA)?;
            if version == 1 {
                transaction.execute_batch(
                    "INSERT INTO activity (id, shift_date, shift_code, occurred_ms, message)
                     SELECT id, shift_date, shift_code, occurred_ms, message FROM activity_v1;
                     DROP TABLE activity_v1;",
                )?;
            }
            transaction.execute_batch(PUBLICATION_SCHEMA)?;
            transaction.execute_batch(PUBLICATION_CLAIMS_SCHEMA)?;
            transaction.execute_batch(DRAFT_SCHEMA)?;
        }
        2 => {
            transaction.execute_batch(PUBLICATION_SCHEMA)?;
            transaction.execute_batch(PUBLICATION_CLAIMS_SCHEMA)?;
            transaction.execute_batch(DRAFT_SCHEMA)?;
        }
        3 => {
            transaction.execute_batch(PUBLICATION_CLAIMS_SCHEMA)?;
            transaction.execute_batch(DRAFT_SCHEMA)?;
        }
        4 => {
            transaction.execute_batch(DRAFT_SCHEMA)?;
        }
        5 | 6 | 7 | 8 | 9 | 10 | CURRENT_VERSION => {}
        _ => return Err(Error::SchemaVersion(version)),
    }
    if version < 6 {
        transaction.execute_batch(GUARD_SCHEMA)?;
    }
    if version < 7 {
        transaction.execute_batch(IMPORTED_REPORT_SCHEMA)?;
    }
    if version < 8 {
        migrate_guard_profiles(&transaction)?;
    }
    if version < 9 {
        transaction.execute_batch(SHIFT_TIMES_SCHEMA)?;
    }
    if version < 10 {
        transaction.execute_batch(SHIFT_WEATHER_SCHEMA)?;
    }
    if version < 11 {
        transaction.execute_batch(IMPORT_SOURCE_SCHEMA)?;
    }
    if version < CURRENT_VERSION {
        transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    }
    transaction.commit()?;
    Ok(())
}

// Stable row IDs keep an editor opened before a deletion from rewriting a replacement row.
const SCHEMA: &str = "
CREATE TABLE activity (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    occurred_ms INTEGER NOT NULL,
    submillis_ns INTEGER NOT NULL DEFAULT 0 CHECK (submillis_ns BETWEEN 0 AND 999999),
    message TEXT NOT NULL CHECK (length(message) > 0)
) STRICT;
CREATE INDEX activity_timeline
    ON activity (shift_date, shift_code, occurred_ms, submillis_ns, id);
CREATE TABLE handover_note (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    occurred_ms INTEGER NOT NULL,
    submillis_ns INTEGER NOT NULL DEFAULT 0 CHECK (submillis_ns BETWEEN 0 AND 999999),
    message TEXT NOT NULL CHECK (length(message) > 0)
) STRICT;
CREATE INDEX handover_shift ON handover_note (shift_date, shift_code, id);
CREATE TABLE selected_shift (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9)
) STRICT;
CREATE TABLE activity_template (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    message TEXT NOT NULL CHECK (length(message) > 0)
) STRICT;
CREATE TABLE legacy_import (
    source BLOB PRIMARY KEY
) STRICT;
";

const PUBLICATION_SCHEMA: &str = "
CREATE TABLE publication_job (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_name TEXT NOT NULL,
    spool_name TEXT NOT NULL UNIQUE,
    report_root BLOB NOT NULL,
    archive_root BLOB NOT NULL,
    stage INTEGER NOT NULL CHECK (stage BETWEEN 0 AND 3),
    archive_name TEXT
) STRICT;
";

// Claims tie an in-progress installation to one job across retries. Distinct
// roots are stored in native path units just like the publication journal.
const PUBLICATION_CLAIMS_SCHEMA: &str = "
CREATE TABLE publication_claim (
    kind INTEGER NOT NULL CHECK (kind IN (0, 1)),
    path BLOB NOT NULL,
    job_id INTEGER NOT NULL REFERENCES publication_job(id),
    PRIMARY KEY (kind, path)
) STRICT;
";

const DRAFT_SCHEMA: &str = "
CREATE TABLE shift_draft (
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    content TEXT NOT NULL,
    PRIMARY KEY (shift_date, shift_code)
) STRICT;
";

const GUARD_SCHEMA: &str = "
CREATE TABLE guard_preset (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    on_duty TEXT NOT NULL CHECK (length(on_duty) BETWEEN 1 AND 80),
    relieved TEXT NOT NULL CHECK (length(relieved) BETWEEN 1 AND 80),
    relieving TEXT NOT NULL CHECK (length(relieving) BETWEEN 1 AND 80),
    word_folder TEXT NOT NULL
) STRICT;
CREATE TABLE shift_guards (
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    on_duty TEXT NOT NULL CHECK (length(on_duty) BETWEEN 1 AND 80),
    relieved TEXT NOT NULL CHECK (length(relieved) BETWEEN 1 AND 80),
    relieving TEXT NOT NULL CHECK (length(relieving) BETWEEN 1 AND 80),
    preset_id INTEGER REFERENCES guard_preset(id) ON DELETE SET NULL,
    word_folder TEXT NOT NULL,
    PRIMARY KEY (shift_date, shift_code)
) STRICT;
";

const IMPORTED_REPORT_SCHEMA: &str = "
CREATE TABLE imported_report (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    file_name TEXT NOT NULL CHECK (length(file_name) BETWEEN 13 AND 14),
    text TEXT NOT NULL CHECK (length(CAST(text AS BLOB)) BETWEEN 1 AND 524288)
) STRICT;
CREATE INDEX imported_report_shift ON imported_report (shift_date, shift_code, id);";

// Reports printed these fixed times before presets had their own, so the
// defaults keep earlier shifts as they were.
const SHIFT_TIMES_SCHEMA: &str = "
ALTER TABLE guard_preset ADD COLUMN start_time TEXT NOT NULL DEFAULT '07:00'
    CHECK (start_time GLOB '[0-2][0-9]:[0-5][0-9]');
ALTER TABLE guard_preset ADD COLUMN end_time TEXT NOT NULL DEFAULT '15:00'
    CHECK (end_time GLOB '[0-2][0-9]:[0-5][0-9]');
ALTER TABLE shift_guards ADD COLUMN start_time TEXT NOT NULL DEFAULT '07:00'
    CHECK (start_time GLOB '[0-2][0-9]:[0-5][0-9]');
ALTER TABLE shift_guards ADD COLUMN end_time TEXT NOT NULL DEFAULT '15:00'
    CHECK (end_time GLOB '[0-2][0-9]:[0-5][0-9]');
";

const SHIFT_WEATHER_SCHEMA: &str = "
CREATE TABLE shift_weather (
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    weather TEXT NOT NULL CHECK (length(weather) BETWEEN 1 AND 200),
    PRIMARY KEY (shift_date, shift_code)
) STRICT;
";

// Where an imported report was read from, in native path units, and whether
// FrontDesk imported it by itself. Earlier imports count as the user's own.
const IMPORT_SOURCE_SCHEMA: &str = "
ALTER TABLE imported_report ADD COLUMN source_path BLOB;
ALTER TABLE imported_report ADD COLUMN automatic INTEGER NOT NULL DEFAULT 0
    CHECK (automatic IN (0, 1));
";

fn migrate_guard_profiles(transaction: &Transaction<'_>) -> Result<(), Error> {
    transaction.execute_batch(
        "CREATE TABLE guard_profile (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL COLLATE NOCASE UNIQUE
                 CHECK (length(name) BETWEEN 1 AND 80)
         ) STRICT;
         ALTER TABLE guard_preset ADD COLUMN profile_id INTEGER REFERENCES guard_profile(id);
         ALTER TABLE guard_preset ADD COLUMN name TEXT NOT NULL DEFAULT ''
             CHECK (length(name) <= 80);
         CREATE INDEX guard_preset_profile ON guard_preset(profile_id, id);",
    )?;

    let legacy_presets = {
        let mut statement =
            transaction.prepare("SELECT id, on_duty FROM guard_preset ORDER BY id")?;
        statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut profiles = HashMap::<String, i64>::new();
    for (preset_id, on_duty) in legacy_presets {
        let key = on_duty.to_lowercase();
        let profile_id = match profiles.get(&key) {
            Some(profile_id) => *profile_id,
            None => {
                let profile_id = transaction.query_row(
                    "INSERT INTO guard_profile (name) VALUES (?1) RETURNING id",
                    [&on_duty],
                    |row| row.get(0),
                )?;
                profiles.insert(key, profile_id);
                profile_id
            }
        };
        transaction.execute(
            "UPDATE guard_preset SET profile_id = ?1 WHERE id = ?2",
            params![profile_id, preset_id],
        )?;
    }
    Ok(())
}
