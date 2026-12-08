use crate::dto::{ShiftKey, ShiftView};
use crate::runtime::run_with_log;
use crate::state::AppState;
use crate::views::shift_view;
use frontdesk_core::Shift;
use tauri::State;

#[tauri::command]
pub(crate) async fn load_shift(
    date: Option<String>,
    code: Option<u8>,
    state: State<'_, AppState>,
) -> Result<ShiftView, String> {
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let shift = match (date, code) {
            (Some(date), Some(code)) => {
                Shift::parse(&date, code).map_err(|error| error.to_string())?
            }
            (None, None) => log
                .active_shift()
                .map_err(|error| format!("Could not load the selected shift: {error}"))?,
            _ => return Err("Provide both a shift date and code, or neither.".to_owned()),
        };
        shift_view(&log, shift)
    })
    .await
}

#[tauri::command]
pub(crate) async fn select_shift(
    date: String,
    code: u8,
    state: State<'_, AppState>,
) -> Result<ShiftView, String> {
    let shift = Shift::parse(&date, code).map_err(|error| error.to_string())?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let view = shift_view(&log, shift)?;
        log.set_active_shift(Some(shift))
            .map_err(|error| format!("Could not select shift: {error}"))?;
        Ok(view)
    })
    .await
}

#[tauri::command]
pub(crate) async fn follow_today(state: State<'_, AppState>) -> Result<ShiftView, String> {
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let shift = Shift::current();
        let view = shift_view(&log, shift)?;
        log.set_active_shift(None)
            .map_err(|error| format!("Could not follow today's shift: {error}"))?;
        Ok(view)
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_shift_draft(
    shift: ShiftKey,
    draft: frontdesk_core::ShiftDraft,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let shift = shift.parse()?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        log.save_shift_draft(shift, &draft)
            .map_err(|error| format!("Could not save your draft: {error}"))
    })
    .await
}

#[tauri::command]
pub(crate) async fn probe_active_shift(
    displayed_date: String,
    displayed_code: u8,
    state: State<'_, AppState>,
) -> Result<Option<ShiftView>, String> {
    let displayed =
        Shift::parse(&displayed_date, displayed_code).map_err(|error| error.to_string())?;
    let path = state.database_path.clone();
    run_with_log(path, move |log| {
        let active = log
            .active_shift()
            .map_err(|error| format!("Could not check the active shift: {error}"))?;
        if active == displayed {
            Ok(None)
        } else {
            shift_view(&log, active).map(Some)
        }
    })
    .await
}
