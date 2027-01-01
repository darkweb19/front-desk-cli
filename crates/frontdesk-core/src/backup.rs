//! A single-file backup of the SQLite records and the publication spool.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::Path;

use rusqlite::blob::ZeroBlob;
use rusqlite::{Connection, TransactionBehavior, params};
use thiserror::Error;
use url::Url;

use crate::file_install::install_new_file;
use crate::native_path::decode_path;
use crate::publication::{PublicationStage, is_spool_name};
use crate::publisher::ReportName;
use crate::{Shift, ShiftLog, schema, store};

const FORMAT: i64 = 1;
const APPLICATION_ID: i64 = 0x4652_4442; // FRDB
const BACKUP: &str = "backup";
const TABLES: [&str; 13] = [
    "activity",
    "handover_note",
    "activity_template",
    "legacy_import",
    "publication_job",
    "publication_claim",
    "selected_shift",
    "shift_draft",
    "guard_profile",
    "guard_preset",
    "shift_guards",
    "imported_report",
    "shift_weather",
];

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("Choose a new filename. A file already exists there.")]
    Exists,
    #[error("Restore needs an empty FrontDesk installation. The current records were kept.")]
    NotEmpty,
    #[error("This file is not a complete FrontDesk backup.")]
    Invalid,
    #[error("This backup uses a different format. Try the latest version of FrontDesk.")]
    Unsupported,
    #[error(
        "Restore this backup on the same kind of operating system to keep its publication jobs."
    )]
    IncompatibleJobs,
    #[error("A file in the publication queue is missing, unreadable, or too large to back up.")]
    PublicationFile,
    #[error("Could not read or write the backup file: {0}")]
    Io(#[from] io::Error),
    #[error("Could not read or write FrontDesk storage. If it is busy, try again shortly.")]
    Database(#[from] rusqlite::Error),
    #[error("Could not open FrontDesk storage: {0}")]
    Store(#[from] store::Error),
}

/// Save a consistent snapshot under a new name, even if FrontDesk stays open.
pub fn export(database: &Path, destination: &Path) -> Result<(), BackupError> {
    let staged = private_directory("frontdesk-backup-").tempdir()?;
    let snapshot = staged.path().join("backup.sqlite3");
    drop(ShiftLog::open(&snapshot)?);

    {
        let mut log = ShiftLog::open(database)?;
        attach(&log.connection, &snapshot)?;
        // Keep publication stages fixed while their report files are copied.
        let tx = log
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.pragma_update(Some(BACKUP), "application_id", APPLICATION_ID)?;
        tx.execute_batch(
            "CREATE TABLE backup.frontdesk_backup (format INTEGER NOT NULL, path_family TEXT NOT NULL) STRICT;
             CREATE TABLE backup.frontdesk_backup_file (
                 job_id INTEGER NOT NULL,
                 kind INTEGER NOT NULL,
                 content BLOB NOT NULL,
                 UNIQUE(job_id, kind)
             ) STRICT;",
        )?;
        tx.execute(
            "INSERT INTO backup.frontdesk_backup VALUES (?1, ?2)",
            params![FORMAT, std::env::consts::FAMILY],
        )?;
        copy_records(&tx, "main", "backup")?;
        let spool = database.with_file_name("publication");
        for job in spool_jobs(&tx)? {
            let folder = spool.join(job.spool_name);
            if !fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
                return Err(BackupError::PublicationFile);
            }
            save_spool_file(&tx, job.id, 0, &folder.join(job.word))?;
            if job.has_pdf {
                save_spool_file(&tx, job.id, 1, &folder.join("validated.pdf"))?;
            }
        }
        tx.commit()?;
    }

    install_new_file(&snapshot, destination).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            BackupError::Exists
        } else {
            BackupError::Io(error)
        }
    })
}

/// Recover into an empty log. The source backup can be used again.
pub fn restore(database: &Path, source: &Path) -> Result<(), BackupError> {
    if !source.metadata()?.is_file() {
        return Err(BackupError::Invalid);
    }
    // Only attach a private copy. SQLite must never see sidecar files from the
    // source directory or modify the user's backup.
    let staged = private_directory("frontdesk-restore-").tempdir()?;
    let incoming = staged.path().join("incoming.sqlite3");
    io::copy(&mut File::open(source)?, &mut File::create_new(&incoming)?)?;
    // Upgrade a private copy of an older backup; never modify the source.
    // The full schema and contents are still checked below before any restore.
    {
        let mut incoming_db = Connection::open(&incoming).map_err(|_| BackupError::Invalid)?;
        incoming_db
            .pragma_update(None, "trusted_schema", false)
            .map_err(|_| BackupError::Invalid)?;
        let id: i64 = incoming_db
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(|_| BackupError::Invalid)?;
        let version: i64 = incoming_db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| BackupError::Invalid)?;
        if id != APPLICATION_ID {
            return Err(BackupError::Invalid);
        }
        if !(4..=schema::CURRENT_VERSION).contains(&version) {
            return Err(BackupError::Unsupported);
        }
        if version < schema::CURRENT_VERSION {
            schema::migrate(&mut incoming_db).map_err(|_| BackupError::Invalid)?;
        }
    }
    let mut log = ShiftLog::open(database)?;
    log.connection
        .pragma_update(None, "trusted_schema", false)?;
    log.connection.pragma_update(None, "foreign_keys", true)?;
    attach(&log.connection, &incoming).map_err(|_| BackupError::Invalid)?;
    let tx = log
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;

    let has_records: bool = tx.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM activity UNION ALL SELECT 1 FROM handover_note
             UNION ALL SELECT 1 FROM activity_template UNION ALL SELECT 1 FROM legacy_import
             UNION ALL SELECT 1 FROM publication_job UNION ALL SELECT 1 FROM publication_claim
             UNION ALL SELECT 1 FROM shift_draft
             UNION ALL SELECT 1 FROM guard_profile
             UNION ALL SELECT 1 FROM guard_preset UNION ALL SELECT 1 FROM shift_guards
         )",
        [],
        |row| row.get(0),
    )?;
    if has_records || has_reports_to_keep(&tx)? {
        return Err(BackupError::NotEmpty);
    }

    let family = validate_backup(&tx)?;
    let jobs = spool_jobs(&tx)?;
    if !jobs.is_empty() && family != std::env::consts::FAMILY {
        return Err(BackupError::IncompatibleJobs);
    }
    // Opening a report saves the weather even when nothing is logged, so weather
    // alone says nothing about a shift and must not stop a restore. Any imports
    // still here can be made again.
    tx.execute_batch(
        "DELETE FROM main.selected_shift; DELETE FROM main.shift_weather;
         DELETE FROM main.imported_report;",
    )?;
    copy_records(&tx, "backup", "main")?;
    // A path from another kind of system names no file here.
    if family != std::env::consts::FAMILY {
        tx.execute("UPDATE main.imported_report SET source_path = NULL", [])?;
    }

    let spool = database.with_file_name("publication");
    if !jobs.is_empty() {
        fs::create_dir_all(&spool)?;
        if !fs::symlink_metadata(&spool)?.is_dir() {
            return Err(BackupError::PublicationFile);
        }
    }
    let mut restored_folders = Vec::with_capacity(jobs.len());
    for job in jobs {
        let folder = private_directory("job-").tempdir_in(&spool)?;
        restore_spool_file(&tx, job.id, 0, &folder.path().join(job.word))?;
        if job.has_pdf {
            restore_spool_file(&tx, job.id, 1, &folder.path().join("validated.pdf"))?;
        }
        let name = folder
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(BackupError::PublicationFile)?;
        tx.execute(
            "UPDATE main.publication_job SET spool_name = ?1 WHERE id = ?2",
            params![name, job.id],
        )?;
        restored_folders.push(folder);
    }
    tx.commit()?;
    for folder in restored_folders {
        let _ = folder.keep();
    }
    Ok(())
}

/// History imports reports by itself. One of those whose file is still where it
/// was read from can be imported again; any other is a record to keep.
fn has_reports_to_keep(connection: &Connection) -> rusqlite::Result<bool> {
    let mut statement =
        connection.prepare("SELECT automatic, source_path FROM main.imported_report")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let automatic: bool = row.get(0)?;
        let source: Option<Vec<u8>> = row.get(1)?;
        let file_remains = source.and_then(decode_path).is_some_and(|source| {
            fs::symlink_metadata(source).is_ok_and(|metadata| metadata.is_file())
        });
        if !(automatic && file_remains) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn private_directory(prefix: &str) -> tempfile::Builder<'_, '_> {
    let mut directory = tempfile::Builder::new();
    directory.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        directory.permissions(fs::Permissions::from_mode(0o700));
    }
    directory
}

fn attach(connection: &Connection, path: &Path) -> Result<(), BackupError> {
    let path = std::path::absolute(path)?;
    let url = Url::from_file_path(path).map_err(|_| BackupError::Invalid)?;
    connection.execute("ATTACH DATABASE ?1 AS backup", [url.as_str()])?;
    Ok(())
}

// The database names and tables are all internal constants.
fn copy_records(connection: &Connection, source: &str, destination: &str) -> rusqlite::Result<()> {
    for table in TABLES {
        connection.execute(
            &format!("INSERT INTO {destination}.{table} SELECT * FROM {source}.{table}"),
            [],
        )?;
    }
    connection.execute_batch(&format!(
        "UPDATE {destination}.sqlite_sequence AS target SET seq = MAX(
             target.seq, COALESCE((SELECT MAX(seq) FROM {source}.sqlite_sequence WHERE name = target.name), 0)
         );
         INSERT INTO {destination}.sqlite_sequence (name, seq)
         SELECT name, MAX(seq) FROM {source}.sqlite_sequence
         WHERE name IN ('activity', 'handover_note', 'activity_template', 'publication_job',
                        'guard_profile', 'guard_preset', 'imported_report')
           AND name NOT IN (SELECT name FROM {destination}.sqlite_sequence)
         GROUP BY name;"
    ))
}

fn validate_backup(connection: &Connection) -> Result<String, BackupError> {
    let id: i64 =
        connection.pragma_query_value(Some(BACKUP), "application_id", |row| row.get(0))?;
    if id != APPLICATION_ID {
        return Err(BackupError::Invalid);
    }
    let version: i64 =
        connection.pragma_query_value(Some(BACKUP), "user_version", |row| row.get(0))?;
    if version != schema::CURRENT_VERSION {
        return Err(BackupError::Unsupported);
    }
    let health: String =
        connection.pragma_query_value(Some(BACKUP), "integrity_check", |row| row.get(0))?;
    if health != "ok" {
        return Err(BackupError::Invalid);
    }
    let matches_schema: bool = connection.query_row(
        "WITH expected AS (
             SELECT type, name, sql FROM main.sqlite_schema
         ), actual AS (
             SELECT type, name, sql FROM backup.sqlite_schema
             WHERE NOT (type = 'table' AND name IN ('frontdesk_backup', 'frontdesk_backup_file'))
               AND NOT (type = 'index' AND sql IS NULL AND tbl_name = 'frontdesk_backup_file')
         )
         SELECT NOT EXISTS (SELECT * FROM expected EXCEPT SELECT * FROM actual)
            AND NOT EXISTS (SELECT * FROM actual EXCEPT SELECT * FROM expected)",
        [],
        |row| row.get(0),
    )?;
    if !matches_schema {
        return Err(BackupError::Invalid);
    }
    let (format, family): (i64, String) = connection
        .query_one(
            "SELECT format, path_family FROM backup.frontdesk_backup",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| BackupError::Invalid)?;
    if format != FORMAT {
        return Err(BackupError::Unsupported);
    }

    let mut records = connection.prepare(
        "SELECT shift_date, shift_code, occurred_ms, submillis_ns FROM backup.activity
         UNION ALL SELECT shift_date, shift_code, occurred_ms, submillis_ns FROM backup.handover_note
         UNION ALL SELECT shift_date, shift_code, 0, 0 FROM backup.selected_shift
         UNION ALL SELECT shift_date, shift_code, 0, 0 FROM backup.shift_guards
         UNION ALL SELECT shift_date, shift_code, 0, 0 FROM backup.shift_weather",
    )?;
    let mut records = records.query([])?;
    while let Some(row) = records.next()? {
        Shift::parse(
            row.get_ref(0)?.as_str().map_err(|_| BackupError::Invalid)?,
            row.get(1)?,
        )
        .map_err(|_| BackupError::Invalid)?;
        store::decode_timestamp(row.get(2)?, row.get(3)?).map_err(|_| BackupError::Invalid)?;
    }
    let mut weather = connection.prepare("SELECT weather FROM backup.shift_weather")?;
    let mut weather = weather.query([])?;
    while let Some(row) = weather.next()? {
        let observation: String = row.get(0)?;
        if observation.trim().is_empty()
            || observation
                .chars()
                .any(crate::guards::invalid_field_character)
        {
            return Err(BackupError::Invalid);
        }
    }
    let mut drafts =
        connection.prepare("SELECT shift_date, shift_code, content FROM backup.shift_draft")?;
    let mut drafts = drafts.query([])?;
    while let Some(row) = drafts.next()? {
        Shift::parse(
            row.get_ref(0)?.as_str().map_err(|_| BackupError::Invalid)?,
            row.get(1)?,
        )
        .map_err(|_| BackupError::Invalid)?;
        serde_json::from_str::<crate::ShiftDraft>(
            row.get_ref(2)?.as_str().map_err(|_| BackupError::Invalid)?,
        )
        .map_err(|_| BackupError::Invalid)?;
    }
    let mut guards = connection.prepare(
        "SELECT on_duty, relieved, relieving, start_time, end_time, word_folder
         FROM backup.guard_preset
         UNION ALL SELECT on_duty, relieved, relieving, start_time, end_time, word_folder
         FROM backup.shift_guards",
    )?;
    let mut guards = guards.query([])?;
    while let Some(row) = guards.next()? {
        let details = crate::GuardDetails::from_row(row, 0)?;
        let folder: String = row.get(5)?;
        if details.validated().map_err(|_| BackupError::Invalid)? != details
            || folder.chars().any(crate::guards::invalid_field_character)
        {
            return Err(BackupError::Invalid);
        }
    }
    let mut profiles = connection.prepare("SELECT name FROM backup.guard_profile")?;
    let mut profiles = profiles.query([])?;
    let mut profile_names = HashSet::new();
    while let Some(row) = profiles.next()? {
        let name: String = row.get(0)?;
        if !crate::guards::checked_guard_profile_name(&name).is_ok_and(|checked| checked == name)
            || !profile_names.insert(name.to_lowercase())
        {
            return Err(BackupError::Invalid);
        }
    }
    let mut presets = connection.prepare(
        "SELECT preset.profile_id, preset.name, preset.on_duty, profile.name
         FROM backup.guard_preset AS preset
         LEFT JOIN backup.guard_profile AS profile ON profile.id = preset.profile_id",
    )?;
    let mut presets = presets.query([])?;
    while let Some(row) = presets.next()? {
        let profile_id: Option<i64> = row.get(0)?;
        let name: String = row.get(1)?;
        let on_duty: String = row.get(2)?;
        let profile_name: Option<String> = row.get(3)?;
        if profile_id.is_none()
            || (!name.is_empty()
                && !crate::guards::checked_guard_preset_name(&name)
                    .is_ok_and(|checked| checked == name))
            || profile_name
                .as_deref()
                .is_none_or(|profile_name| profile_name.to_lowercase() != on_duty.to_lowercase())
        {
            return Err(BackupError::Invalid);
        }
    }
    let invalid_import = connection.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM backup.imported_report
             GROUP BY shift_date, shift_code HAVING COUNT(*) > ?1
         )",
        [crate::history::MAX_IMPORTS_PER_SHIFT],
        |row| row.get::<_, bool>(0),
    )?;
    if invalid_import {
        return Err(BackupError::Invalid);
    }
    let mut reports = connection.prepare(
        "SELECT shift_date, shift_code, file_name, text, source_path FROM backup.imported_report",
    )?;
    let mut reports = reports.query([])?;
    while let Some(row) = reports.next()? {
        let date: String = row.get(0)?;
        let shift = Shift::parse(&date, row.get(1)?).map_err(|_| BackupError::Invalid)?;
        let name: String = row.get(2)?;
        let text: String = row.get(3)?;
        let source: Option<Vec<u8>> = row.get(4)?;
        if crate::local_reports::report_shift(&name) != Some(shift)
            || text.trim().is_empty()
            || text.contains('\0')
            || (family == std::env::consts::FAMILY
                && source.is_some_and(|source| decode_path(source).is_none()))
        {
            return Err(BackupError::Invalid);
        }
    }
    Ok(family)
}

struct SpoolJob {
    id: i64,
    spool_name: String,
    word: String,
    has_pdf: bool,
}

fn spool_jobs(connection: &Connection) -> Result<Vec<SpoolJob>, BackupError> {
    let mut statement = connection.prepare(
        "SELECT id, spool_name, file_name, stage FROM backup.publication_job ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut jobs = Vec::new();
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        let spool_name: String = row.get(1)?;
        let word: String = row.get(2)?;
        let stage =
            PublicationStage::try_from(row.get::<_, i64>(3)?).map_err(|_| BackupError::Invalid)?;
        if !is_spool_name(&spool_name)
            || ReportName::parse(Path::new(&word)).is_none_or(|name| name.word_basename() != word)
        {
            return Err(BackupError::Invalid);
        }
        jobs.push(SpoolJob {
            id,
            spool_name,
            word,
            has_pdf: stage != PublicationStage::Queued,
        });
    }
    Ok(jobs)
}

fn save_spool_file(
    connection: &Connection,
    id: i64,
    kind: i64,
    path: &Path,
) -> Result<(), BackupError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| BackupError::PublicationFile)?;
    if !metadata.is_file() {
        return Err(BackupError::PublicationFile);
    }
    let size = i32::try_from(metadata.len()).map_err(|_| BackupError::PublicationFile)?;
    let mut file = File::open(path).map_err(|_| BackupError::PublicationFile)?;
    connection.execute(
        "INSERT INTO backup.frontdesk_backup_file (job_id, kind, content) VALUES (?1, ?2, ?3)",
        params![id, kind, ZeroBlob(size)],
    )?;
    let mut blob = connection.blob_open(
        BACKUP,
        "frontdesk_backup_file",
        "content",
        connection.last_insert_rowid(),
        false,
    )?;
    if io::copy(&mut file, &mut blob)? != metadata.len() {
        return Err(BackupError::PublicationFile);
    }
    Ok(())
}

fn restore_spool_file(
    connection: &Connection,
    id: i64,
    kind: i64,
    path: &Path,
) -> Result<(), BackupError> {
    let row = connection
        .query_one(
            "SELECT rowid FROM backup.frontdesk_backup_file WHERE job_id = ?1 AND kind = ?2",
            params![id, kind],
            |row| row.get(0),
        )
        .map_err(|_| BackupError::Invalid)?;
    let mut blob = connection.blob_open(BACKUP, "frontdesk_backup_file", "content", row, true)?;
    let mut file = File::create_new(path)?;
    io::copy(&mut blob, &mut file)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::DateTime;

    use crate::history::ShiftReportLookup;
    use crate::native_path::encode_path;
    use crate::publication::PublicationQueue;
    use crate::reporting::ReportSnapshot;

    use super::*;

    #[test]
    fn restores_records_and_publication_files_after_the_original_profile_is_removed() {
        let original = tempfile::tempdir().unwrap();
        let saved = tempfile::tempdir().unwrap();
        let restored = tempfile::tempdir().unwrap();
        let database = original.path().join("frontdesk.sqlite3");
        let downloaded = saved.path().join("FrontDesk.frontdesk-backup");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let other_shift = Shift::parse("2026-08-16", 3).unwrap();
        let timestamp = DateTime::parse_from_rfc3339("2026-08-15T18:32:00.123456789-04:00")
            .unwrap()
            .to_utc();
        let mut log = ShiftLog::open(&database).unwrap();
        log.set_active_shift(Some(shift)).unwrap();
        let activity = log
            .record_at(shift, timestamp, "Checked the sample room")
            .unwrap();
        let note = log.add_note(other_shift, "Sample handover note").unwrap();
        let draft = crate::ShiftDraft {
            activity: "Unfinished sample".into(),
            ..Default::default()
        };
        log.save_shift_draft(other_shift, &draft).unwrap();
        log.save_template(None, "Sample", "Checked the entry")
            .unwrap();
        let templates = log.templates().unwrap();
        let removed = log.record(shift, "Deleted test activity").unwrap();
        log.delete_activity(shift, removed.id).unwrap();
        log.connection
            .execute(
                "INSERT INTO legacy_import VALUES (?1)",
                [b"test-source".as_slice()],
            )
            .unwrap();

        let reports = saved.path().join("published");
        fs::create_dir(&reports).unwrap();
        let archive = saved.path().join("word");
        let details = crate::GuardDetails {
            on_duty: "Casey Example".into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "23:00".into(),
            end_time: "07:00".into(),
        };
        let profile = log.create_guard_profile("Casey Example").unwrap();
        let preset = log
            .save_profile_guard_preset(
                None,
                profile.id,
                "Night Shift",
                &details,
                archive.to_str().unwrap(),
            )
            .unwrap();
        let assignment = log
            .save_shift_guards(shift, &details, Some(preset.id))
            .unwrap();
        let word = original.path().join("202608152.docx");
        fs::write(&word, b"Sample Word report").unwrap();
        let queue = PublicationQueue::new(&log, database.with_file_name("publication"));
        let id = queue.enqueue_word(&word, &reports, &archive).unwrap();
        let result = queue
            .resume_with(id, |_, output| {
                let pdf = output.join("converted.pdf");
                fs::write(&pdf, b"Sample PDF")?;
                Ok(pdf)
            })
            .unwrap();
        let pending = queue.enqueue_word(&word, &reports, &archive).unwrap();
        export(&database, &downloaded).unwrap();
        drop(log);
        original.close().unwrap();

        let backup_bytes = fs::read(&downloaded).unwrap();
        let database = restored.path().join("frontdesk.sqlite3");
        restore(&database, &downloaded).unwrap();
        assert_eq!(fs::read(&downloaded).unwrap(), backup_bytes);
        let log = ShiftLog::open(&database).unwrap();
        assert_eq!(log.active_shift().unwrap(), shift);
        assert_eq!(log.activities(shift).unwrap(), [activity]);
        assert_eq!(log.notes(other_shift).unwrap(), [note]);
        assert_eq!(log.shift_draft(other_shift).unwrap(), draft);
        assert_eq!(log.templates().unwrap(), templates);
        assert_eq!(log.guard_profiles().unwrap(), [profile]);
        assert_eq!(log.guard_presets().unwrap(), [preset]);
        assert_eq!(log.shift_guards(shift).unwrap(), assignment);
        assert!(log.record(shift, "Next entry").unwrap().id > removed.id);
        let imported: Vec<u8> = log
            .connection
            .query_row("SELECT source FROM legacy_import", [], |row| row.get(0))
            .unwrap();
        assert_eq!(imported, b"test-source");
        let queue = PublicationQueue::new(&log, database.with_file_name("publication"));
        let jobs = queue.jobs().unwrap();
        assert_eq!(
            (jobs[0].id, jobs[0].stage),
            (pending, PublicationStage::Queued)
        );
        assert_eq!(
            (jobs[1].id, jobs[1].stage),
            (id, PublicationStage::Complete)
        );
        let checked = queue
            .resume_with(id, |_, _| panic!("report is already published"))
            .unwrap();
        assert_eq!(checked.pdf, result.pdf);
        assert_eq!(checked.archive, result.archive);
    }

    #[test]
    fn restores_a_version_four_backup_without_altering_the_original() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.sqlite3");
        let backup = directory.path().join("saved.frontdesk-backup");
        let target = directory.path().join("target.sqlite3");
        let shift = Shift::parse("2026-12-08", 2).unwrap();
        let log = ShiftLog::open(&source).unwrap();
        log.record(shift, "Sample existing record").unwrap();
        drop(log);
        export(&source, &backup).unwrap();
        let connection = Connection::open(&backup).unwrap();
        connection
            .execute_batch(
                "DROP TABLE shift_weather;
                 DROP TABLE imported_report; DROP TABLE shift_guards; DROP TABLE guard_preset;
                 DROP TABLE guard_profile;
                 DROP TABLE shift_draft; PRAGMA user_version = 4;",
            )
            .unwrap();
        drop(connection);
        let original = fs::read(&backup).unwrap();

        restore(&target, &backup).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), original);
        let log = ShiftLog::open(&target).unwrap();
        assert_eq!(
            log.activities(shift).unwrap()[0].message,
            "Sample existing record"
        );
        assert_eq!(
            log.shift_draft(shift).unwrap(),
            crate::ShiftDraft::default()
        );
    }

    #[test]
    fn restores_a_version_seven_backup_and_migrates_legacy_presets() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.sqlite3");
        let backup = directory.path().join("saved.frontdesk-backup");
        let target = directory.path().join("target.sqlite3");
        let shift = Shift::parse("2026-12-08", 2).unwrap();
        let details = crate::GuardDetails {
            on_duty: "Casey Example".into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let folder = directory.path().join("word").display().to_string();
        let mut log = ShiftLog::open(&source).unwrap();
        let preset = log
            .save_profile_guard_preset(
                None,
                log.create_guard_profile("Casey Example").unwrap().id,
                "Night Shift",
                &details,
                &folder,
            )
            .unwrap();
        let variant_details = crate::GuardDetails {
            on_duty: "casey example".into(),
            relieved: "Morgan Example".into(),
            relieving: "Riley Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let variant = log
            .save_guard_preset(None, &variant_details, &folder)
            .unwrap();
        let assignment = log
            .save_shift_guards(shift, &details, Some(preset.id))
            .unwrap();
        drop(log);
        export(&source, &backup).unwrap();
        Connection::open(&backup)
            .unwrap()
            .execute_batch(
                "DROP TABLE shift_weather;
                 ALTER TABLE imported_report DROP COLUMN source_path;
                 ALTER TABLE imported_report DROP COLUMN automatic;
                 DROP INDEX guard_preset_profile;
                 UPDATE guard_preset SET profile_id = NULL;
                 ALTER TABLE guard_preset DROP COLUMN profile_id;
                 ALTER TABLE guard_preset DROP COLUMN name;
                 ALTER TABLE guard_preset DROP COLUMN start_time;
                 ALTER TABLE guard_preset DROP COLUMN end_time;
                 ALTER TABLE shift_guards DROP COLUMN start_time;
                 ALTER TABLE shift_guards DROP COLUMN end_time;
                 DROP TABLE guard_profile;
                 PRAGMA user_version = 7;",
            )
            .unwrap();
        let original = fs::read(&backup).unwrap();

        restore(&target, &backup).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), original);
        let log = ShiftLog::open(&target).unwrap();
        let restored_presets = log.guard_presets().unwrap();
        assert_eq!(restored_presets.len(), 2);
        let restored_preset = &restored_presets[0];
        assert_eq!(restored_preset.id, preset.id);
        assert_eq!(restored_preset.name, "");
        assert_eq!(restored_preset.details, details);
        assert_eq!(restored_preset.word_folder, folder);
        assert_eq!(restored_presets[1].id, variant.id);
        assert_eq!(restored_presets[1].name, "");
        assert_eq!(restored_presets[1].details, variant_details);
        assert_eq!(log.shift_guards(shift).unwrap(), assignment);
        let profiles = log.guard_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, restored_preset.profile_id);
        assert_eq!(profiles[0].name, "Casey Example");
    }

    #[test]
    fn upgrades_and_restores_version_nine_records() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.sqlite3");
        let backup = directory.path().join("saved.frontdesk-backup");
        let target = directory.path().join("target.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let details = crate::GuardDetails {
            on_duty: "Casey Example".into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let mut log = ShiftLog::open(&source).unwrap();
        let activity = log.record(shift, "Sample activity").unwrap();
        let note = log.add_note(shift, "Sample note").unwrap();
        let guards = log.save_shift_guards(shift, &details, None).unwrap();
        log.connection
            .execute(
                "INSERT INTO imported_report (shift_date, shift_code, file_name, text)
                 VALUES ('2026-08-15', 2, '202608152.docx', 'Sample imported text')",
                [],
            )
            .unwrap();
        let word = directory.path().join("202608152.docx");
        fs::write(&word, b"Sample report").unwrap();
        let job = PublicationQueue::new(&log, source.with_file_name("publication"))
            .enqueue_word(&word, directory.path(), directory.path())
            .unwrap();
        drop(log);
        export(&source, &backup).unwrap();
        for database in [&source, &backup] {
            Connection::open(database)
                .unwrap()
                .execute_batch(
                    "DROP TABLE shift_weather;
                     ALTER TABLE imported_report DROP COLUMN source_path;
                     ALTER TABLE imported_report DROP COLUMN automatic;
                     PRAGMA user_version = 9;",
                )
                .unwrap();
        }

        restore(&target, &backup).unwrap();
        for database in [&source, &target] {
            let log = ShiftLog::open(database).unwrap();
            assert_eq!(
                log.activities(shift).unwrap(),
                std::slice::from_ref(&activity)
            );
            assert_eq!(log.notes(shift).unwrap(), std::slice::from_ref(&note));
            assert_eq!(log.shift_guards(shift).unwrap(), guards);
            let detail = log.history_detail(shift).unwrap();
            assert_eq!(detail.imported_reports[0].text, "Sample imported text");
            assert_eq!(detail.publications[0].id, job);
            let observations: i64 = log
                .connection
                .query_row("SELECT count(*) FROM shift_weather", [], |row| row.get(0))
                .unwrap();
            assert_eq!(observations, 0);
        }
    }

    /// A backup of one report imported from a file beside it.
    fn backup_with_an_import(directory: &Path) -> PathBuf {
        let source = directory.join("source.sqlite3");
        let backup = directory.join("saved.frontdesk-backup");
        let word = directory.join("202608152.docx");
        let mut log = ShiftLog::open(&source).unwrap();
        log.add_note(Shift::parse("2026-08-15", 3).unwrap(), "Sample note")
            .unwrap();
        ReportSnapshot::load_with_weather(&mut log, Shift::parse("2026-08-15", 2).unwrap(), || {
            "Clear".to_owned()
        })
        .unwrap()
        .export_word(directory)
        .unwrap();
        log.import_local_report(&word).unwrap();
        drop(log);
        export(&source, &backup).unwrap();
        backup
    }

    fn imported_source(database: &Path) -> Option<Vec<u8>> {
        ShiftLog::open(database)
            .unwrap()
            .connection
            .query_row("SELECT source_path FROM imported_report", [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[test]
    fn restores_where_a_report_came_from_only_on_the_same_kind_of_system() {
        let directory = tempfile::tempdir().unwrap();
        let backup = backup_with_an_import(directory.path());

        let same = directory.path().join("same.sqlite3");
        restore(&same, &backup).unwrap();
        let source = imported_source(&same).unwrap();
        assert_eq!(
            decode_path(source),
            Some(directory.path().join("202608152.docx"))
        );

        Connection::open(&backup)
            .unwrap()
            .execute("UPDATE frontdesk_backup SET path_family = 'other'", [])
            .unwrap();
        let other = directory.path().join("other.sqlite3");
        restore(&other, &backup).unwrap();
        assert_eq!(imported_source(&other), None);
    }

    #[test]
    fn refuses_a_backup_with_a_report_path_that_is_not_absolute() {
        let directory = tempfile::tempdir().unwrap();
        let backup = backup_with_an_import(directory.path());
        Connection::open(&backup)
            .unwrap()
            .execute(
                "UPDATE imported_report SET source_path = ?1",
                [encode_path(Path::new("202608152.docx"))],
            )
            .unwrap();

        assert!(matches!(
            restore(&directory.path().join("target.sqlite3"), &backup),
            Err(BackupError::Invalid)
        ));
    }

    #[test]
    fn a_restore_replaces_only_reports_that_can_be_imported_again() {
        let directory = tempfile::tempdir().unwrap();
        let backup = backup_with_an_import(directory.path());
        // A new installation in which History has already imported a report.
        let new_install = |name: &str| {
            let folder = directory.path().join(name);
            fs::create_dir(&folder).unwrap();
            let word = folder.join("202608151.docx");
            fs::copy(directory.path().join("202608152.docx"), &word).unwrap();
            let database = folder.join("frontdesk.sqlite3");
            let mut log = ShiftLog::open(&database).unwrap();
            let found = log
                .import_shift_report(
                    Shift::parse("2026-08-15", 1).unwrap(),
                    &folder.join("publication"),
                    std::slice::from_ref(&folder),
                )
                .unwrap();
            assert!(matches!(found, ShiftReportLookup::Imported { .. }));
            (database, word, log)
        };
        let imported = |database: &Path| -> String {
            ShiftLog::open(database)
                .unwrap()
                .connection
                .query_row(
                    "SELECT group_concat(shift_code) FROM imported_report",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };

        let (database, ..) = new_install("found");
        restore(&database, &backup).unwrap();
        // Only the report from the backup remains.
        assert_eq!(imported(&database), "2");

        let (database, word, _) = new_install("gone");
        fs::remove_file(word).unwrap();
        assert!(matches!(
            restore(&database, &backup),
            Err(BackupError::NotEmpty)
        ));
        assert_eq!(imported(&database), "1");

        let (database, word, mut log) = new_install("chosen");
        log.import_local_report(&word).unwrap();
        assert!(matches!(
            restore(&database, &backup),
            Err(BackupError::NotEmpty)
        ));
        assert_eq!(imported(&database), "1");
    }

    #[test]
    fn weather_without_records_does_not_stop_a_restore() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.sqlite3");
        let backup = directory.path().join("saved.frontdesk-backup");
        let target = directory.path().join("target.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let save = |database: &Path, values: &str| {
            let log = ShiftLog::open(database).unwrap();
            log.connection
                .execute_batch(&format!("INSERT INTO shift_weather VALUES {values}"))
                .unwrap();
            log
        };
        let log = save(&source, "('2026-08-15', 2, 'Clear / 20 °C')");
        log.add_note(shift, "Sample note").unwrap();
        drop(log);
        export(&source, &backup).unwrap();

        // A report was opened in the new installation before the restore.
        drop(save(
            &target,
            "('2026-08-15', 2, 'Rain / 5 °C'), ('2026-08-16', 2, 'Snow / -2 °C')",
        ));
        restore(&target, &backup).unwrap();
        let weather: String = ShiftLog::open(&target)
            .unwrap()
            .connection
            .query_row(
                "SELECT group_concat(shift_date || ' ' || weather) FROM shift_weather",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(weather, "2026-08-15 Clear / 20 °C");
        assert!(matches!(
            restore(&target, &backup),
            Err(BackupError::NotEmpty)
        ));
    }

    #[test]
    fn restore_refuses_to_overwrite_a_draft_even_without_other_records() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.sqlite3");
        let backup = directory.path().join("saved.frontdesk-backup");
        let target = directory.path().join("target.sqlite3");
        drop(ShiftLog::open(&source).unwrap());
        export(&source, &backup).unwrap();
        let shift = Shift::parse("2026-12-08", 2).unwrap();
        let log = ShiftLog::open(&target).unwrap();
        let draft = crate::ShiftDraft {
            activity: "Unfinished sample".into(),
            ..Default::default()
        };
        log.save_shift_draft(shift, &draft).unwrap();
        drop(log);
        assert!(matches!(
            restore(&target, &backup),
            Err(BackupError::NotEmpty)
        ));
        assert_eq!(
            ShiftLog::open(&target).unwrap().shift_draft(shift).unwrap(),
            draft
        );
    }

    #[test]
    fn refuses_existing_destination_files_and_existing_records() {
        let workspace = tempfile::tempdir().unwrap();
        let source = workspace.path().join("source.sqlite3");
        let backup = workspace.path().join("saved.frontdesk-backup");
        export(&source, &backup).unwrap();
        let original = fs::read(&backup).unwrap();
        assert!(matches!(export(&source, &backup), Err(BackupError::Exists)));
        assert_eq!(fs::read(&backup).unwrap(), original);

        let target = workspace.path().join("target.sqlite3");
        let log = ShiftLog::open(&target).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let entry = log.record(shift, "Keep this record").unwrap();
        assert!(matches!(
            restore(&target, &backup),
            Err(BackupError::NotEmpty)
        ));
        assert_eq!(log.activities(shift).unwrap(), [entry]);
    }

    #[test]
    fn missing_publication_bytes_abort_restore_without_changing_the_log() {
        let original = tempfile::tempdir().unwrap();
        let restored = tempfile::tempdir().unwrap();
        let source = original.path().join("source.sqlite3");
        let target = restored.path().join("target.sqlite3");
        let backup = original.path().join("saved.frontdesk-backup");
        let word = original.path().join("202608152.docx");
        fs::write(&word, b"Sample report").unwrap();
        let log = ShiftLog::open(&source).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        log.set_active_shift(Some(shift)).unwrap();
        log.record(shift, "Sample activity").unwrap();
        PublicationQueue::new(&log, source.with_file_name("publication"))
            .enqueue_word(&word, original.path(), original.path())
            .unwrap();
        export(&source, &backup).unwrap();
        Connection::open(&backup)
            .unwrap()
            .execute("DELETE FROM frontdesk_backup_file", [])
            .unwrap();

        let log = ShiftLog::open(&target).unwrap();
        let selected = Shift::parse("2026-08-18", 4).unwrap();
        log.set_active_shift(Some(selected)).unwrap();
        assert!(matches!(
            restore(&target, &backup),
            Err(BackupError::Invalid)
        ));
        assert_eq!(log.active_shift().unwrap(), selected);
        assert!(log.activities(shift).unwrap().is_empty());
        assert!(
            PublicationQueue::new(&log, target.with_file_name("publication"))
                .jobs()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            fs::read_dir(target.with_file_name("publication"))
                .unwrap()
                .count(),
            0
        );
    }
}
