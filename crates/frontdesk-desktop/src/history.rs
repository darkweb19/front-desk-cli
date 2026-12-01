use std::fmt::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use frontdesk_core::history::{HistoryDetail, HistoryPage, HistoryQuery, PublicationFilter};
use frontdesk_core::{Shift, ShiftLog, default_database_path};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{HistoryResultRow, HistoryWindow};

const PAGE_SIZE: usize = 6;

struct SearchFields {
    text: String,
    from: String,
    through: String,
    code: String,
    publication: i32,
}

impl SearchFields {
    fn parse(&self) -> Result<HistoryQuery, String> {
        let publication = match self.publication {
            0 => PublicationFilter::Any,
            1 => PublicationFilter::NoJobs,
            2 => PublicationFilter::Pending,
            3 => PublicationFilter::Published,
            _ => return Err("Choose a publication status.".to_owned()),
        };
        HistoryQuery::parse(
            &self.text,
            &self.from,
            &self.through,
            &self.code,
            publication,
        )
        .map_err(|error| error.to_string())
    }
}

enum Request {
    Search(SearchFields),
    Page(bool),
    Select(String),
}

enum Update {
    Results {
        page: HistoryPage,
        offset: usize,
    },
    Detail {
        shift: Shift,
        key: String,
        text: String,
    },
}

struct Session {
    database: PathBuf,
    search: Option<HistoryQuery>,
    offset: usize,
}

impl Session {
    fn handle(&mut self, request: Request) -> Result<Update, String> {
        match request {
            Request::Search(fields) => {
                let query = fields.parse()?;
                let page = self.page(&query, 0)?;
                self.search = Some(query);
                self.offset = 0;
                Ok(Update::Results { page, offset: 0 })
            }
            Request::Page(forward) => {
                let query = self.search.as_ref().ok_or("Search for shifts first.")?;
                let offset = if forward {
                    self.offset.saturating_add(PAGE_SIZE)
                } else {
                    self.offset.saturating_sub(PAGE_SIZE)
                };
                let page = self.page(query, offset)?;
                self.offset = offset;
                Ok(Update::Results { page, offset })
            }
            Request::Select(key) => {
                let (date, code) = key.rsplit_once('/').ok_or("Select a valid shift.")?;
                let code = code.parse().map_err(|_| "Select a valid shift.")?;
                let shift = Shift::parse(date, code).map_err(|error| error.to_string())?;
                let detail = self
                    .log()?
                    .history_detail(shift)
                    .map_err(|error| error.to_string())?;
                Ok(Update::Detail {
                    shift,
                    key,
                    text: detail_text(shift, detail),
                })
            }
        }
    }

    fn page(&self, query: &HistoryQuery, offset: usize) -> Result<HistoryPage, String> {
        self.log()?
            .search_history(query, offset, PAGE_SIZE)
            .map_err(|error| error.to_string())
    }

    fn log(&self) -> Result<ShiftLog, String> {
        ShiftLog::open(&self.database)
            .map_err(|error| format!("Could not open shift history. {error}"))
    }
}

pub(crate) fn show(
    slot: &mut Option<HistoryWindow>,
    dark: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(window) = slot {
        let reopening = !window.window().is_visible();
        window.set_dark_mode(dark);
        window.show()?;
        if reopening && !window.get_busy() {
            window.invoke_search();
        }
        return Ok(());
    }
    let database = default_database_path()?;
    let window = HistoryWindow::new()?;
    window.set_dark_mode(dark);
    let sender = start_worker(&window, database);
    bind_controls(&window, &sender);
    window.show()?;
    window.invoke_search();
    *slot = Some(window);
    Ok(())
}

fn start_worker(window: &HistoryWindow, database: PathBuf) -> Sender<Request> {
    let (sender, receiver) = mpsc::channel();
    let weak = window.as_weak();
    thread::spawn(move || {
        let mut session = Session {
            database,
            search: None,
            offset: 0,
        };
        while let Ok(request) = receiver.recv() {
            let update = session.handle(request);
            let weak = weak.clone();
            if slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    apply(&window, update);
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

fn bind_controls(window: &HistoryWindow, sender: &Sender<Request>) {
    let weak = window.as_weak();
    let search = sender.clone();
    window.on_search(move || {
        let Some(window) = weak.upgrade() else { return };
        let fields = SearchFields {
            text: window.get_query().to_string(),
            from: window.get_from_date().to_string(),
            through: window.get_through_date().to_string(),
            code: window.get_shift_code().to_string(),
            publication: window.get_publication_filter(),
        };
        submit(
            &window,
            &search,
            Request::Search(fields),
            "Searching history…",
        );
    });

    let weak = window.as_weak();
    let previous = sender.clone();
    window.on_previous_page(move || {
        if let Some(window) = weak.upgrade()
            && window.get_has_previous()
        {
            submit(
                &window,
                &previous,
                Request::Page(false),
                "Loading previous page…",
            );
        }
    });

    let weak = window.as_weak();
    let next = sender.clone();
    window.on_next_page(move || {
        if let Some(window) = weak.upgrade()
            && window.get_has_next()
        {
            submit(&window, &next, Request::Page(true), "Loading next page…");
        }
    });

    let weak = window.as_weak();
    let select = sender.clone();
    window.on_select(move |key| {
        if let Some(window) = weak.upgrade() {
            submit(
                &window,
                &select,
                Request::Select(key.to_string()),
                "Loading shift…",
            );
        }
    });
}

fn submit(window: &HistoryWindow, sender: &Sender<Request>, request: Request, status: &str) {
    if window.get_busy() {
        return;
    }
    window.set_busy(true);
    window.set_status(status.into());
    window.set_error_message(SharedString::default());
    if sender.send(request).is_err() {
        window.set_busy(false);
        window.set_error_message("History stopped responding.".into());
        window.set_status("History unavailable".into());
    }
}

fn apply(window: &HistoryWindow, update: Result<Update, String>) {
    window.set_busy(false);
    match update {
        Ok(Update::Results { page, offset }) => {
            window.set_has_previous(offset > 0);
            window.set_has_next(page.has_more);
            let count = page.rows.len();
            let rows = page
                .rows
                .into_iter()
                .map(|row| {
                    let publication = if row.publication_count == 0 {
                        "No jobs".to_owned()
                    } else {
                        format!(
                            "{}/{} published",
                            row.published_count, row.publication_count
                        )
                    };
                    HistoryResultRow {
                        key: format!("{}/{}", row.shift.date(), row.shift.code()).into(),
                        label: format!(
                            "{}  |  Activities {}  Notes {}  |  {publication}",
                            row.shift, row.activity_count, row.note_count,
                        )
                        .into(),
                    }
                })
                .collect::<Vec<_>>();
            window.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
            window.set_selected_key(SharedString::default());
            window.set_selected_title(SharedString::default());
            window.set_detail_text(SharedString::default());
            window.set_status(if count == 0 {
                "No matching shifts".into()
            } else {
                format!("Showing shifts {} to {}", offset + 1, offset + count).into()
            });
        }
        Ok(Update::Detail { shift, key, text }) => {
            window.set_selected_key(key.into());
            window.set_selected_title(shift.to_string().into());
            window.set_detail_text(text.into());
            window.set_status("Shift details loaded".into());
        }
        Err(error) => {
            window.set_error_message(error.into());
            window.set_status("History request failed".into());
        }
    }
}

fn detail_text(shift: Shift, detail: HistoryDetail) -> String {
    let mut text = String::from("Activities\n");
    if detail.activities.is_empty() {
        text.push_str("  No activities\n");
    }
    for activity in detail.activities {
        writeln!(
            text,
            "  {}  {}",
            activity.label_for_shift(shift),
            activity.message
        )
        .expect("writing to a string");
    }
    text.push_str("\nHandover notes\n");
    if detail.notes.is_empty() {
        text.push_str("  No handover notes\n");
    }
    for note in detail.notes {
        writeln!(text, "  {}", note.message).expect("writing to a string");
    }
    text.push_str("\nPublication jobs\n");
    if detail.publications.is_empty() {
        text.push_str("  No publication jobs\n");
    }
    for job in detail.publications {
        writeln!(text, "  #{}  {}  {}", job.id, job.file_name, job.stage)
            .expect("writing to a string");
    }
    text
}
