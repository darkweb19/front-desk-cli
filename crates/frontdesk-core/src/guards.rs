use std::path::Path;
use std::sync::OnceLock;

use rusqlite::{OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Error, Shift, ShiftLog};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardDetails {
    pub on_duty: String,
    pub relieved: String,
    pub relieving: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardPreset {
    pub id: i64,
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
        })
    }

    pub(crate) fn from_row(row: &Row<'_>, start: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            on_duty: row.get(start)?,
            relieved: row.get(start + 1)?,
            relieving: row.get(start + 2)?,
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
    pub fn guard_presets(&self) -> Result<Vec<GuardPreset>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT id, on_duty, relieved, relieving, word_folder FROM guard_preset
             ORDER BY on_duty COLLATE NOCASE, id",
        )?;
        let presets = statement
            .query_map([], |row| {
                Ok(GuardPreset {
                    id: row.get(0)?,
                    details: GuardDetails::from_row(row, 1)?,
                    word_folder: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(presets)
    }

    pub fn save_guard_preset(
        &self,
        id: Option<i64>,
        details: &GuardDetails,
        word_folder: &str,
    ) -> Result<GuardPreset, Error> {
        let details = details.validated()?;
        let word_folder = word_folder.trim();
        if !word_folder.is_empty()
            && (!Path::new(word_folder).is_absolute()
                || word_folder.chars().any(invalid_field_character))
        {
            return Err(Error::InvalidGuardFolder);
        }
        let id = match id {
            Some(id) => {
                if self.connection.execute(
                    "UPDATE guard_preset SET on_duty = ?1, relieved = ?2, relieving = ?3, word_folder = ?4 WHERE id = ?5",
                    params![details.on_duty, details.relieved, details.relieving, word_folder, id],
                )? == 0
                {
                    return Err(Error::MissingGuardPreset);
                }
                id
            }
            None => self.connection.query_row(
                "INSERT INTO guard_preset (on_duty, relieved, relieving, word_folder)
                 VALUES (?1, ?2, ?3, ?4) RETURNING id",
                params![
                    details.on_duty,
                    details.relieved,
                    details.relieving,
                    word_folder
                ],
                |row| row.get(0),
            )?,
        };
        Ok(GuardPreset {
            id,
            details,
            word_folder: word_folder.to_owned(),
        })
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

    /// Save the effective names for one shift. A preset's folder is copied when
    /// the preset is applied, so editing a preset cannot revise a saved shift.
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
            "INSERT INTO shift_guards (shift_date, shift_code, on_duty, relieved, relieving, preset_id, word_folder)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (shift_date, shift_code) DO UPDATE SET
               on_duty = excluded.on_duty, relieved = excluded.relieved, relieving = excluded.relieving,
               preset_id = excluded.preset_id, word_folder = excluded.word_folder",
            params![shift.date().to_string(), shift.code(), details.on_duty, details.relieved,
                details.relieving, preset_id, word_folder],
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
            "SELECT on_duty, relieved, relieving, preset_id, word_folder
         FROM shift_guards WHERE shift_date = ?1 AND shift_code = ?2",
            params![shift.date().to_string(), shift.code()],
            |row| {
                Ok(ShiftGuards {
                    details: GuardDetails::from_row(row, 0)?,
                    preset_id: row.get(3)?,
                    word_folder: row.get(4)?,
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
    fn upgrades_version_five_and_keeps_existing_shift_records() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        {
            let log = ShiftLog::open(&database).unwrap();
            log.record(shift, "Sample activity").unwrap();
            log.connection
                .execute_batch(
                    "DROP TABLE imported_report; DROP TABLE shift_guards; DROP TABLE guard_preset; PRAGMA user_version = 5;",
                )
                .unwrap();
        }
        let log = ShiftLog::open(&database).unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].message, "Sample activity");
        assert!(!log.shift_guards(shift).unwrap().saved);
        assert!(log.guard_presets().unwrap().is_empty());
    }
}
