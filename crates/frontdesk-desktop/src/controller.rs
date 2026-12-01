use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use frontdesk_core::{Shift, ShiftLog, default_database_path};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{AboutWindow, ActivityRow, AppWindow, NoteRow, TemplateRow};

struct DisplayActivity {
    id: String,
    time: String,
    message: String,
}

struct DisplayNote {
    id: String,
    message: String,
}

struct DisplayTemplate {
    id: String,
    name: String,
    message: String,
}

struct DisplayShift {
    shift: Shift,
    label: String,
    activities: Vec<DisplayActivity>,
    notes: Vec<DisplayNote>,
    templates: Vec<DisplayTemplate>,
}

#[derive(Clone, Copy)]
enum SavedKind {
    Activity,
    ActivityEdit,
    Note,
    NoteEdit,
    Template,
    TemplateEdit,
    Delete,
    Selection,
}

enum Mutation {
    Record {
        message: String,
        time: String,
    },
    EditActivity {
        id: String,
        message: String,
        time: String,
    },
    AddNote {
        message: String,
    },
    EditNote {
        id: String,
        message: String,
    },
    SaveTemplate {
        id: Option<String>,
        name: String,
        message: String,
    },
    Delete {
        kind: String,
        id: String,
    },
}

impl Mutation {
    fn saved_kind(&self) -> SavedKind {
        match self {
            Self::Record { .. } => SavedKind::Activity,
            Self::EditActivity { .. } => SavedKind::ActivityEdit,
            Self::AddNote { .. } => SavedKind::Note,
            Self::EditNote { .. } => SavedKind::NoteEdit,
            Self::SaveTemplate { id: None, .. } => SavedKind::Template,
            Self::SaveTemplate { id: Some(_), .. } => SavedKind::TemplateEdit,
            Self::Delete { .. } => SavedKind::Delete,
        }
    }
}

enum Command {
    // A refresh while editing keeps that editor bound to its original shift.
    Load(Option<Shift>),
    ProbeActive(Shift),
    SelectShift { date: String, code: String },
    FollowToday,
    Mutate { shift: Shift, mutation: Mutation },
}

enum Response {
    Loaded(Result<DisplayShift, String>, bool),
    Saved(SavedKind, Result<DisplayShift, String>),
    NotSaved(String),
    Probed(Shift, Option<DisplayShift>),
}

fn open_log() -> Result<ShiftLog, String> {
    let path = default_database_path()
        .map_err(|error| format!("Could not find local activity storage: {error}"))?;
    ShiftLog::open(path).map_err(|error| format!("Could not open local activity storage: {error}"))
}

fn display_shift(log: &ShiftLog, shift: Shift) -> Result<DisplayShift, String> {
    let activities = log
        .activities(shift)
        .map_err(|error| format!("Could not load activities: {error}"))?
        .into_iter()
        .map(|activity| DisplayActivity {
            id: activity.id.to_string(),
            time: activity.label_for_shift(shift),
            message: activity.message,
        })
        .collect();
    let notes = log
        .notes(shift)
        .map_err(|error| format!("Could not load handover notes: {error}"))?
        .into_iter()
        .map(|note| DisplayNote {
            id: note.id.to_string(),
            message: note.message,
        })
        .collect();
    let templates = log
        .templates()
        .map_err(|error| format!("Could not load templates: {error}"))?
        .into_iter()
        .map(|template| DisplayTemplate {
            id: template.id.to_string(),
            name: template.name,
            message: template.message,
        })
        .collect();
    Ok(DisplayShift {
        shift,
        label: format!(
            "{}  /  Shift {}",
            shift.date().format("%b %-d, %Y"),
            shift.code()
        ),
        activities,
        notes,
        templates,
    })
}

fn parse_id(id: &str) -> Result<i64, String> {
    id.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| "This item has an invalid ID. Reload the log and try again.".to_owned())
}

fn perform(log: &ShiftLog, shift: Shift, mutation: &Mutation) -> Result<(), String> {
    match mutation {
        Mutation::Record { message, time } => {
            if time.trim().is_empty() {
                log.record(shift, message)
                    .map_err(|error| format!("Could not save activity: {error}"))?;
            } else {
                let occurred = shift
                    .parse_activity_time(time.trim())
                    .map_err(|error| format!("Invalid activity time: {error}"))?;
                log.record_at(shift, occurred, message)
                    .map_err(|error| format!("Could not save activity: {error}"))?;
            }
        }
        Mutation::EditActivity { id, message, time } => {
            let occurred = if time.trim().is_empty() {
                None
            } else {
                Some(
                    shift
                        .parse_activity_time(time.trim())
                        .map_err(|error| format!("Invalid activity time: {error}"))?,
                )
            };
            log.edit_activity(shift, parse_id(id)?, occurred, message)
                .map_err(|error| format!("Could not update activity: {error}"))?;
        }
        Mutation::AddNote { message } => {
            log.add_note(shift, message)
                .map_err(|error| format!("Could not save note: {error}"))?;
        }
        Mutation::EditNote { id, message } => {
            log.edit_note(shift, parse_id(id)?, message)
                .map_err(|error| format!("Could not update note: {error}"))?;
        }
        Mutation::SaveTemplate { id, name, message } => {
            let id = id.as_deref().map(parse_id).transpose()?;
            log.save_template(id, name, message)
                .map_err(|error| format!("Could not save template: {error}"))?;
        }
        Mutation::Delete { kind, id } => {
            let id = parse_id(id)?;
            match kind.as_str() {
                "activity" => log.delete_activity(shift, id),
                "note" => log.delete_note(shift, id),
                "template" => log.delete_template(id),
                _ => return Err("Unknown item type. Reload the log and try again.".to_owned()),
            }
            .map_err(|error| format!("Could not delete {kind}: {error}"))?;
        }
    }
    Ok(())
}

fn run_command(log: &ShiftLog, command: Command) -> Response {
    match command {
        Command::Load(shift) => {
            let update_picker = shift.is_none();
            let shift = shift.map(Ok).unwrap_or_else(|| log.active_shift());
            let view = shift
                .map_err(|error| format!("Could not load the selected shift: {error}"))
                .and_then(|shift| display_shift(log, shift));
            Response::Loaded(view, update_picker)
        }
        Command::ProbeActive(displayed) => {
            let changed = log
                .active_shift()
                .ok()
                .filter(|shift| *shift != displayed)
                .and_then(|shift| display_shift(log, shift).ok());
            Response::Probed(displayed, changed)
        }
        Command::SelectShift { date, code } => {
            let code = code.trim().parse::<u8>().ok().filter(|code| *code <= 9);
            let shift = code
                .ok_or_else(|| "Shift code must be one digit from 0 to 9.".to_owned())
                .and_then(|code| {
                    Shift::parse(date.trim(), code)
                        .map_err(|error| format!("Invalid shift: {error}"))
                });
            match shift.and_then(|shift| {
                log.set_active_shift(Some(shift))
                    .map_err(|error| format!("Could not select shift: {error}"))?;
                Ok(shift)
            }) {
                Ok(shift) => Response::Saved(SavedKind::Selection, display_shift(log, shift)),
                Err(error) => Response::NotSaved(error),
            }
        }
        Command::FollowToday => match log.set_active_shift(None) {
            Ok(()) => {
                let view = log
                    .active_shift()
                    .map_err(|error| format!("Could not load today's shift: {error}"))
                    .and_then(|shift| display_shift(log, shift));
                Response::Saved(SavedKind::Selection, view)
            }
            Err(error) => Response::NotSaved(format!("Could not follow today's shift: {error}")),
        },
        Command::Mutate { shift, mutation } => {
            let kind = mutation.saved_kind();
            match perform(log, shift, &mutation) {
                Ok(()) => Response::Saved(kind, display_shift(log, shift)),
                Err(error) => Response::NotSaved(error),
            }
        }
    }
}

fn apply_shift(ui: &AppWindow, shift: DisplayShift, update_picker: bool) {
    ui.set_displayed_date(shift.shift.date().to_string().into());
    ui.set_displayed_code(shift.shift.code().to_string().into());
    if update_picker {
        ui.set_shift_date(shift.shift.date().to_string().into());
        ui.set_shift_code(shift.shift.code().to_string().into());
    }
    ui.set_shift_label(shift.label.into());
    ui.set_activities(ModelRc::from(Rc::new(VecModel::from(
        shift
            .activities
            .into_iter()
            .map(|activity| ActivityRow {
                id: activity.id.into(),
                time: activity.time.into(),
                message: activity.message.into(),
            })
            .collect::<Vec<_>>(),
    ))));
    ui.set_notes(ModelRc::from(Rc::new(VecModel::from(
        shift
            .notes
            .into_iter()
            .map(|note| NoteRow {
                id: note.id.into(),
                message: note.message.into(),
            })
            .collect::<Vec<_>>(),
    ))));
    ui.set_templates(ModelRc::from(Rc::new(VecModel::from(
        shift
            .templates
            .into_iter()
            .map(|template| TemplateRow {
                id: template.id.into(),
                name: template.name.into(),
                message: template.message.into(),
            })
            .collect::<Vec<_>>(),
    ))));
    ui.set_view_ready(true);
}

fn clear_saved_draft(ui: &AppWindow, kind: SavedKind) {
    let empty = SharedString::default();
    match kind {
        SavedKind::Activity => {
            ui.set_draft(empty.clone());
            ui.set_draft_time(empty);
        }
        SavedKind::ActivityEdit => {
            ui.set_activity_edit_id(empty.clone());
            ui.set_activity_edit_message(empty.clone());
            ui.set_activity_edit_time(empty);
        }
        SavedKind::Note => ui.set_note_draft(empty),
        SavedKind::NoteEdit => {
            ui.set_note_edit_id(empty.clone());
            ui.set_note_edit_message(empty);
        }
        SavedKind::Template => {
            ui.set_template_name(empty.clone());
            ui.set_template_message(empty);
        }
        SavedKind::TemplateEdit => {
            ui.set_template_edit_id(empty.clone());
            ui.set_template_edit_name(empty.clone());
            ui.set_template_edit_message(empty);
        }
        SavedKind::Delete => {
            ui.set_delete_id(empty.clone());
            ui.set_delete_kind(empty.clone());
            ui.set_delete_label(empty);
        }
        SavedKind::Selection => {}
    }
}

fn saved_label(kind: SavedKind) -> &'static str {
    match kind {
        SavedKind::Activity => "Activity saved",
        SavedKind::ActivityEdit => "Activity updated",
        SavedKind::Note => "Note saved",
        SavedKind::NoteEdit => "Note updated",
        SavedKind::Template => "Template saved",
        SavedKind::TemplateEdit => "Template updated",
        SavedKind::Delete => "Item deleted",
        SavedKind::Selection => "Shift selection saved",
    }
}

fn apply_response(ui: &AppWindow, response: Response) {
    if !matches!(response, Response::Probed(..)) {
        ui.set_busy(false);
    }
    match response {
        Response::Probed(previous, Some(shift)) => {
            if can_follow_automatically(ui) && displayed_shift(ui) == Some(previous) {
                apply_shift(ui, shift, true);
                ui.set_status("Active shift updated".into());
            }
        }
        Response::Probed(_, None) => {}
        Response::Loaded(Ok(shift), update_picker) => {
            apply_shift(ui, shift, update_picker);
            ui.set_error_message(SharedString::default());
            ui.set_can_reload(false);
            ui.set_status("Activities saved on this device".into());
            if ui.get_view() == 0 || ui.get_quick_capture() {
                ui.invoke_focus_capture();
            }
        }
        Response::Loaded(Err(error), _) => {
            // Leave old rows and all unsaved fields intact, but disable mutations
            // until a refresh succeeds so stale data is never presented as current.
            ui.set_view_ready(false);
            ui.set_error_message(format!("{error} Reload the log to try again.").into());
            ui.set_can_reload(true);
            ui.set_status("Could not load the log".into());
        }
        Response::Saved(kind, refreshed) => {
            // Once a mutation has committed it must not be offered for retry,
            // even if reading the updated view subsequently fails.
            clear_saved_draft(ui, kind);
            let label = saved_label(kind);
            match refreshed {
                Ok(shift) => {
                    apply_shift(ui, shift, matches!(kind, SavedKind::Selection));
                    ui.set_error_message(SharedString::default());
                    ui.set_can_reload(false);
                    ui.set_status(label.into());
                    if matches!(kind, SavedKind::Activity) {
                        ui.invoke_focus_capture();
                    }
                }
                Err(error) => {
                    ui.set_view_ready(false);
                    ui.set_error_message(
                        format!("{label}. {error} Reload the log to try again.").into(),
                    );
                    ui.set_can_reload(true);
                    ui.set_status(format!("{label}; log not refreshed").into());
                }
            }
        }
        Response::NotSaved(error) => {
            ui.set_error_message(format!("{error} Your unsaved text is still here.").into());
            ui.set_can_reload(true);
            ui.set_status("Change not saved".into());
        }
    }
}

fn start_worker(ui: &AppWindow) -> Sender<Command> {
    let (sender, receiver) = mpsc::channel();
    let weak = ui.as_weak();
    thread::spawn(move || {
        while let Ok(command) = receiver.recv() {
            let response = match open_log() {
                Ok(log) => run_command(&log, command),
                Err(error) => match command {
                    Command::Load(shift) => Response::Loaded(Err(error), shift.is_none()),
                    Command::ProbeActive(shift) => Response::Probed(shift, None),
                    _ => Response::NotSaved(error),
                },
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
        ui.set_error_message("Activity storage stopped responding. Close and reopen Shift Log. Your unsaved text is still here.".into());
        ui.set_can_reload(false);
        ui.set_status("Storage unavailable".into());
    }
}

fn displayed_shift(ui: &AppWindow) -> Option<Shift> {
    let code = ui.get_displayed_code().parse::<u8>().ok()?;
    Shift::parse(&ui.get_displayed_date(), code).ok()
}

fn queue_mutation(ui: &AppWindow, sender: &Sender<Command>, mutation: Mutation) {
    if ui.get_busy() || !ui.get_view_ready() {
        return;
    }
    let Some(shift) = displayed_shift(ui) else {
        return;
    };
    queue(ui, sender, Command::Mutate { shift, mutation }, "Saving…");
}

fn editor_open(ui: &AppWindow) -> bool {
    !ui.get_activity_edit_id().is_empty()
        || !ui.get_note_edit_id().is_empty()
        || !ui.get_template_edit_id().is_empty()
        || !ui.get_delete_id().is_empty()
}

// Auto-follow never moves a partially written entry or an open editor to a
// different shift. Once the user finishes it, the next probe can switch views.
fn can_follow_automatically(ui: &AppWindow) -> bool {
    !ui.get_busy()
        && ui.get_view_ready()
        && !editor_open(ui)
        && ui.get_draft().is_empty()
        && ui.get_draft_time().is_empty()
        && ui.get_note_draft().is_empty()
        && ui.get_template_name().is_empty()
        && ui.get_template_message().is_empty()
        && ui.get_shift_date() == ui.get_displayed_date()
        && ui.get_shift_code() == ui.get_displayed_code()
}

pub fn run(quick_capture: bool) -> Result<(), Box<dyn std::error::Error>> {
    let ui = AppWindow::new()?;
    ui.set_quick_capture(quick_capture);
    let sender = start_worker(&ui);

    macro_rules! mutation_callback {
        ($register:ident, |$ui:ident| $mutation:expr) => {{
            let weak = ui.as_weak();
            let sender = sender.clone();
            ui.$register(move || {
                let Some($ui) = weak.upgrade() else { return };
                let mutation = $mutation;
                queue_mutation(&$ui, &sender, mutation);
            });
        }};
    }
    mutation_callback!(on_submit, |ui| Mutation::Record {
        message: ui.get_draft().to_string(),
        time: ui.get_draft_time().to_string()
    });
    mutation_callback!(on_save_activity_edit, |ui| Mutation::EditActivity {
        id: ui.get_activity_edit_id().to_string(),
        message: ui.get_activity_edit_message().to_string(),
        time: ui.get_activity_edit_time().to_string()
    });
    mutation_callback!(on_add_note, |ui| Mutation::AddNote {
        message: ui.get_note_draft().to_string()
    });
    mutation_callback!(on_save_note_edit, |ui| Mutation::EditNote {
        id: ui.get_note_edit_id().to_string(),
        message: ui.get_note_edit_message().to_string()
    });
    mutation_callback!(on_add_template, |ui| Mutation::SaveTemplate {
        id: None,
        name: ui.get_template_name().to_string(),
        message: ui.get_template_message().to_string()
    });
    mutation_callback!(on_save_template_edit, |ui| Mutation::SaveTemplate {
        id: Some(ui.get_template_edit_id().to_string()),
        name: ui.get_template_edit_name().to_string(),
        message: ui.get_template_edit_message().to_string()
    });
    mutation_callback!(on_confirm_delete, |ui| Mutation::Delete {
        kind: ui.get_delete_kind().to_string(),
        id: ui.get_delete_id().to_string()
    });

    let weak = ui.as_weak();
    let select_sender = sender.clone();
    ui.on_select_shift(move || {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.get_busy() && !editor_open(&ui) {
            queue(
                &ui,
                &select_sender,
                Command::SelectShift {
                    date: ui.get_shift_date().to_string(),
                    code: ui.get_shift_code().to_string(),
                },
                "Opening shift…",
            );
        }
    });
    let weak = ui.as_weak();
    let today_sender = sender.clone();
    ui.on_follow_today(move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_busy()
            && !editor_open(&ui)
        {
            queue(
                &ui,
                &today_sender,
                Command::FollowToday,
                "Opening today's shift…",
            );
        }
    });
    let weak = ui.as_weak();
    let reload_sender = sender.clone();
    ui.on_reload(move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_busy()
        {
            let shift = if editor_open(&ui) {
                displayed_shift(&ui)
            } else {
                None
            };
            queue(&ui, &reload_sender, Command::Load(shift), "Loading log…");
        }
    });

    let weak = ui.as_weak();
    let reports = RefCell::new(None);
    ui.on_open_reports(move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_busy() || !ui.get_view_ready() {
            return;
        }
        let Some(shift) = displayed_shift(&ui) else {
            return;
        };
        match crate::reports::show(&mut reports.borrow_mut(), shift, ui.get_dark_mode()) {
            Ok(()) => {}
            Err(error) => {
                ui.set_error_message(format!("Could not open Reports. {error}").into());
                ui.set_status("Reports unavailable".into());
            }
        }
    });

    let weak = ui.as_weak();
    let history = RefCell::new(None);
    ui.on_open_history(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Err(error) = crate::history::show(&mut history.borrow_mut(), ui.get_dark_mode()) {
            ui.set_error_message(format!("Could not open History. {error}").into());
            ui.set_status("History unavailable".into());
        }
    });

    let about = AboutWindow::new()?;
    about.set_app_version(env!("CARGO_PKG_VERSION").into());
    let dialog = about.as_weak();
    about.on_dismiss(move || {
        if let Some(dialog) = dialog.upgrade() {
            let _ = dialog.hide();
        }
    });
    let weak = ui.as_weak();
    let dialog = about.as_weak();
    ui.on_open_about(move || {
        if let (Some(ui), Some(dialog)) = (weak.upgrade(), dialog.upgrade()) {
            dialog.set_dark_mode(ui.get_dark_mode());
            if let Err(error) = dialog.show() {
                ui.set_error_message(format!("Could not open About. {error}").into());
            }
        }
    });

    // When following today, notice a date rollover without blocking typing or
    // changing the target underneath a draft. The probe itself never runs SQL
    // on the UI thread.
    let follow_timer = slint::Timer::default();
    let weak = ui.as_weak();
    let follow_sender = sender.clone();
    follow_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(30),
        move || {
            if let Some(ui) = weak.upgrade()
                && can_follow_automatically(&ui)
                && let Some(shift) = displayed_shift(&ui)
            {
                let _ = follow_sender.send(Command::ProbeActive(shift));
            }
        },
    );
    queue(&ui, &sender, Command::Load(None), "Loading log…");
    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_keeps_drafts_and_only_follows_a_new_shift_when_idle() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, PlatformError, WindowAdapter};

        struct TestPlatform(Rc<MinimalSoftwareWindow>);
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
                Ok(self.0.clone())
            }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform(window.clone()))).unwrap();
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::PhysicalSize::new(420, 650));
        ui.show().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("data.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let next = Shift::parse("2026-08-16", 2).unwrap();
        log.record_at(
            shift,
            shift.parse_activity_time("09:00").unwrap(),
            "Checked the lobby and confirmed that the entrance was clear.",
        )
        .unwrap();
        log.add_note(shift, "Keep the side entrance locked after hours.")
            .unwrap();
        log.save_template(None, "Patrol", "Completed the evening patrol")
            .unwrap();
        apply_response(
            &ui,
            Response::Loaded(Ok(display_shift(&log, shift).unwrap()), true),
        );
        ui.set_draft("Unfinished activity".into());
        ui.set_note_draft("Unfinished note".into());
        ui.set_template_name("Unfinished template".into());
        apply_response(&ui, Response::NotSaved("Storage unavailable".into()));
        assert_eq!(ui.get_draft(), "Unfinished activity");
        assert_eq!(ui.get_note_draft(), "Unfinished note");
        assert_eq!(ui.get_template_name(), "Unfinished template");
        apply_response(
            &ui,
            Response::Probed(shift, Some(display_shift(&log, next).unwrap())),
        );
        assert_eq!(displayed_shift(&ui), Some(shift));
        apply_response(
            &ui,
            Response::Saved(SavedKind::Activity, Err("Read failed".into())),
        );
        assert_eq!(ui.get_draft(), "");
        assert_eq!(ui.get_note_draft(), "Unfinished note");
        assert!(!ui.get_view_ready());
        assert!(ui.get_error_message().contains("Activity saved"));
        apply_response(
            &ui,
            Response::Loaded(Ok(display_shift(&log, shift).unwrap()), true),
        );
        ui.set_note_draft("".into());
        ui.set_template_name("".into());
        apply_response(
            &ui,
            Response::Probed(shift, Some(display_shift(&log, next).unwrap())),
        );
        assert_eq!(displayed_shift(&ui), Some(next));
        apply_response(
            &ui,
            Response::Loaded(Ok(display_shift(&log, shift).unwrap()), true),
        );

        // Exercise populated views at minimum width as the software renderer
        // paints them. Switching tabs must keep the capture field usable.
        let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(420, 650);
        for view in [0, 1, 2, 0] {
            ui.set_view(view);
            ui.window().request_redraw();
            assert!(window.draw_if_needed(|renderer| {
                renderer.render(buffer.make_mut_slice(), 420);
            }));
        }
    }

    #[test]
    fn edits_are_scoped_and_backdated_activities_are_chronological() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("activities.sqlite3");
        let log = ShiftLog::open(&path).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let other = Shift::parse("2026-08-16", 2).unwrap();
        perform(
            &log,
            shift,
            &Mutation::Record {
                message: "Later".into(),
                time: "14:30".into(),
            },
        )
        .unwrap();
        perform(
            &log,
            shift,
            &Mutation::Record {
                message: "Earlier".into(),
                time: "09:00".into(),
            },
        )
        .unwrap();
        let rows = display_shift(&log, shift).unwrap().activities;
        assert_eq!(
            rows.iter()
                .map(|row| row.message.as_str())
                .collect::<Vec<_>>(),
            ["Earlier", "Later"]
        );
        let id = rows[0].id.clone();
        assert!(
            perform(
                &log,
                other,
                &Mutation::EditActivity {
                    id: id.clone(),
                    message: "Wrong shift".into(),
                    time: "".into()
                }
            )
            .is_err()
        );
        perform(
            &log,
            shift,
            &Mutation::EditActivity {
                id: id.clone(),
                message: "Corrected".into(),
                time: "".into(),
            },
        )
        .unwrap();
        assert_eq!(
            display_shift(&log, shift).unwrap().activities[0].message,
            "Corrected"
        );
        perform(
            &log,
            shift,
            &Mutation::Delete {
                kind: "activity".into(),
                id,
            },
        )
        .unwrap();
        drop(log);
        assert_eq!(
            ShiftLog::open(path)
                .unwrap()
                .activities(shift)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn notes_templates_and_failed_input_preserve_stored_items() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("activities.sqlite3")).unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        perform(
            &log,
            shift,
            &Mutation::AddNote {
                message: "Initial note".into(),
            },
        )
        .unwrap();
        perform(
            &log,
            shift,
            &Mutation::SaveTemplate {
                id: None,
                name: "Patrol".into(),
                message: "Completed patrol".into(),
            },
        )
        .unwrap();
        let view = display_shift(&log, shift).unwrap();
        perform(
            &log,
            shift,
            &Mutation::EditNote {
                id: view.notes[0].id.clone(),
                message: "Updated note".into(),
            },
        )
        .unwrap();
        perform(
            &log,
            shift,
            &Mutation::SaveTemplate {
                id: Some(view.templates[0].id.clone()),
                name: "Patrol".into(),
                message: "Checked floors".into(),
            },
        )
        .unwrap();
        assert!(
            perform(
                &log,
                shift,
                &Mutation::Record {
                    message: "Bad time".into(),
                    time: "not a time".into()
                }
            )
            .is_err()
        );
        let view = display_shift(&log, shift).unwrap();
        assert!(view.activities.is_empty());
        assert_eq!(view.notes[0].message, "Updated note");
        assert_eq!(view.templates[0].message, "Checked floors");
        perform(
            &log,
            shift,
            &Mutation::Delete {
                kind: "note".into(),
                id: view.notes[0].id.clone(),
            },
        )
        .unwrap();
        perform(
            &log,
            shift,
            &Mutation::Delete {
                kind: "template".into(),
                id: view.templates[0].id.clone(),
            },
        )
        .unwrap();
        assert!(log.notes(shift).unwrap().is_empty());
        assert!(log.templates().unwrap().is_empty());
    }
}
