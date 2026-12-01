use std::error::Error;
use std::io::{self, Write};
use std::process::ExitCode;

use frontdesk_core::{Shift, ShiftLog, default_database_path};

const HELP: &str = "Usage:
  frontdesk-cli <activity>
  frontdesk-cli -- <literal activity>
  frontdesk-cli --list
  frontdesk-cli --version

Activities are stored for today's Toronto date and shift code 2.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("frontdesk-cli: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_| "arguments must be Unicode")
        })
        .collect::<Result<_, _>>()?;
    let mut output = io::stdout().lock();

    match args.as_slice() {
        [] => writeln!(output, "{HELP}")?,
        [single] if single == "--help" || single == "-h" => writeln!(output, "{HELP}")?,
        [single] if single == "--version" => {
            writeln!(output, "frontdesk-cli {}", env!("CARGO_PKG_VERSION"))?;
        }
        [single] if single == "--list" => {
            let log = ShiftLog::open(default_database_path()?)?;
            for activity in log.activities(Shift::current())? {
                writeln!(output, "{}  {}", activity.toronto_time(), activity.message)?;
            }
        }
        [first, rest @ ..] => {
            let words = if first == "--" {
                rest
            } else if first.starts_with('-') {
                return Err(format!("unknown option {first}. See --help.").into());
            } else {
                &args
            };
            let message = words.join(" ");
            if message.trim().is_empty() {
                return Err("an activity needs a message".into());
            }
            let log = ShiftLog::open(default_database_path()?)?;
            let activity = log.record(Shift::current(), &message)?;
            writeln!(output, "{}  {}", activity.toronto_time(), activity.message)?;
        }
    }
    Ok(())
}
