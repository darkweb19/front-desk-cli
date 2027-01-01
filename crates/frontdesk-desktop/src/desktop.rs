use std::error::Error;

use crate::state::AppState;
use crate::window_size::{MainWindowMode, size_main_window};
use tauri::Manager;

pub(crate) fn run(quick_capture: bool) -> Result<(), Box<dyn Error>> {
    let database_path = frontdesk_core::default_database_path()?;
    let state = AppState::new(database_path, quick_capture);

    tauri::Builder::default()
        .manage(state)
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .setup(move |app| {
            let window = app.get_webview_window("main").ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "The primary window is missing",
                )
            })?;
            let mode = if quick_capture {
                MainWindowMode::QuickCapture
            } else {
                MainWindowMode::FullLog
            };
            size_main_window(&window, mode)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            crate::updates::check_desktop_update,
            crate::updates::install_desktop_update,
            crate::updates::get_installed_release,
            crate::office_setup::get_office_setup,
            crate::office_setup::install_office,
            crate::commands::app::get_app_info,
            crate::commands::app::open_full_log,
            crate::commands::backup::export_backup,
            crate::commands::backup::restore_backup,
            crate::commands::guards::list_guard_profiles,
            crate::commands::guards::create_guard_profile,
            crate::commands::guards::list_guard_presets,
            crate::commands::guards::save_profile_guard_preset,
            crate::commands::guards::delete_guard_preset,
            crate::commands::guards::get_shift_guards,
            crate::commands::guards::save_shift_guards,
            crate::commands::shifts::load_shift,
            crate::commands::shifts::select_shift,
            crate::commands::shifts::follow_today,
            crate::commands::shifts::probe_active_shift,
            crate::commands::shifts::save_shift_draft,
            crate::commands::mutations::record_activity,
            crate::commands::mutations::edit_activity,
            crate::commands::mutations::delete_activity,
            crate::commands::mutations::add_note,
            crate::commands::mutations::edit_note,
            crate::commands::mutations::delete_note,
            crate::commands::mutations::save_template,
            crate::commands::mutations::delete_template,
            crate::commands::reports::refresh_report,
            crate::commands::reports::get_report_preview_pdf,
            crate::commands::reports::list_publication_jobs,
            crate::commands::reports::get_publication_defaults,
            crate::commands::reports::export_word_report,
            crate::commands::reports::export_pdf_report,
            crate::commands::reports::generate_and_publish_report,
            crate::commands::reports::publish_word_report,
            crate::commands::reports::publish_word_batch,
            crate::commands::reports::retry_publication_job,
            crate::commands::local_reports::find_local_reports,
            crate::commands::local_reports::import_local_report,
            crate::commands::history::search_history,
            crate::commands::history::load_history_week,
            crate::commands::history::load_week_reports,
            crate::commands::history::list_history_weeks,
            crate::commands::history::get_history_detail,
            crate::commands::history::export_history_word_report,
            crate::commands::history::export_history_pdf_report,
            crate::commands::history::publish_history_report,
            crate::commands::history::load_shift_report
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
