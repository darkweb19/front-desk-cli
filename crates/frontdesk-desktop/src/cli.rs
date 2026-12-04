use crate::build_info::BUILD_REVISION;
use crate::desktop;
use crate::windows_console;

pub(crate) fn run() {
    let mut quick_capture = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--quick-capture" => quick_capture = true,
            "--help" | "-h" => {
                windows_console::write_stdout(
                    "Usage: frontdesk-desktop [--quick-capture] [--version | --build-revision]\n",
                );
                return;
            }
            "--version" | "-v" => {
                windows_console::write_stdout(&format!(
                    "frontdesk-desktop {}\n",
                    env!("CARGO_PKG_VERSION")
                ));
                return;
            }
            "--build-revision" => {
                windows_console::write_stdout(&format!(
                    "{}\n",
                    BUILD_REVISION.unwrap_or("unknown")
                ));
                return;
            }
            _ => {
                windows_console::write_stderr(&format!(
                    "Unknown argument: {argument}. Use --help for usage.\n"
                ));
                std::process::exit(2);
            }
        }
    }

    if let Err(error) = desktop::run(quick_capture) {
        log::error!("FrontDesk startup failed: {error}");
        windows_console::write_stderr(&format!("FrontDesk startup failed: {error}\n"));
        std::process::exit(1);
    }
}
