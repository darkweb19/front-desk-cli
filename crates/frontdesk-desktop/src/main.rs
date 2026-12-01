mod controller;
mod history;
mod reports;
mod reports_session;

slint::include_modules!();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut quick_capture = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--quick-capture" => quick_capture = true,
            "--help" | "-h" => {
                println!("Usage: frontdesk-desktop [--quick-capture | --version]");
                return Ok(());
            }
            "--version" | "-v" => {
                println!("frontdesk-desktop {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => return Err(format!("Unknown argument: {argument}. Use --help for usage.").into()),
        }
    }
    controller::run(quick_capture)
}
