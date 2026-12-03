#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod build_info;
mod commands;
mod dto;
mod reports_session;
mod runtime;
mod state;
mod updates;
mod views;

use commands::AppState;
use tauri::{LogicalSize, Manager};

fn main() {
    let mut quick_capture = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--quick-capture" => quick_capture = true,
            "--help" | "-h" => {
                write_cli(
                    "stdout",
                    "Usage: frontdesk-desktop [--quick-capture | --version]\n",
                );
                return;
            }
            "--version" | "-v" => {
                write_cli(
                    "stdout",
                    &format!("frontdesk-desktop {}\n", env!("CARGO_PKG_VERSION")),
                );
                return;
            }
            _ => {
                write_cli(
                    "stderr",
                    &format!("Unknown argument: {argument}. Use --help for usage.\n"),
                );
                std::process::exit(2);
            }
        }
    }

    if let Err(error) = run(quick_capture) {
        log::error!("FrontDesk startup failed: {error}");
        write_cli("stderr", &format!("FrontDesk startup failed: {error}\n"));
        std::process::exit(1);
    }
}

fn write_cli(stream: &str, message: &str) {
    enable_cli_streams();
    use std::io::Write;
    let result = match stream {
        "stdout" => std::io::stdout().lock().write_all(message.as_bytes()),
        _ => std::io::stderr().lock().write_all(message.as_bytes()),
    };
    if let Err(error) = result {
        log::error!("Could not write command line output: {error}");
    }
}

#[cfg(target_os = "windows")]
fn enable_cli_streams() {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const STD_OUTPUT_HANDLE: u32 = (-11_i32) as u32;
    const STD_ERROR_HANDLE: u32 = (-12_i32) as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
        fn GetStdHandle(kind: u32) -> Handle;
        fn SetStdHandle(kind: u32, handle: Handle) -> i32;
    }

    // Release builds use the Windows GUI subsystem, so attach the CLI parent
    // when one exists while preserving redirected handles used by packagers.
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
        let stderr = GetStdHandle(STD_ERROR_HANDLE);
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        if !stdout.is_null() {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, stdout);
        }
        if !stderr.is_null() {
            let _ = SetStdHandle(STD_ERROR_HANDLE, stderr);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn enable_cli_streams() {}

fn run(quick_capture: bool) -> Result<(), Box<dyn std::error::Error>> {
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
            if quick_capture {
                let window = app.get_webview_window("main").ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "The primary window is missing",
                    )
                })?;
                window.set_min_size(Some(LogicalSize::new(360.0, 300.0)))?;
                window.set_size(LogicalSize::new(500.0, 340.0))?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            updates::check_desktop_update,
            updates::install_desktop_update,
            commands::get_app_info,
            commands::open_full_log,
            commands::load_shift,
            commands::select_shift,
            commands::follow_today,
            commands::probe_active_shift,
            commands::record_activity,
            commands::edit_activity,
            commands::delete_activity,
            commands::add_note,
            commands::edit_note,
            commands::delete_note,
            commands::save_template,
            commands::delete_template,
            commands::refresh_report,
            commands::list_publication_jobs,
            commands::export_word_report,
            commands::export_pdf_report,
            commands::generate_and_publish_report,
            commands::publish_word_report,
            commands::retry_publication_job,
            commands::search_history,
            commands::get_history_detail
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
