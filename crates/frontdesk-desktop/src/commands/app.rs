use std::sync::atomic::Ordering;

use crate::dto::AppInfo;
use crate::state::AppState;
use crate::window_size::{MainWindowMode, size_main_window};
use tauri::{State, WebviewWindow};

#[tauri::command]
pub(crate) fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        build_revision: crate::build_info::BUILD_REVISION.map(str::to_owned),
        quick_capture: state.quick_capture.load(Ordering::Relaxed),
    }
}

#[tauri::command]
pub(crate) fn open_full_log(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    size_main_window(&window, MainWindowMode::FullLog)
        .map_err(|error| format!("Could not resize the FrontDesk window: {error}"))?;
    state.quick_capture.store(false, Ordering::Relaxed);
    Ok(())
}
