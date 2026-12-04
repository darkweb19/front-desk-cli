use crate::dto::{MutationResult, ShiftKey};
use crate::runtime::run_with_log;
use crate::state::AppState;
use crate::views::shift_view;
use frontdesk_core::{Shift, ShiftLog};
use tauri::State;

#[tauri::command]
pub(crate) async fn record_activity(
    shift: ShiftKey,
    message: String,
    time: Option<String>,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            record_activity_on_shift(&log, shift, &message, time.as_deref())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn edit_activity(
    shift: ShiftKey,
    id: i64,
    message: String,
    time: Option<String>,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            let occurred_at = time
                .as_deref()
                .filter(|time| !time.trim().is_empty())
                .map(|time| {
                    shift
                        .parse_activity_time(time.trim())
                        .map_err(|error| format!("Invalid activity time: {error}"))
                })
                .transpose()?;
            log.edit_activity(shift, id, occurred_at, &message)
                .map_err(|error| format!("Could not update activity: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_activity(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_activity(shift, id)
                .map_err(|error| format!("Could not delete activity: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn add_note(
    shift: ShiftKey,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.add_note(shift, &message)
                .map_err(|error| format!("Could not save note: {error}"))?;
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn edit_note(
    shift: ShiftKey,
    id: i64,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.edit_note(shift, id, &message)
                .map_err(|error| format!("Could not update note: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_note(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_note(shift, id)
                .map_err(|error| format!("Could not delete note: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_template(
    shift: ShiftKey,
    id: Option<i64>,
    name: String,
    message: String,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    if let Some(id) = id {
        ensure_valid_id(id)?;
    }
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.save_template(id, &name, &message)
                .map_err(|error| format!("Could not save template: {error}"))
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_template(
    shift: ShiftKey,
    id: i64,
    state: State<'_, AppState>,
) -> Result<MutationResult, String> {
    let shift = shift.parse()?;
    ensure_valid_id(id)?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        committed_mutation(&log, shift, || {
            log.delete_template(id)
                .map_err(|error| format!("Could not delete template: {error}"))
        })
    })
    .await
}
fn committed_mutation<F>(log: &ShiftLog, shift: Shift, commit: F) -> Result<MutationResult, String>
where
    F: FnOnce() -> Result<(), String>,
{
    commit()?;
    let (view, warning) = match shift_view(log, shift) {
        Ok(view) => (Some(view), None),
        Err(error) => (
            None,
            Some(format!(
                "Your change was saved, but the updated shift could not be loaded: {error} Reload the log before making another change."
            )),
        ),
    };
    Ok(MutationResult { view, warning })
}

fn record_activity_on_shift(
    log: &ShiftLog,
    shift: Shift,
    message: &str,
    time: Option<&str>,
) -> Result<(), String> {
    if let Some(time) = time.filter(|time| !time.trim().is_empty()) {
        let occurred_at = shift
            .parse_activity_time(time.trim())
            .map_err(|error| format!("Invalid activity time: {error}"))?;
        log.record_at(shift, occurred_at, message)
            .map_err(|error| format!("Could not save activity: {error}"))?;
    } else {
        log.record(shift, message)
            .map_err(|error| format!("Could not save activity: {error}"))?;
    }
    Ok(())
}

pub(crate) fn ensure_valid_id(id: i64) -> Result<(), String> {
    if id > 0 {
        Ok(())
    } else {
        Err("This item has an invalid ID. Reload the log and try again.".to_owned())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_activity_stays_on_the_displayed_shift_after_active_shift_changes() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let displayed = Shift::parse("2026-08-15", 2).unwrap();
        let active = Shift::parse("2026-08-16", 7).unwrap();
        log.set_active_shift(Some(active)).unwrap();

        record_activity_on_shift(&log, displayed, "Saved to displayed shift", None).unwrap();

        assert_eq!(log.activities(displayed).unwrap().len(), 1);
        assert!(log.activities(active).unwrap().is_empty());
        let view = shift_view(&log, displayed).unwrap();
        assert_eq!(view.shift.date, "2026-08-15");
        assert_eq!(view.shift.code, 2);
        assert_eq!(view.activities[0].message, "Saved to displayed shift");
    }
}
