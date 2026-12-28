use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use thiserror::Error;

use crate::{Activity, Shift, ShiftError, schema};

#[derive(Debug, Error)]
pub enum Error {
    #[error("enter a message")]
    EmptyMessage,
    #[error("could not create the database directory: {0}")]
    Directory(#[from] io::Error),
    #[error("could not access the activity database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("unsupported activity database version {0}")]
    SchemaVersion(i64),
    #[error("the selected row no longer exists")]
    MissingRow,
    #[error("enter a template name")]
    EmptyTemplateName,
    #[error("invalid stored shift: {0}")]
    InvalidShift(#[from] ShiftError),
    #[error("invalid or unsupported timestamp")]
    InvalidTimestamp,
    #[error("could not read or save the shift draft: {0}")]
    DraftData(serde_json::Error),
    #[error(
        "This template has an unfinished edit on {date} / Shift {code}. Finish or discard that edit before deleting it."
    )]
    TemplateHasDraft { date: String, code: u8 },
    #[error("{0} must be 1 to 80 characters on a single line")]
    InvalidGuardName(&'static str),
    #[error("{0} must be a 24-hour time in HH:MM format, such as 07:00 or 23:00")]
    InvalidShiftTime(&'static str),
    #[error("choose an absolute folder path for Word reports")]
    InvalidGuardFolder,
    #[error("the selected guard preset no longer exists")]
    MissingGuardPreset,
    #[error("the selected guard profile no longer exists")]
    MissingGuardProfile,
    #[error("a guard profile with that name already exists")]
    DuplicateGuardProfile,
    #[error("enter a guard profile name from 1 to 80 characters on one line")]
    InvalidGuardProfileName,
    #[error("keep the preset name to 80 characters or fewer on one line")]
    InvalidGuardPresetName,
    #[error("the selected preset belongs to a different guard profile")]
    GuardPresetProfileMismatch,
    #[error("could not read the default guard details from the Word template: {0}")]
    GuardTemplate(#[source] crate::report::ReportError),
}

/// Use the same per-user database from both native entry points.
pub fn default_database_path() -> io::Result<PathBuf> {
    if let Some(directory) = std::env::var_os("FRONTDESK_DATA_DIR") {
        let directory = PathBuf::from(directory);
        if !directory.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "FRONTDESK_DATA_DIR must be an absolute directory path",
            ));
        }
        return Ok(directory.join("frontdesk.sqlite3"));
    }
    let project = ProjectDirs::from("", "", "FrontDesk").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "could not find the user data directory",
        )
    })?;
    Ok(project.data_local_dir().join("frontdesk.sqlite3"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Note {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActivityTemplate {
    pub id: i64,
    pub name: String,
    pub message: String,
}

pub struct ShiftLog {
    pub(crate) connection: Connection,
}

impl ShiftLog {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        schema::migrate(&mut connection)?;
        Ok(Self { connection })
    }

    /// The saved report selection survives a restart and Toronto midnight.
    pub fn active_shift(&self) -> Result<Shift, Error> {
        let row: Option<(String, u8)> = self
            .connection
            .query_row(
                "SELECT shift_date, shift_code FROM selected_shift WHERE slot = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match row {
            Some((date, code)) => Ok(Shift::parse(&date, code)?),
            None => Ok(Shift::current()),
        }
    }

    /// Pass `None` to follow the current Toronto date.
    pub fn set_active_shift(&self, shift: Option<Shift>) -> Result<(), Error> {
        if let Some(shift) = shift {
            self.connection.execute(
                "INSERT INTO selected_shift (slot, shift_date, shift_code) VALUES (1, ?1, ?2)
                 ON CONFLICT(slot) DO UPDATE
                 SET shift_date = excluded.shift_date, shift_code = excluded.shift_code",
                params![shift.date().to_string(), shift.code()],
            )?;
        } else {
            self.connection
                .execute("DELETE FROM selected_shift WHERE slot = 1", [])?;
        }
        Ok(())
    }

    pub fn record(&self, shift: Shift, message: &str) -> Result<Activity, Error> {
        self.record_at(shift, Utc::now(), message)
    }

    pub fn record_at(
        &self,
        shift: Shift,
        occurred_at: DateTime<Utc>,
        message: &str,
    ) -> Result<Activity, Error> {
        let message = checked_message(message)?;
        let (millis, fraction) = encode_timestamp(occurred_at)?;
        self.connection.execute(
            "INSERT INTO activity (shift_date, shift_code, occurred_ms, submillis_ns, message)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                shift.date().to_string(),
                shift.code(),
                millis,
                fraction,
                message
            ],
        )?;
        Ok(Activity {
            id: self.connection.last_insert_rowid(),
            occurred_at,
            message: message.to_owned(),
        })
    }

    pub fn activities(&self, shift: Shift) -> Result<Vec<Activity>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT id, occurred_ms, submillis_ns, message FROM activity
             WHERE shift_date = ?1 AND shift_code = ?2
             ORDER BY occurred_ms, submillis_ns, id",
        )?;
        let mut rows = statement.query(params![shift.date().to_string(), shift.code()])?;
        let mut activities = Vec::new();
        while let Some(row) = rows.next()? {
            activities.push(Activity {
                id: row.get(0)?,
                occurred_at: decode_timestamp(row.get(1)?, row.get(2)?)?,
                message: row.get(3)?,
            });
        }
        Ok(activities)
    }

    pub fn edit_activity(
        &self,
        shift: Shift,
        id: i64,
        occurred_at: Option<DateTime<Utc>>,
        message: &str,
    ) -> Result<(), Error> {
        let message = checked_message(message)?;
        let timestamp = occurred_at.map(encode_timestamp).transpose()?;
        let count = self.connection.execute(
            "UPDATE activity
             SET message = ?4, occurred_ms = coalesce(?5, occurred_ms),
                 submillis_ns = coalesce(?6, submillis_ns)
             WHERE shift_date = ?1 AND shift_code = ?2 AND id = ?3",
            params![
                shift.date().to_string(),
                shift.code(),
                id,
                message,
                timestamp.map(|parts| parts.0),
                timestamp.map(|parts| parts.1)
            ],
        )?;
        require_row(count)
    }

    pub fn delete_activity(&self, shift: Shift, id: i64) -> Result<(), Error> {
        require_row(self.connection.execute(
            "DELETE FROM activity WHERE shift_date = ?1 AND shift_code = ?2 AND id = ?3",
            params![shift.date().to_string(), shift.code(), id],
        )?)
    }

    /// Legacy clock edit. Update the newest activity in the minute or add it.
    pub fn edit_clock_activity(
        &self,
        shift: Shift,
        minute: DateTime<Utc>,
        message: &str,
    ) -> Result<(), Error> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        if let Some(id) = self.latest_activity_id(shift, Some(minute))? {
            self.edit_activity(shift, id, None, message)?;
        } else {
            self.record_at(shift, minute, message)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Delete the newest activity, optionally limiting the search to a clock minute.
    pub fn delete_latest_activity(
        &self,
        shift: Shift,
        minute: Option<DateTime<Utc>>,
    ) -> Result<(), Error> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let id = self
            .latest_activity_id(shift, minute)?
            .ok_or(Error::MissingRow)?;
        self.delete_activity(shift, id)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn clear_activities(&self, shift: Shift) -> Result<usize, Error> {
        Ok(self.connection.execute(
            "DELETE FROM activity WHERE shift_date = ?1 AND shift_code = ?2",
            params![shift.date().to_string(), shift.code()],
        )?)
    }

    fn latest_activity_id(
        &self,
        shift: Shift,
        minute: Option<DateTime<Utc>>,
    ) -> Result<Option<i64>, Error> {
        let start = minute.map(|time| time.timestamp().div_euclid(60) * 60_000);
        Ok(self
            .connection
            .query_row(
                "SELECT id FROM activity WHERE shift_date = ?1 AND shift_code = ?2
             AND (?3 IS NULL OR (occurred_ms >= ?3 AND occurred_ms < ?3 + 60000))
             ORDER BY occurred_ms DESC, submillis_ns DESC, id DESC LIMIT 1",
                params![shift.date().to_string(), shift.code(), start],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn add_note(&self, shift: Shift, message: &str) -> Result<Note, Error> {
        let message = checked_message(message)?;
        let now = Utc::now();
        let (millis, fraction) = encode_timestamp(now)?;
        self.connection.execute(
            "INSERT INTO handover_note (shift_date, shift_code, occurred_ms, submillis_ns, message)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                shift.date().to_string(),
                shift.code(),
                millis,
                fraction,
                message
            ],
        )?;
        Ok(Note {
            id: self.connection.last_insert_rowid(),
            occurred_at: now,
            message: message.to_owned(),
        })
    }

    pub fn notes(&self, shift: Shift) -> Result<Vec<Note>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT id, occurred_ms, submillis_ns, message FROM handover_note
             WHERE shift_date = ?1 AND shift_code = ?2 ORDER BY id",
        )?;
        let mut rows = statement.query(params![shift.date().to_string(), shift.code()])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            notes.push(Note {
                id: row.get(0)?,
                occurred_at: decode_timestamp(row.get(1)?, row.get(2)?)?,
                message: row.get(3)?,
            });
        }
        Ok(notes)
    }

    pub fn edit_note(&self, shift: Shift, id: i64, message: &str) -> Result<(), Error> {
        require_row(self.connection.execute(
            "UPDATE handover_note SET message = ?4
             WHERE shift_date = ?1 AND shift_code = ?2 AND id = ?3",
            params![
                shift.date().to_string(),
                shift.code(),
                id,
                checked_message(message)?
            ],
        )?)
    }

    pub fn delete_note(&self, shift: Shift, id: i64) -> Result<(), Error> {
        require_row(self.connection.execute(
            "DELETE FROM handover_note WHERE shift_date = ?1 AND shift_code = ?2 AND id = ?3",
            params![shift.date().to_string(), shift.code(), id],
        )?)
    }

    pub fn templates(&self) -> Result<Vec<ActivityTemplate>, Error> {
        let mut query = self
            .connection
            .prepare("SELECT id, name, message FROM activity_template ORDER BY name, id")?;
        let rows = query.query_map([], |row| {
            Ok(ActivityTemplate {
                id: row.get(0)?,
                name: row.get(1)?,
                message: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn save_template(&self, id: Option<i64>, name: &str, message: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::EmptyTemplateName);
        }
        let message = checked_message(message)?;
        if let Some(id) = id {
            require_row(self.connection.execute(
                "UPDATE activity_template SET name = ?2, message = ?3 WHERE id = ?1",
                params![id, name, message],
            )?)?;
        } else {
            self.connection.execute(
                "INSERT INTO activity_template (name, message) VALUES (?1, ?2)",
                params![name, message],
            )?;
        }
        Ok(())
    }

    pub fn delete_template(&self, id: i64) -> Result<(), Error> {
        require_row(
            self.connection
                .execute("DELETE FROM activity_template WHERE id = ?1", [id])?,
        )
    }
}

fn checked_message(message: &str) -> Result<&str, Error> {
    let message = message.trim();
    if message.is_empty() {
        Err(Error::EmptyMessage)
    } else {
        Ok(message)
    }
}

fn require_row(count: usize) -> Result<(), Error> {
    if count == 1 {
        Ok(())
    } else {
        Err(Error::MissingRow)
    }
}

pub(crate) fn encode_timestamp(timestamp: DateTime<Utc>) -> Result<(i64, u32), Error> {
    let nanoseconds = timestamp.timestamp_subsec_nanos();
    if nanoseconds >= 1_000_000_000 {
        return Err(Error::InvalidTimestamp);
    }
    Ok((timestamp.timestamp_millis(), nanoseconds % 1_000_000))
}

pub(crate) fn decode_timestamp(millis: i64, fraction: u32) -> Result<DateTime<Utc>, Error> {
    DateTime::from_timestamp_millis(millis)
        .and_then(|timestamp| {
            timestamp.checked_add_signed(TimeDelta::nanoseconds(i64::from(fraction)))
        })
        .ok_or(Error::InvalidTimestamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmed_activity_survives_reopening_the_database() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data").join("frontdesk.sqlite3");
        let shift = Shift::current();
        let activity = ShiftLog::open(&path)
            .unwrap()
            .record(shift, "  Checked lobby  ")
            .unwrap();
        let log = ShiftLog::open(&path).unwrap();
        assert_eq!(log.activities(shift).unwrap(), vec![activity]);
        assert_eq!(log.activities(shift).unwrap()[0].message, "Checked lobby");
    }

    #[test]
    fn concurrent_clients_keep_every_activity() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::current();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for message in ["Checked elevator", "Received parcel"] {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    let log = ShiftLog::open(path).unwrap();
                    log.record(shift, message).unwrap();
                });
            }
        });
        let log = ShiftLog::open(path).unwrap();
        let activities = log.activities(shift).unwrap();
        assert_eq!(activities.len(), 2);
        assert_ne!(activities[0].id, activities[1].id);
        assert!(
            (activities[0].occurred_at, activities[0].id)
                < (activities[1].occurred_at, activities[1].id)
        );
    }

    #[test]
    fn rejects_blank_activities_and_keeps_other_shift_dates_separate() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let first = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());
        let second = Shift::for_instant("2026-08-16T14:00:00Z".parse().unwrap());
        assert!(matches!(log.record(first, "  "), Err(Error::EmptyMessage)));
        log.record(first, "Checked lobby").unwrap();
        assert!(log.activities(second).unwrap().is_empty());
        assert_eq!(log.activities(first).unwrap().len(), 1);
    }

    #[test]
    fn upgrades_a_phase_one_database_without_renumbering_existing_rows() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE activity (
                id INTEGER PRIMARY KEY, shift_date TEXT NOT NULL, shift_code INTEGER NOT NULL,
                occurred_ms INTEGER NOT NULL, message TEXT NOT NULL
             ) STRICT;
             CREATE INDEX activity_timeline ON activity (shift_date, shift_code, occurred_ms, id);
             INSERT INTO activity VALUES (42, '2026-08-15', 2, 1786802400000, 'Checked lobby');
             PRAGMA user_version = 1;",
            )
            .unwrap();
        drop(connection);

        let log = ShiftLog::open(&path).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let records = log.activities(shift).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, 42);
        assert_eq!(records[0].message, "Checked lobby");
        assert_eq!(records[0].occurred_at.timestamp_millis(), 1786802400000);
        log.delete_activity(shift, 42).unwrap();
        assert!(log.record(shift, "New activity").unwrap().id > 42);
    }

    #[test]
    fn activity_edits_are_scoped_and_preserve_full_timestamp_precision() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let other = Shift::parse("2026-08-15", 3).unwrap();
        let timestamp = "2026-08-15T11:00:00.123456789-04:00".parse().unwrap();
        let activity = log.record_at(shift, timestamp, "Checked lobby").unwrap();
        assert!(matches!(
            log.edit_activity(other, activity.id, None, "Wrong shift"),
            Err(Error::MissingRow)
        ));
        log.edit_activity(shift, activity.id, None, "Checked entrance")
            .unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].occurred_at, timestamp);
        let earlier = shift.parse_activity_time("08:00").unwrap();
        log.edit_activity(shift, activity.id, Some(earlier), "Checked front entrance")
            .unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].occurred_at, earlier);
        assert_eq!(
            log.activities(shift).unwrap()[0].message,
            "Checked front entrance"
        );
        log.delete_activity(shift, activity.id).unwrap();
        assert!(log.activities(shift).unwrap().is_empty());
    }

    #[test]
    fn stores_shift_selection_notes_and_templates_across_restarts() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 5).unwrap();
        let note_id = {
            let log = ShiftLog::open(&path).unwrap();
            log.set_active_shift(Some(shift)).unwrap();
            let note = log.add_note(shift, "First line\nSecond line").unwrap();
            log.record(shift, "Checked the desk").unwrap();
            log.clear_activities(shift).unwrap();
            log.save_template(None, "Parcel", "Received a parcel")
                .unwrap();
            note.id
        };

        let log = ShiftLog::open(&path).unwrap();
        assert_eq!(log.active_shift().unwrap(), shift);
        assert!(log.activities(shift).unwrap().is_empty());
        assert_eq!(
            log.notes(shift).unwrap()[0].message,
            "First line\nSecond line"
        );
        log.edit_note(shift, note_id, "Updated handover").unwrap();
        assert_eq!(log.notes(shift).unwrap()[0].message, "Updated handover");
        log.delete_note(shift, note_id).unwrap();
        assert!(log.notes(shift).unwrap().is_empty());

        let template_id = log.templates().unwrap()[0].id;
        log.save_template(Some(template_id), "Delivery", "Accepted a delivery")
            .unwrap();
        assert_eq!(log.templates().unwrap()[0].name, "Delivery");
        log.delete_template(template_id).unwrap();
        assert!(log.templates().unwrap().is_empty());
        log.set_active_shift(None).unwrap();
        assert_eq!(log.active_shift().unwrap(), Shift::current());
    }

    #[test]
    fn refuses_to_open_newer_schema() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let connection = Connection::open(&path).unwrap();
        let newer_version = schema::CURRENT_VERSION + 1;
        connection
            .pragma_update(None, "user_version", newer_version)
            .unwrap();
        drop(connection);
        assert!(
            matches!(ShiftLog::open(path), Err(Error::SchemaVersion(version)) if version == newer_version)
        );
    }
}
