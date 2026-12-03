mod app;
mod history;
mod mutations;
mod reports;
mod shifts;

pub(crate) use crate::state::AppState;
pub(crate) use app::{get_app_info, open_full_log};
pub(crate) use history::{get_history_detail, search_history};
pub(crate) use mutations::ensure_valid_id;
pub(crate) use mutations::{
    add_note, delete_activity, delete_note, delete_template, edit_activity, edit_note,
    record_activity, save_template,
};
pub(crate) use reports::{
    export_pdf_report, export_word_report, generate_and_publish_report, list_publication_jobs,
    publish_word_report, refresh_report, retry_publication_job,
};
pub(crate) use shifts::{follow_today, load_shift, probe_active_shift, select_shift};

const HISTORY_PAGE_SIZE: usize = 6;
