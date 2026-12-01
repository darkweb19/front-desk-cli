use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, TransactionBehavior, params};
use thiserror::Error;

use crate::{Activity, Shift};

const SCHEMA_VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE activity (
    id INTEGER PRIMARY KEY,
    shift_date TEXT NOT NULL,
    shift_code INTEGER NOT NULL CHECK (shift_code BETWEEN 0 AND 9),
    occurred_ms INTEGER NOT NULL,
    message TEXT NOT NULL CHECK (length(message) > 0)
) STRICT;
CREATE INDEX activity_timeline ON activity (shift_date, shift_code, occurred_ms, id);
";

#[derive(Debug, Error)]
pub enum Error {
    #[error("an activity needs a message")]
    EmptyMessage,
    #[error("could not create the database directory: {0}")]
    Directory(#[from] io::Error),
    #[error("could not access the activity database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("unsupported activity database version {0}")]
    SchemaVersion(i64),
    #[error("invalid activity timestamp in the database")]
    InvalidTimestamp,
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

pub struct ShiftLog {
    connection: Connection,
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
        let schema = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = schema.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                schema.execute_batch(SCHEMA)?;
                schema.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {}
            _ => return Err(Error::SchemaVersion(version)),
        }
        schema.commit()?;
        Ok(Self { connection })
    }

    pub fn record(&self, shift: Shift, message: &str) -> Result<Activity, Error> {
        let message = message.trim();
        if message.is_empty() {
            return Err(Error::EmptyMessage);
        }
        let occurred_ms = Utc::now().timestamp_millis();
        let occurred_at =
            DateTime::from_timestamp_millis(occurred_ms).ok_or(Error::InvalidTimestamp)?;
        self.connection.execute(
            "INSERT INTO activity (shift_date, shift_code, occurred_ms, message)
             VALUES (?1, ?2, ?3, ?4)",
            params![shift.date().to_string(), shift.code(), occurred_ms, message],
        )?;
        Ok(Activity {
            id: self.connection.last_insert_rowid(),
            occurred_at,
            message: message.to_owned(),
        })
    }

    pub fn activities(&self, shift: Shift) -> Result<Vec<Activity>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT id, occurred_ms, message FROM activity
             WHERE shift_date = ?1 AND shift_code = ?2
             ORDER BY occurred_ms, id",
        )?;
        let mut rows = statement.query(params![shift.date().to_string(), shift.code()])?;
        let mut activities = Vec::new();
        while let Some(row) = rows.next()? {
            let occurred_at =
                DateTime::from_timestamp_millis(row.get(1)?).ok_or(Error::InvalidTimestamp)?;
            activities.push(Activity {
                id: row.get(0)?,
                occurred_at,
                message: row.get(2)?,
            });
        }
        Ok(activities)
    }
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
    fn refuses_to_open_newer_schema() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 2).unwrap();
        drop(connection);
        assert!(matches!(ShiftLog::open(path), Err(Error::SchemaVersion(2))));
    }
}
