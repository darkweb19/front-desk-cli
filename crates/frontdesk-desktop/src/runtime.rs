use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::dto::ShiftKey;
use crate::reports_session::{ReportAction, ReportsSession};
use crate::state::{AppState, ReportSessionSlot};
use frontdesk_core::{Shift, ShiftLog};

pub(crate) fn report_action(
    shift: ShiftKey,
    action: ReportAction,
    state: &AppState,
) -> impl std::future::Future<Output = Result<String, String>> + Send + 'static {
    let shift = shift.parse();
    let session = shift.and_then(|shift| report_session(state, shift));
    async move {
        let shift = match session {
            Ok(session) => session,
            Err(error) => return Err(error),
        };
        blocking(move || {
            shift
                .lock()
                .map_err(|_| "The report operation is unavailable. Reopen Reports.".to_owned())?
                .perform(action)
        })
        .await
    }
}

pub(crate) fn report_session(
    state: &AppState,
    shift: Shift,
) -> Result<Arc<Mutex<ReportsSession>>, String> {
    let key = format!("{}:{}", shift.date(), shift.code());
    let mut slot = state
        .report_session
        .lock()
        .map_err(|_| "Reports are unavailable. Restart FrontDesk and try again.".to_owned())?;
    if slot.as_ref().is_none_or(|slot| slot.key != key) {
        *slot = Some(ReportSessionSlot {
            key,
            session: Arc::new(Mutex::new(ReportsSession::new(
                state.database_path.clone(),
                shift,
            ))),
        });
    }
    slot.as_ref()
        .map(|slot| Arc::clone(&slot.session))
        .ok_or_else(|| "Reports are unavailable. Reopen Reports.".to_owned())
}

pub(crate) async fn run_with_log<T, F>(path: PathBuf, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(ShiftLog) -> Result<T, String> + Send + 'static,
{
    blocking(move || {
        let log = ShiftLog::open(path)
            .map_err(|error| format!("Could not open local activity storage: {error}"))?;
        operation(log)
    })
    .await
}

pub(crate) async fn blocking<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let result = tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| format!("Background operation failed: {error}"))?;
    if let Err(error) = &result {
        log::error!("FrontDesk operation failed: {error}");
    }
    result
}
