use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use frontdesk_core::{Activity, Shift, ShiftLog, default_database_path};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{ActivityRow, AppWindow};

struct DisplayActivity {
    time: String,
    message: String,
}

struct DisplayShift {
    label: String,
    activities: Vec<DisplayActivity>,
}

enum Command {
    Load,
    Record(String),
}

enum Response {
    Loaded(Result<DisplayShift, String>),
    Saved(DisplayShift),
    SavedRefreshFailed(String),
    NotSaved(String),
}

fn open_log() -> Result<ShiftLog, String> {
    let path = default_database_path()
        .map_err(|error| format!("Could not find local activity storage: {error}"))?;
    ShiftLog::open(path).map_err(|error| format!("Could not open local activity storage: {error}"))
}

fn display_shift(log: &ShiftLog, shift: Shift) -> Result<DisplayShift, String> {
    let activities = log
        .activities(shift)
        .map_err(|error| format!("Could not load saved activities: {error}"))?
        .into_iter()
        .map(|activity: Activity| DisplayActivity {
            time: activity.toronto_time(),
            message: activity.message,
        })
        .collect();
    Ok(DisplayShift {
        label: format!(
            "{}  /  Shift {}",
            shift.date().format("%b %-d, %Y"),
            shift.code()
        ),
        activities,
    })
}

fn load() -> Result<DisplayShift, String> {
    display_shift(&open_log()?, Shift::current())
}

fn record(message: &str) -> Response {
    let log = match open_log() {
        Ok(log) => log,
        Err(error) => return Response::NotSaved(error),
    };
    record_to_log(&log, Shift::current(), message)
}

fn record_to_log(log: &ShiftLog, shift: Shift, message: &str) -> Response {
    if let Err(error) = log.record(shift, message) {
        return Response::NotSaved(format!("Could not save activity: {error}"));
    }
    // A failed refresh is distinct from a failed save: retrying the save could
    // otherwise create a duplicate entry that was already committed.
    match display_shift(log, shift) {
        Ok(shift) => Response::Saved(shift),
        Err(error) => Response::SavedRefreshFailed(error),
    }
}

fn apply_shift(ui: &AppWindow, shift: DisplayShift) {
    ui.set_shift_label(shift.label.into());
    let rows = shift
        .activities
        .into_iter()
        .map(|activity| ActivityRow {
            time: activity.time.into(),
            message: activity.message.into(),
        })
        .collect::<Vec<_>>();
    ui.set_activities(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_load_failed(false);
}

fn apply_response(ui: &AppWindow, response: Response) {
    ui.set_busy(false);
    match response {
        Response::Loaded(Ok(shift)) => {
            apply_shift(ui, shift);
            ui.set_error_message(SharedString::default());
            ui.set_can_reload(false);
            ui.set_status("Activities saved on this device".into());
            ui.invoke_focus_capture();
        }
        Response::Loaded(Err(error)) => {
            ui.set_activities(ModelRc::default());
            ui.set_load_failed(true);
            ui.set_error_message(error.into());
            ui.set_can_reload(true);
            ui.set_status("Could not load activities".into());
            ui.invoke_focus_capture();
        }
        Response::Saved(shift) => {
            ui.set_draft(SharedString::default());
            apply_shift(ui, shift);
            ui.set_error_message(SharedString::default());
            ui.set_can_reload(false);
            ui.set_status("Activity saved".into());
            ui.invoke_focus_capture();
        }
        Response::SavedRefreshFailed(error) => {
            ui.set_draft(SharedString::default());
            ui.set_activities(ModelRc::default());
            ui.set_load_failed(true);
            ui.set_error_message(
                format!("Activity saved. {error} Reload the log to try again.").into(),
            );
            ui.set_can_reload(true);
            ui.set_status("Activity saved; log not refreshed".into());
            ui.invoke_focus_capture();
        }
        Response::NotSaved(error) => {
            ui.set_error_message(format!("{error} Your text is still here.").into());
            ui.set_can_reload(true);
            ui.set_status("Activity not saved".into());
            ui.invoke_focus_capture();
        }
    }
}

fn start_worker(ui: &AppWindow) -> Sender<Command> {
    let (sender, receiver) = mpsc::channel();
    let weak = ui.as_weak();
    thread::spawn(move || {
        while let Ok(command) = receiver.recv() {
            let response = match command {
                Command::Load => Response::Loaded(load()),
                Command::Record(message) => record(&message),
            };
            let weak = weak.clone();
            if slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply_response(&ui, response);
                }
            })
            .is_err()
            {
                break;
            }
        }
    });
    sender
}

fn queue(ui: &AppWindow, sender: &Sender<Command>, command: Command, status: &str) {
    ui.set_busy(true);
    ui.set_error_message(SharedString::default());
    ui.set_status(status.into());
    if sender.send(command).is_err() {
        ui.set_busy(false);
        ui.set_error_message("Activity storage stopped responding. Close and reopen Shift Log. Your text is still here.".into());
        ui.set_can_reload(false);
        ui.set_status("Storage unavailable".into());
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let ui = AppWindow::new()?;
    let sender = start_worker(&ui);

    let weak = ui.as_weak();
    let submit_sender = sender.clone();
    ui.on_submit(move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_busy() {
            return;
        }
        let draft = ui.get_draft().to_string();
        let message = draft.trim();
        if message.is_empty() {
            ui.set_error_message("Enter an activity before saving.".into());
            ui.set_can_reload(false);
            ui.invoke_focus_capture();
            return;
        }
        queue(
            &ui,
            &submit_sender,
            Command::Record(message.into()),
            "Saving activity…",
        );
    });

    let weak = ui.as_weak();
    let reload_sender = sender.clone();
    ui.on_reload(move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_busy()
        {
            queue(&ui, &reload_sender, Command::Load, "Loading activities…");
        }
    });

    queue(&ui, &sender, Command::Load, "Loading activities…");
    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_returns_a_toronto_timeline_and_persists_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("activities.sqlite3");
        let log = ShiftLog::open(&path).unwrap();
        let shift = Shift::for_instant("2026-08-15T14:00:00Z".parse().unwrap());

        let first = match record_to_log(&log, shift, "Checked the lobby") {
            Response::Saved(view) => view,
            _ => panic!("capture should succeed and refresh"),
        };
        assert_eq!(first.label, "Aug 15, 2026  /  Shift 2");
        assert_eq!(first.activities[0].message, "Checked the lobby");
        assert_eq!(first.activities[0].time.len(), 5);

        assert!(matches!(
            record_to_log(&log, shift, "  "),
            Response::NotSaved(_)
        ));
        let second = match record_to_log(&log, shift, "Received a package") {
            Response::Saved(view) => view,
            _ => panic!("second capture should succeed and refresh"),
        };
        let messages: Vec<_> = second
            .activities
            .iter()
            .map(|row| row.message.as_str())
            .collect();
        assert_eq!(messages, ["Checked the lobby", "Received a package"]);
        drop(log);
        let reopened = ShiftLog::open(path).unwrap();
        assert_eq!(reopened.activities(shift).unwrap().len(), 2);
    }
}
