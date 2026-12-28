#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod build_info;
mod cli;
mod commands;
mod desktop;
mod dto;
mod office_setup;
mod reports_session;
mod runtime;
mod state;
mod updates;
mod views;
mod window_size;
mod windows_console;

fn main() {
    cli::run();
}
