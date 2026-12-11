use frontdesk_core::{GuardDetails, GuardPreset, GuardProfile, ShiftGuards};
use tauri::State;

use crate::dto::ShiftKey;
use crate::runtime::run_with_log;
use crate::state::AppState;

#[tauri::command]
pub(crate) async fn list_guard_profiles(
    state: State<'_, AppState>,
) -> Result<Vec<GuardProfile>, String> {
    run_with_log(state.database_path.clone(), |log| {
        log.guard_profiles().map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn create_guard_profile(
    name: String,
    state: State<'_, AppState>,
) -> Result<GuardProfile, String> {
    run_with_log(state.database_path.clone(), move |log| {
        log.create_guard_profile(&name)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn list_guard_presets(
    state: State<'_, AppState>,
) -> Result<Vec<GuardPreset>, String> {
    run_with_log(state.database_path.clone(), |log| {
        log.guard_presets().map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_guard_preset(
    id: Option<i64>,
    details: GuardDetails,
    word_folder: String,
    state: State<'_, AppState>,
) -> Result<GuardPreset, String> {
    run_with_log(state.database_path.clone(), move |log| {
        log.save_guard_preset(id, &details, &word_folder)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_profile_guard_preset(
    id: Option<i64>,
    profile_id: i64,
    name: String,
    details: GuardDetails,
    word_folder: String,
    state: State<'_, AppState>,
) -> Result<GuardPreset, String> {
    run_with_log(state.database_path.clone(), move |log| {
        log.save_profile_guard_preset(id, profile_id, &name, &details, &word_folder)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn delete_guard_preset(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    run_with_log(state.database_path.clone(), move |mut log| {
        log.delete_guard_preset(id)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn get_shift_guards(
    shift: ShiftKey,
    state: State<'_, AppState>,
) -> Result<ShiftGuards, String> {
    let shift = shift.parse()?;
    run_with_log(state.database_path.clone(), move |log| {
        log.shift_guards(shift).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_shift_guards(
    shift: ShiftKey,
    details: GuardDetails,
    preset_id: Option<i64>,
    state: State<'_, AppState>,
) -> Result<ShiftGuards, String> {
    let shift = shift.parse()?;
    run_with_log(state.database_path.clone(), move |mut log| {
        log.save_shift_guards(shift, &details, preset_id)
            .map_err(|error| error.to_string())
    })
    .await
}
