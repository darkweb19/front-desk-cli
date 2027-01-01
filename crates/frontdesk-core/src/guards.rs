use std::path::Path;
use std::sync::OnceLock;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::shift::parse_clock_time;
use crate::{Error, Shift, ShiftLog};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardProfile {
    pub id: i64,
    pub name: String,
}

/// The guards and hours printed in a report. Times are Toronto clock times
/// written as HH:MM. A shift that ends earlier than it starts runs overnight.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardDetails {
    pub on_duty: String,
    pub relieved: String,
    pub relieving: String,
    pub start_time: String,
    pub end_time: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardPreset {
    pub id: i64,
    pub profile_id: i64,
    pub name: String,
    pub details: GuardDetails,
    pub word_folder: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftGuards {
    pub details: GuardDetails,
    pub preset_id: Option<i64>,
    pub word_folder: String,
    pub saved: bool,
}

impl GuardDetails {
    pub(crate) fn validated(&self) -> Result<Self, Error> {
        Ok(Self {
            on_duty: checked_name(&self.on_duty, "The on-duty guard's name")?,
            relieved: checked_name(&self.relieved, "The relieved guard's name")?,
            relieving: checked_name(&self.relieving, "The relieving guard's name")?,
            start_time: checked_time(&self.start_time, "The shift start time")?,
            end_time: checked_time(&self.end_time, "The shift end time")?,
        })
    }

    pub(crate) fn from_row(row: &Row<'_>, start: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            on_duty: row.get(start)?,
            relieved: row.get(start + 1)?,
            relieving: row.get(start + 2)?,
            start_time: row.get(start + 3)?,
            end_time: row.get(start + 4)?,
        })
    }
}

fn checked_name(name: &str, role: &'static str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(invalid_field_character) {
        return Err(Error::InvalidGuardName(role));
    }
    Ok(name.to_owned())
}

fn checked_time(time: &str, role: &'static str) -> Result<String, Error> {
    let time = time.trim();
    parse_clock_time(time).map_err(|_| Error::InvalidShiftTime(role))?;
    Ok(time.to_owned())
}

pub(crate) fn checked_guard_profile_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(invalid_field_character) {
        return Err(Error::InvalidGuardProfileName);
    }
    Ok(name.to_owned())
}

pub(crate) fn checked_guard_preset_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.chars().count() > 80 || name.chars().any(invalid_field_character) {
        return Err(Error::InvalidGuardPresetName);
    }
    Ok(name.to_owned())
}

fn checked_word_folder(word_folder: &str) -> Result<String, Error> {
    let word_folder = word_folder.trim();
    if !word_folder.is_empty()
        && (!Path::new(word_folder).is_absolute()
            || word_folder.chars().any(invalid_field_character))
    {
        return Err(Error::InvalidGuardFolder);
    }
    Ok(word_folder.to_owned())
}

fn find_guard_profile(connection: &Connection, name: &str) -> Result<Option<GuardProfile>, Error> {
    let key = name.to_lowercase();
    let mut statement = connection.prepare("SELECT id, name FROM guard_profile ORDER BY id")?;
    let profiles = statement
        .query_map([], |row| {
            Ok(GuardProfile {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(profiles
        .into_iter()
        .find(|profile| profile.name.to_lowercase() == key))
}

fn create_guard_profile_tx(
    transaction: &Transaction<'_>,
    name: &str,
) -> Result<GuardProfile, Error> {
    let name = checked_guard_profile_name(name)?;
    if find_guard_profile(transaction, &name)?.is_some() {
        return Err(Error::DuplicateGuardProfile);
    }
    let id = transaction.query_row(
        "INSERT INTO guard_profile (name) VALUES (?1) RETURNING id",
        [&name],
        |row| row.get(0),
    )?;
    Ok(GuardProfile { id, name })
}

fn find_or_create_guard_profile_tx(
    transaction: &Transaction<'_>,
    name: &str,
) -> Result<GuardProfile, Error> {
    let name = checked_guard_profile_name(name)?;
    match find_guard_profile(transaction, &name)? {
        Some(profile) => Ok(profile),
        None => create_guard_profile_tx(transaction, &name),
    }
}

fn write_guard_preset(
    transaction: &Transaction<'_>,
    id: Option<i64>,
    profile_id: i64,
    name: &str,
    details: GuardDetails,
    word_folder: String,
    allow_profile_change: bool,
) -> Result<GuardPreset, Error> {
    let preset_id = match id {
        Some(id) => {
            let existing_profile: Option<Option<i64>> = transaction
                .query_row(
                    "SELECT profile_id FROM guard_preset WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;
            match existing_profile {
                None => return Err(Error::MissingGuardPreset),
                Some(None) => return Err(Error::MissingGuardProfile),
                Some(Some(existing)) if existing != profile_id && !allow_profile_change => {
                    return Err(Error::GuardPresetProfileMismatch);
                }
                Some(Some(_)) => {}
            }
            transaction.execute(
                "UPDATE guard_preset SET profile_id = ?1, name = ?2, on_duty = ?3,
                    relieved = ?4, relieving = ?5, word_folder = ?6, start_time = ?7,
                    end_time = ?8 WHERE id = ?9",
                params![
                    profile_id,
                    name,
                    details.on_duty,
                    details.relieved,
                    details.relieving,
                    word_folder,
                    details.start_time,
                    details.end_time,
                    id
                ],
            )?;
            id
        }
        None => transaction.query_row(
            "INSERT INTO guard_preset
                (profile_id, name, on_duty, relieved, relieving, word_folder,
                 start_time, end_time)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING id",
            params![
                profile_id,
                name,
                details.on_duty,
                details.relieved,
                details.relieving,
                word_folder,
                details.start_time,
                details.end_time
            ],
            |row| row.get(0),
        )?,
    };
    Ok(GuardPreset {
        id: preset_id,
        profile_id,
        name: name.to_owned(),
        details,
        word_folder,
    })
}

pub(crate) fn invalid_field_character(character: char) -> bool {
    character.is_control() || matches!(character, '\u{FFFE}' | '\u{FFFF}')
}

fn template_details() -> Result<GuardDetails, Error> {
    static DETAILS: OnceLock<GuardDetails> = OnceLock::new();
    if let Some(details) = DETAILS.get() {
        return Ok(details.clone());
    }
    let details = crate::report::template_guard_details().map_err(Error::GuardTemplate)?;
    Ok(DETAILS.get_or_init(|| details).clone())
}

impl ShiftLog {
    pub fn guard_profiles(&self) -> Result<Vec<GuardProfile>, Error> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name FROM guard_profile ORDER BY name COLLATE NOCASE, id")?;
        let profiles = statement
            .query_map([], |row| {
                Ok(GuardProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(profiles)
    }

    pub fn create_guard_profile(&self, name: &str) -> Result<GuardProfile, Error> {
        let name = checked_guard_profile_name(name)?;
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let profile = create_guard_profile_tx(&tx, &name)?;
        tx.commit()?;
        Ok(profile)
    }

    pub fn guard_presets(&self) -> Result<Vec<GuardPreset>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT preset.id, preset.profile_id, preset.name, preset.on_duty,
                    preset.relieved, preset.relieving, preset.start_time,
                    preset.end_time, preset.word_folder
             FROM guard_preset AS preset
             JOIN guard_profile AS profile ON profile.id = preset.profile_id
             ORDER BY profile.name COLLATE NOCASE, preset.name COLLATE NOCASE, preset.id",
        )?;
        let presets = statement
            .query_map([], |row| {
                Ok(GuardPreset {
                    id: row.get(0)?,
                    profile_id: row.get(1)?,
                    name: row.get(2)?,
                    details: GuardDetails::from_row(row, 3)?,
                    word_folder: row.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(presets)
    }

    /// Save a named preset owned by one guard profile. The on-duty name always
    /// comes from the profile, and editing cannot move a preset to another.
    pub fn save_profile_guard_preset(
        &self,
        id: Option<i64>,
        profile_id: i64,
        name: &str,
        details: &GuardDetails,
        word_folder: &str,
    ) -> Result<GuardPreset, Error> {
        let name = checked_guard_preset_name(name)?;
        let relieved = checked_name(&details.relieved, "The relieved guard's name")?;
        let relieving = checked_name(&details.relieving, "The relieving guard's name")?;
        let start_time = checked_time(&details.start_time, "The shift start time")?;
        let end_time = checked_time(&details.end_time, "The shift end time")?;
        let word_folder = checked_word_folder(word_folder)?;
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let profile_name: Option<String> = tx
            .query_row(
                "SELECT name FROM guard_profile WHERE id = ?1",
                [profile_id],
                |row| row.get(0),
            )
            .optional()?;
        let profile_name = profile_name.ok_or(Error::MissingGuardProfile)?;

        let effective_details = GuardDetails {
            on_duty: profile_name.clone(),
            relieved,
            relieving,
            start_time,
            end_time,
        };
        let preset = write_guard_preset(
            &tx,
            id,
            profile_id,
            &name,
            effective_details,
            word_folder,
            false,
        )?;
        tx.commit()?;
        Ok(preset)
    }

    pub fn save_guard_preset(
        &self,
        id: Option<i64>,
        details: &GuardDetails,
        word_folder: &str,
    ) -> Result<GuardPreset, Error> {
        let details = details.validated()?;
        let word_folder = checked_word_folder(word_folder)?;
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let profile = find_or_create_guard_profile_tx(&tx, &details.on_duty)?;
        let preset_name = match id {
            Some(id) => tx
                .query_row("SELECT name FROM guard_preset WHERE id = ?1", [id], |row| {
                    row.get::<_, String>(0)
                })
                .optional()?
                .ok_or(Error::MissingGuardPreset)?,
            None => String::new(),
        };
        let preset = write_guard_preset(
            &tx,
            id,
            profile.id,
            &preset_name,
            details,
            word_folder,
            true,
        )?;
        tx.commit()?;
        Ok(preset)
    }

    pub fn delete_guard_preset(&mut self, id: i64) -> Result<(), Error> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE shift_guards SET preset_id = NULL WHERE preset_id = ?1",
            [id],
        )?;
        if tx.execute("DELETE FROM guard_preset WHERE id = ?1", [id])? == 0 {
            return Err(Error::MissingGuardPreset);
        }
        tx.commit()?;
        Ok(())
    }

    pub fn shift_guards(&self, shift: Shift) -> Result<ShiftGuards, Error> {
        match read_shift_guards(&self.connection, shift)? {
            Some(guards) => Ok(guards),
            None => Ok(ShiftGuards {
                details: template_details()?,
                preset_id: None,
                word_folder: String::new(),
                saved: false,
            }),
        }
    }

    /// Save the effective names and hours for one shift. A preset's folder is
    /// copied when the preset is applied, so editing a preset cannot revise a
    /// saved shift.
    pub fn save_shift_guards(
        &mut self,
        shift: Shift,
        details: &GuardDetails,
        preset_id: Option<i64>,
    ) -> Result<ShiftGuards, Error> {
        let details = details.validated()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = read_shift_guards(&tx, shift)?;
        let word_folder = if let Some(previous) = previous.filter(|old| old.preset_id == preset_id)
        {
            previous.word_folder
        } else if let Some(id) = preset_id {
            tx.query_row(
                "SELECT word_folder FROM guard_preset WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::MissingGuardPreset)?
        } else {
            String::new()
        };
        tx.execute(
            "INSERT INTO shift_guards (shift_date, shift_code, on_duty, relieved, relieving, preset_id, word_folder,
                start_time, end_time)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (shift_date, shift_code) DO UPDATE SET
               on_duty = excluded.on_duty, relieved = excluded.relieved, relieving = excluded.relieving,
               preset_id = excluded.preset_id, word_folder = excluded.word_folder,
               start_time = excluded.start_time, end_time = excluded.end_time",
            params![shift.date().to_string(), shift.code(), details.on_duty, details.relieved,
                details.relieving, preset_id, word_folder, details.start_time, details.end_time],
        )?;
        tx.commit()?;
        Ok(ShiftGuards {
            details,
            preset_id,
            word_folder,
            saved: true,
        })
    }
}

fn read_shift_guards(
    connection: &rusqlite::Connection,
    shift: Shift,
) -> rusqlite::Result<Option<ShiftGuards>> {
    connection
        .query_row(
            "SELECT on_duty, relieved, relieving, start_time, end_time, preset_id, word_folder
         FROM shift_guards WHERE shift_date = ?1 AND shift_code = ?2",
            params![shift.date().to_string(), shift.code()],
            |row| {
                Ok(ShiftGuards {
                    details: GuardDetails::from_row(row, 0)?,
                    preset_id: row.get(5)?,
                    word_folder: row.get(6)?,
                    saved: true,
                })
            },
        )
        .optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_details() -> GuardDetails {
        GuardDetails {
            on_duty: "Casey Example".to_owned(),
            relieved: "Jordan Example".to_owned(),
            relieving: "Taylor Example".to_owned(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        }
    }

    #[test]
    fn a_shift_override_survives_preset_edits_deletion_and_restart() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("frontdesk.sqlite3");
        let folder = directory.path().join("word").display().to_string();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let another = Shift::parse("2026-08-15", 3).unwrap();
        let mut log = ShiftLog::open(&database).unwrap();
        let details = sample_details();
        let preset = log.save_guard_preset(None, &details, &folder).unwrap();
        let override_details = GuardDetails {
            relieving: "Avery Example".to_owned(),
            ..details.clone()
        };
        let saved = log
            .save_shift_guards(shift, &override_details, Some(preset.id))
            .unwrap();
        assert_eq!(saved.details, override_details);
        assert_eq!(saved.word_folder, folder);
        assert_eq!(log.guard_presets().unwrap(), std::slice::from_ref(&preset));
        assert!(!log.shift_guards(another).unwrap().saved);

        let new_folder = directory.path().join("new-word").display().to_string();
        log.save_guard_preset(Some(preset.id), &override_details, &new_folder)
            .unwrap();
        assert_eq!(log.shift_guards(shift).unwrap(), saved);
        log.save_shift_guards(another, &override_details, Some(preset.id))
            .unwrap();
        assert_eq!(log.shift_guards(another).unwrap().word_folder, new_folder);
        log.delete_guard_preset(preset.id).unwrap();
        drop(log);

        let mut log = ShiftLog::open(&database).unwrap();
        let saved = log.shift_guards(shift).unwrap();
        assert!(saved.saved);
        assert_eq!(saved.preset_id, None);
        assert_eq!(saved.details, override_details);
        assert_eq!(saved.word_folder, folder);
        assert!(log.guard_presets().unwrap().is_empty());
        assert!(matches!(
            log.save_shift_guards(shift, &details, Some(preset.id)),
            Err(Error::MissingGuardPreset)
        ));
        assert_eq!(log.shift_guards(shift).unwrap(), saved);
    }

    #[test]
    fn trims_names_and_refuses_invalid_names_and_relative_folders() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let mut details = sample_details();
        assert!(matches!(
            log.save_guard_preset(None, &details, "Documents"),
            Err(Error::InvalidGuardFolder)
        ));
        details.relieved = "Jordan\nExample".to_owned();
        assert!(matches!(
            log.save_guard_preset(None, &details, ""),
            Err(Error::InvalidGuardName(_))
        ));
        details.relieved = "  Jordan & Example  ".to_owned();
        assert_eq!(
            log.save_guard_preset(None, &details, "")
                .unwrap()
                .details
                .relieved,
            "Jordan & Example"
        );
    }

    #[test]
    fn shift_times_must_be_24_hour_clock_times() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let profile = log.create_guard_profile("Casey Example").unwrap();
        for time in ["", "7:00", "0700", "24:00", "07:60", "07:00:00", "7:00 PM"] {
            for details in [
                GuardDetails {
                    start_time: time.into(),
                    ..sample_details()
                },
                GuardDetails {
                    end_time: time.into(),
                    ..sample_details()
                },
            ] {
                assert!(matches!(
                    log.save_profile_guard_preset(None, profile.id, "", &details, ""),
                    Err(Error::InvalidShiftTime(_))
                ));
                assert!(matches!(
                    log.save_shift_guards(shift, &details, None),
                    Err(Error::InvalidShiftTime(_))
                ));
            }
        }
        assert!(log.guard_presets().unwrap().is_empty());
        assert!(!log.shift_guards(shift).unwrap().saved);

        let overnight = GuardDetails {
            start_time: " 23:00 ".into(),
            end_time: "07:00".into(),
            ..sample_details()
        };
        let preset = log
            .save_profile_guard_preset(None, profile.id, "Night", &overnight, "")
            .unwrap();
        assert_eq!(preset.details.start_time, "23:00");
        assert_eq!(log.guard_presets().unwrap(), std::slice::from_ref(&preset));
        let saved = log
            .save_shift_guards(shift, &preset.details, Some(preset.id))
            .unwrap();
        assert_eq!(saved.details, preset.details);
        assert_eq!(log.shift_guards(shift).unwrap(), saved);
    }

    #[test]
    fn version_eight_presets_and_shifts_keep_the_hours_their_reports_printed() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let details = GuardDetails {
            start_time: "15:00".into(),
            end_time: "23:00".into(),
            ..sample_details()
        };
        {
            let mut log = ShiftLog::open(&database).unwrap();
            let preset = log.save_guard_preset(None, &details, "").unwrap();
            log.save_shift_guards(shift, &details, Some(preset.id))
                .unwrap();
            log.connection
                .execute_batch(
                    "DROP TABLE shift_weather;
                     ALTER TABLE imported_report DROP COLUMN source_path;
                     ALTER TABLE imported_report DROP COLUMN automatic;
                     ALTER TABLE guard_preset DROP COLUMN start_time;
                     ALTER TABLE guard_preset DROP COLUMN end_time;
                     ALTER TABLE shift_guards DROP COLUMN start_time;
                     ALTER TABLE shift_guards DROP COLUMN end_time;
                     PRAGMA user_version = 8;",
                )
                .unwrap();
        }

        let log = ShiftLog::open(&database).unwrap();
        assert_eq!(log.guard_presets().unwrap()[0].details, sample_details());
        assert_eq!(log.shift_guards(shift).unwrap().details, sample_details());
        let defaults = template_details().unwrap();
        assert_eq!(
            (defaults.start_time.as_str(), defaults.end_time.as_str()),
            ("07:00", "15:00")
        );
    }

    #[test]
    fn profiles_are_independent_and_can_own_multiple_presets() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        assert!(log.guard_profiles().unwrap().is_empty());

        let profile = log.create_guard_profile("  Casey Example  ").unwrap();
        assert_eq!(profile.name, "Casey Example");
        assert!(matches!(
            log.create_guard_profile("casey example"),
            Err(Error::DuplicateGuardProfile)
        ));
        assert!(log.guard_presets().unwrap().is_empty());

        let first_details = GuardDetails {
            on_duty: "Ignored On Duty Value".into(),
            relieved: "Jordan Example".into(),
            relieving: "Taylor Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let first = log
            .save_profile_guard_preset(None, profile.id, "Night Shift", &first_details, "")
            .unwrap();
        let second = log
            .save_profile_guard_preset(None, profile.id, "", &first_details, "")
            .unwrap();
        assert_eq!(first.details.on_duty, profile.name);
        assert_eq!(second.name, "");
        assert_eq!(
            log.guard_presets()
                .unwrap()
                .iter()
                .map(|preset| preset.id)
                .collect::<Vec<_>>(),
            [second.id, first.id]
        );

        let other_profile = log.create_guard_profile("Avery Example").unwrap();
        assert!(matches!(
            log.save_profile_guard_preset(
                Some(first.id),
                other_profile.id,
                "Moved",
                &first_details,
                "",
            ),
            Err(Error::GuardPresetProfileMismatch)
        ));
        assert_eq!(log.guard_profiles().unwrap(), [other_profile, profile]);
    }

    #[test]
    fn legacy_preset_edits_keep_the_label_and_can_change_the_on_duty_profile() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("word").display().to_string();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let profile = log.create_guard_profile("Casey Example").unwrap();
        let details = sample_details();
        let preset = log
            .save_profile_guard_preset(None, profile.id, "Night Shift", &details, &folder)
            .unwrap();
        let changed_details = GuardDetails {
            on_duty: "Avery Example".into(),
            ..details
        };

        let updated = log
            .save_guard_preset(Some(preset.id), &changed_details, "")
            .unwrap();
        assert_eq!(updated.id, preset.id);
        assert_eq!(updated.name, "Night Shift");
        assert_ne!(updated.profile_id, profile.id);
        assert_eq!(updated.details, changed_details);
        assert_eq!(updated.word_folder, "");
        assert_eq!(
            log.guard_profiles()
                .unwrap()
                .iter()
                .map(|profile| profile.name.as_str())
                .collect::<Vec<_>>(),
            ["Avery Example", "Casey Example"]
        );
    }

    #[test]
    fn version_seven_migration_groups_case_insensitive_legacy_owners() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let folder = directory.path().join("word").display().to_string();
        let first_details = sample_details();
        let second_details = GuardDetails {
            on_duty: "casey example".into(),
            relieved: "Morgan Example".into(),
            relieving: "Riley Example".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let (first, second, snapshot) = {
            let mut log = ShiftLog::open(&database).unwrap();
            let first = log
                .save_guard_preset(None, &first_details, &folder)
                .unwrap();
            let second = log.save_guard_preset(None, &second_details, "").unwrap();
            let snapshot = log
                .save_shift_guards(shift, &first_details, Some(first.id))
                .unwrap();
            log.connection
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
            (first, second, snapshot)
        };

        let log = ShiftLog::open(&database).unwrap();
        let profiles = log.guard_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Casey Example");
        let presets = log.guard_presets().unwrap();
        assert_eq!(presets.len(), 2);
        let first = presets.iter().find(|preset| preset.id == first.id).unwrap();
        let second = presets
            .iter()
            .find(|preset| preset.id == second.id)
            .unwrap();
        assert_eq!(first.profile_id, profiles[0].id);
        assert_eq!(second.profile_id, profiles[0].id);
        assert_eq!(first.name, "");
        assert_eq!(second.name, "");
        assert_eq!(first.details, first_details);
        assert_eq!(second.details, second_details);
        assert_eq!(first.word_folder, folder);
        assert_eq!(second.word_folder, "");
        assert_eq!(log.shift_guards(shift).unwrap(), snapshot);
    }

    #[test]
    fn upgrades_version_five_and_keeps_existing_shift_records() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        {
            let log = ShiftLog::open(&database).unwrap();
            log.record(shift, "Sample activity").unwrap();
            log.connection
                .execute_batch(
                    "DROP TABLE shift_weather;
                     DROP TABLE imported_report; DROP TABLE shift_guards; DROP TABLE guard_preset;
                     DROP TABLE guard_profile; PRAGMA user_version = 5;",
                )
                .unwrap();
        }
        let log = ShiftLog::open(&database).unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].message, "Sample activity");
        assert!(!log.shift_guards(shift).unwrap().saved);
        assert!(log.guard_presets().unwrap().is_empty());
    }
}
