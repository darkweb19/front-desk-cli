use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Error, Shift, ShiftLog};

/// Unfinished editor state belongs to a specific shift, not the activity log.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShiftDraft {
    pub activity: String,
    pub time: String,
    pub note: String,
    pub template_name: String,
    pub template_message: String,
    pub edit: Option<DraftEdit>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftEdit {
    pub kind: DraftEditKind,
    pub id: i64,
    pub message: String,
    pub time: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DraftEditKind {
    Activity,
    Note,
    Template,
}

impl ShiftLog {
    pub fn shift_draft(&self, shift: Shift) -> Result<ShiftDraft, Error> {
        let content: Option<String> = self
            .connection
            .query_row(
                "SELECT content FROM shift_draft WHERE shift_date = ?1 AND shift_code = ?2",
                params![shift.date().to_string(), shift.code()],
                |row| row.get(0),
            )
            .optional()?;
        content
            .map(|value| serde_json::from_str(&value).map_err(Error::DraftData))
            .transpose()
            .map(|draft| draft.unwrap_or_default())
    }

    pub fn save_shift_draft(&self, shift: Shift, draft: &ShiftDraft) -> Result<(), Error> {
        if *draft == ShiftDraft::default() {
            self.connection.execute(
                "DELETE FROM shift_draft WHERE shift_date = ?1 AND shift_code = ?2",
                params![shift.date().to_string(), shift.code()],
            )?;
        } else {
            let content = serde_json::to_string(draft).map_err(Error::DraftData)?;
            self.connection.execute(
                "INSERT INTO shift_draft (shift_date, shift_code, content) VALUES (?1, ?2, ?3)
                 ON CONFLICT(shift_date, shift_code) DO UPDATE SET content = excluded.content",
                params![shift.date().to_string(), shift.code(), content],
            )?;
        }
        Ok(())
    }

    /// Commit a finished entry and clear only its editor in one transaction.
    pub fn with_shift_draft<T>(
        &self,
        shift: Shift,
        draft: &ShiftDraft,
        operation: impl FnOnce(&Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        self.save_shift_draft(shift, draft)?;
        let result = operation(self)?;
        transaction.commit()?;
        Ok(result)
    }

    fn shift_editing_template(&self, id: i64) -> Result<Option<Shift>, Error> {
        let mut statement = self.connection.prepare(
            "SELECT shift_date, shift_code, content FROM shift_draft ORDER BY shift_date, shift_code",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let draft: ShiftDraft =
                serde_json::from_str(&row.get::<_, String>(2)?).map_err(Error::DraftData)?;
            if draft
                .edit
                .is_some_and(|edit| edit.kind == DraftEditKind::Template && edit.id == id)
            {
                return Ok(Some(Shift::parse(&row.get::<_, String>(0)?, row.get(1)?)?));
            }
        }
        Ok(None)
    }

    /// Keep edits on other shifts when a template is deleted in the desktop.
    pub fn delete_template_preserving_drafts(&self, id: i64) -> Result<(), Error> {
        if let Some(shift) = self.shift_editing_template(id)? {
            return Err(Error::TemplateHasDraft {
                date: shift.date().to_string(),
                code: shift.code(),
            });
        }
        self.delete_template(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_stay_with_their_shift_across_selection_and_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let first = Shift::parse("2026-12-08", 2).unwrap();
        let second = Shift::parse("2026-12-08", 3).unwrap();
        let first_draft = ShiftDraft {
            activity: "unfinished activity".into(),
            time: "14:".into(),
            note: "unfinished note".into(),
            template_name: "unfinished name".into(),
            template_message: "unfinished template".into(),
            edit: Some(DraftEdit {
                kind: DraftEditKind::Activity,
                id: 42,
                message: "unfinished edit".into(),
                time: "bad time".into(),
                name: String::new(),
            }),
        };
        {
            let log = ShiftLog::open(&path).unwrap();
            log.save_shift_draft(first, &first_draft).unwrap();
            log.set_active_shift(Some(second)).unwrap();
            log.save_shift_draft(
                second,
                &ShiftDraft {
                    activity: "other".into(),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(log.activities(first).unwrap().is_empty());
        }
        let log = ShiftLog::open(&path).unwrap();
        assert_eq!(log.active_shift().unwrap(), second);
        assert_eq!(log.shift_draft(first).unwrap(), first_draft);
        assert_eq!(log.shift_draft(second).unwrap().activity, "other");
        log.set_active_shift(None).unwrap();
        assert_eq!(log.shift_draft(first).unwrap(), first_draft);
        log.save_shift_draft(second, &ShiftDraft::default())
            .unwrap();
        assert_eq!(log.shift_draft(second).unwrap(), ShiftDraft::default());
    }

    #[test]
    fn entry_and_draft_update_commit_or_roll_back_together() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let shift = Shift::parse("2026-12-08", 2).unwrap();
        let draft = ShiftDraft {
            activity: "unfinished".into(),
            note: "keep this".into(),
            ..Default::default()
        };
        log.save_shift_draft(shift, &draft).unwrap();
        let remaining = ShiftDraft {
            activity: String::new(),
            ..draft.clone()
        };

        let result = log.with_shift_draft(shift, &remaining, |log| {
            log.record(shift, "temporary")?;
            Err::<(), _>(Error::EmptyMessage)
        });
        assert!(matches!(result, Err(Error::EmptyMessage)));
        assert!(log.activities(shift).unwrap().is_empty());
        assert_eq!(log.shift_draft(shift).unwrap(), draft);

        log.with_shift_draft(shift, &remaining, |log| log.record(shift, "finished"))
            .unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].message, "finished");
        assert_eq!(log.shift_draft(shift).unwrap(), remaining);
    }

    #[test]
    fn upgrades_version_four_without_changing_existing_data() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("frontdesk.sqlite3");
        let shift = Shift::parse("2026-12-08", 2).unwrap();
        {
            let log = ShiftLog::open(&path).unwrap();
            log.record(shift, "existing").unwrap();
            log.connection
                .execute_batch(
                    "DROP TABLE shift_weather;
                     DROP TABLE imported_report; DROP TABLE shift_guards; DROP TABLE guard_preset;
                     DROP TABLE guard_profile;
                     DROP TABLE shift_draft; PRAGMA user_version = 4;",
                )
                .unwrap();
        }
        let log = ShiftLog::open(path).unwrap();
        assert_eq!(log.activities(shift).unwrap()[0].message, "existing");
        assert_eq!(log.shift_draft(shift).unwrap(), ShiftDraft::default());
    }

    #[test]
    fn deleting_a_shared_template_preserves_an_edit_on_another_shift() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let first = Shift::parse("2026-12-08", 2).unwrap();
        let second = Shift::parse("2026-12-08", 3).unwrap();
        log.save_template(None, "Template", "Original").unwrap();
        let id = log.templates().unwrap()[0].id;
        let edit = ShiftDraft {
            edit: Some(DraftEdit {
                kind: DraftEditKind::Template,
                id,
                message: "In progress".into(),
                name: "Template".into(),
                time: String::new(),
            }),
            ..Default::default()
        };
        log.save_shift_draft(first, &edit).unwrap();
        let result = log.with_shift_draft(second, &ShiftDraft::default(), |log| {
            log.delete_template_preserving_drafts(id)
        });
        assert!(matches!(result, Err(Error::TemplateHasDraft { .. })));
        assert_eq!(log.shift_draft(first).unwrap(), edit);
        assert_eq!(log.templates().unwrap().len(), 1);
        log.with_shift_draft(first, &ShiftDraft::default(), |log| {
            log.delete_template_preserving_drafts(id)
        })
        .unwrap();
        assert!(log.templates().unwrap().is_empty());
        assert_eq!(log.shift_draft(first).unwrap(), ShiftDraft::default());
    }
}
