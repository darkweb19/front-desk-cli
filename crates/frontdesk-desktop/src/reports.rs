use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use frontdesk_core::publication::{JobStatus, PublicationStage};
use frontdesk_core::{Shift, default_database_path};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::reports_session::{ReportAction, ReportPreview, ReportsSession};
use crate::{PublicationRow, ReportsWindow};

pub(crate) struct OpenReports {
    shift: Shift,
    window: ReportsWindow,
}

enum Request {
    Refresh,
    Run(ReportAction),
}

enum Outcome {
    Preview(Result<ReportPreview, String>),
    Action(Result<String, String>),
}

pub(crate) fn show(
    slot: &mut Option<OpenReports>,
    shift: Shift,
    dark_mode: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(current) = slot.as_ref()
        && (current.window.get_busy()
            || (current.shift == shift && current.window.window().is_visible()))
    {
        current.window.set_dark_mode(dark_mode);
        current.window.show()?;
        return Ok(());
    }

    let database = default_database_path()?;
    let window = ReportsWindow::new()?;
    window.set_shift_label(shift.to_string().into());
    window.set_dark_mode(dark_mode);
    let sender = start_worker(&window, ReportsSession::new(database, shift));
    bind_controls(&window, &sender);

    if let Some(previous) = slot.as_ref() {
        previous.window.hide()?;
    }
    window.show()?;
    submit(&window, &sender, Request::Refresh, "Loading report…");
    *slot = Some(OpenReports { shift, window });
    Ok(())
}

fn start_worker(window: &ReportsWindow, mut session: ReportsSession) -> Sender<Request> {
    let (sender, receiver) = mpsc::channel();
    let weak = window.as_weak();
    thread::spawn(move || {
        while let Ok(request) = receiver.recv() {
            let outcome = match request {
                Request::Refresh => Outcome::Preview(session.refresh()),
                Request::Run(action) => Outcome::Action(session.perform(action)),
            };
            let jobs = session.jobs();
            let weak = weak.clone();
            if slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    apply_update(&window, outcome, jobs);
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

fn apply_update(window: &ReportsWindow, outcome: Outcome, jobs: Result<Vec<JobStatus>, String>) {
    window.set_busy(false);
    match outcome {
        Outcome::Preview(Ok(preview)) => {
            window.set_preview_text(preview.text.into());
            window.set_ready(true);
            window.set_can_generate(preview.can_generate);
            let status = if preview.can_generate {
                "Report preview ready"
            } else {
                "Correct the report before exporting"
            };
            window.set_status(status.into());
        }
        Outcome::Preview(Err(error)) => {
            window.set_ready(false);
            window.set_can_generate(false);
            window.set_preview_text(SharedString::default());
            set_error(window, "Preview unavailable", error);
        }
        Outcome::Action(Ok(message)) => window.set_status(message.into()),
        Outcome::Action(Err(error)) => set_error(window, "Report operation failed", error),
    }

    match jobs {
        Ok(jobs) => {
            let rows = jobs
                .into_iter()
                .map(|job| PublicationRow {
                    id: job.id.to_string().into(),
                    label: format!("#{}  {}  {}", job.id, job.file_name, job.stage).into(),
                    can_retry: job.stage != PublicationStage::Complete,
                })
                .collect::<Vec<_>>();
            window.set_jobs(ModelRc::from(Rc::new(VecModel::from(rows))));
        }
        Err(error) if window.get_error_message().is_empty() => {
            window.set_error_message(error.into());
        }
        Err(_) => {}
    }
}

fn submit(window: &ReportsWindow, sender: &Sender<Request>, request: Request, status: &str) {
    if window.get_busy() {
        return;
    }
    window.set_error_message(SharedString::default());
    window.set_status(status.into());
    window.set_busy(true);
    if sender.send(request).is_err() {
        window.set_busy(false);
        set_error(
            window,
            "Reports unavailable",
            "Close Reports and reopen it to retry.",
        );
    }
}

fn bind_controls(window: &ReportsWindow, sender: &Sender<Request>) {
    macro_rules! action_callback {
        ($callback:ident, $status:expr, |$window:ident| $action:expr) => {{
            let weak = window.as_weak();
            let sender = sender.clone();
            window.$callback(move || {
                let Some($window) = weak.upgrade() else {
                    return;
                };
                start_action(&$window, &sender, $action, $status);
            });
        }};
    }

    action_callback!(on_export_word, "Exporting Word report…", |window| {
        required_path(window.get_export_folder(), "an export folder").map(ReportAction::ExportWord)
    });
    action_callback!(on_export_pdf, "Exporting PDF…", |window| {
        required_path(window.get_export_folder(), "an export folder").map(ReportAction::ExportPdf)
    });
    action_callback!(
        on_generate_and_publish,
        "Generating and publishing…",
        |window| {
            publication_folders(&window)
                .map(|(reports, archive)| ReportAction::GenerateAndPublish { reports, archive })
        }
    );
    action_callback!(on_publish_word, "Publishing the Word file…", |window| {
        required_path(window.get_source_file(), "a Word file path").and_then(|source| {
            publication_folders(&window).map(|(reports, archive)| ReportAction::PublishWord {
                source,
                reports,
                archive,
            })
        })
    });

    let weak = window.as_weak();
    let retry_sender = sender.clone();
    window.on_retry(move |id| {
        let Some(window) = weak.upgrade() else { return };
        let action = id
            .parse::<i64>()
            .map(ReportAction::Retry)
            .map_err(|_| "Refresh Reports and select a valid job.".to_owned());
        start_action(&window, &retry_sender, action, "Retrying publication…");
    });

    let weak = window.as_weak();
    let refresh_sender = sender.clone();
    window.on_refresh(move || {
        if let Some(window) = weak.upgrade() {
            submit(
                &window,
                &refresh_sender,
                Request::Refresh,
                "Refreshing report…",
            );
        }
    });
}

fn publication_folders(window: &ReportsWindow) -> Result<(PathBuf, PathBuf), String> {
    let reports = required_path(window.get_reports_folder(), "a daily reports root")?;
    let archive = required_path(window.get_archive_folder(), "an archive folder")?;
    Ok((reports, archive))
}

fn required_path(value: SharedString, label: &str) -> Result<PathBuf, String> {
    if value.trim().is_empty() {
        return Err(format!("Enter {label}."));
    }
    Ok(PathBuf::from(value.as_str()))
}

fn start_action(
    window: &ReportsWindow,
    sender: &Sender<Request>,
    action: Result<ReportAction, String>,
    status: &str,
) {
    if window.get_busy() {
        return;
    }
    match action {
        Ok(action) => submit(window, sender, Request::Run(action), status),
        Err(error) => set_error(window, "Report operation needs a path", error),
    }
}

fn set_error(window: &ReportsWindow, status: &str, error: impl Into<SharedString>) {
    window.set_status(status.into());
    window.set_error_message(error.into());
}
