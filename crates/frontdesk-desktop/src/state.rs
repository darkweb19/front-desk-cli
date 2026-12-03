use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::reports_session::ReportsSession;

pub(crate) struct AppState {
    pub(crate) database_path: PathBuf,
    pub(crate) report_session: Mutex<Option<ReportSessionSlot>>,
    pub(crate) quick_capture: AtomicBool,
}

pub(crate) struct ReportSessionSlot {
    pub(crate) key: String,
    pub(crate) session: Arc<Mutex<ReportsSession>>,
}

impl AppState {
    pub(crate) fn new(database_path: PathBuf, quick_capture: bool) -> Self {
        Self {
            database_path,
            report_session: Mutex::new(None),
            quick_capture: AtomicBool::new(quick_capture),
        }
    }
}
