use std::error::Error;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use frontdesk_core::{
    Activity, ImportOutcome, LegacyImport, Shift, ShiftLog, backup, default_database_path,
};

mod history;
mod reports;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const HELP: &str = "Usage:
  frontdesk-cli [--] MESSAGE
  frontdesk-cli --shift [YYYY-MM-DD CODE] | --follow-today
  frontdesk-cli --list | --add-at TIME MESSAGE
  frontdesk-cli --edit ID|HH:MM MESSAGE | --edit-at ID TIME MESSAGE
  frontdesk-cli --delete [ID|HH:MM] | --undo | --clear
  frontdesk-cli --handover | --note MESSAGE
  frontdesk-cli --edit-note ID MESSAGE | --delete-note ID
  frontdesk-cli --templates | --save-template NAME MESSAGE
  frontdesk-cli --edit-template ID NAME MESSAGE | --delete-template ID
  frontdesk-cli --use-template ID
  frontdesk-cli --preview-import DIRECTORY | --import DIRECTORY
  frontdesk-cli --export-backup FILE | --restore-backup FILE
  frontdesk-cli --report-preview
  frontdesk-cli --generate [DIRECTORY] | --generate-pdf [DIRECTORY]
  frontdesk-cli --publish-batch REPORT_ROOT ARCHIVE_ROOT FILE...
  frontdesk-cli --publish-word FILE REPORT_ROOT ARCHIVE_ROOT
  frontdesk-cli --generate-and-publish REPORT_ROOT ARCHIVE_ROOT
  frontdesk-cli --retry-publication ID | --publication-jobs
  frontdesk-cli --history [TEXT] [--from DATE] [--through DATE] [--code N]
                [--publication any|no-jobs|pending|published] [--offset N]
  frontdesk-cli --history-shift DATE CODE
  frontdesk-cli --version

Use HH:MM on the Toronto report date or an RFC 3339 timestamp with an offset
for overnight activities and repeated clock times. Use the IDs shown by --list
and --handover to edit or delete a specific row.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("frontdesk-cli: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    let mut output = io::stdout().lock();
    if let Some(command) = reports::parse(&raw)? {
        return reports::run(command, &mut output);
    }
    if let Some(flag) = raw.first().and_then(|word| word.to_str())
        && matches!(flag, "--preview-import" | "--import")
    {
        let [_, directory] = raw.as_slice() else {
            return Err(format!("use {flag} DIRECTORY").into());
        };
        return import(flag, Path::new(directory), &mut output);
    }
    if let Some(flag) = raw.first().and_then(|word| word.to_str())
        && matches!(flag, "--export-backup" | "--restore-backup")
    {
        let [_, file] = raw.as_slice() else {
            return Err(format!("use {flag} FILE").into());
        };
        let database = default_database_path()?;
        if flag == "--export-backup" {
            backup::export(&database, Path::new(file))?;
            writeln!(output, "Backup saved.")?;
        } else {
            backup::restore(&database, Path::new(file))?;
            writeln!(output, "Backup restored.")?;
        }
        return Ok(());
    }

    let args = raw
        .into_iter()
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_| "arguments must be Unicode")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let [flag, tail @ ..] = args.as_slice() else {
        writeln!(output, "{HELP}")?;
        return Ok(());
    };
    let flag = match flag.as_str() {
        "-h" => "--help",
        "-v" => "--version",
        "-l" => "--list",
        "-e" => "--edit",
        "-d" => "--delete",
        "-c" => "--clear",
        flag => flag,
    };

    match flag {
        "--help" if tail.is_empty() => writeln!(output, "{HELP}")?,
        "--version" if tail.is_empty() => {
            writeln!(output, "frontdesk-cli {}", env!("CARGO_PKG_VERSION"))?;
        }
        "--history" => history::search(tail, &mut output)?,
        "--history-shift" => history::detail(tail, &mut output)?,
        "--shift" | "--follow-today" => change_shift(flag, tail, &mut output)?,
        "--handover" | "--note" | "--edit-note" | "--delete-note" => {
            handover(flag, tail, &mut output)?;
        }
        "--templates" | "--save-template" | "--edit-template" | "--delete-template"
        | "--use-template" => template(flag, tail, &mut output)?,
        "--list" | "--add-at" | "--edit" | "--edit-at" | "--delete" | "--undo" | "--clear" => {
            activity(flag, tail, &mut output)?;
        }
        "--" => capture(tail, &mut output)?,
        flag if flag.starts_with('-') => {
            return Err(
                format!("unknown option or unexpected arguments for {flag}. See --help.").into(),
            );
        }
        _ => capture(&args, &mut output)?,
    }
    Ok(())
}

fn open_log() -> Result<ShiftLog> {
    Ok(ShiftLog::open(default_database_path()?)?)
}

fn capture(words: &[String], output: &mut dyn Write) -> Result {
    let message = words.join(" ");
    if message.trim().is_empty() {
        return Err("enter an activity".into());
    }
    let log = open_log()?;
    let shift = log.active_shift()?;
    write_activity(output, shift, log.record(shift, &message)?)?;
    Ok(())
}

fn change_shift(flag: &str, args: &[String], output: &mut dyn Write) -> Result {
    let log = open_log()?;
    match (flag, args) {
        ("--shift", []) => {}
        ("--shift", [date, code]) => {
            log.set_active_shift(Some(Shift::parse(date, code.parse()?)?))?
        }
        ("--follow-today", []) => log.set_active_shift(None)?,
        _ => return Err("use --shift [YYYY-MM-DD CODE] or --follow-today".into()),
    }
    writeln!(output, "{}", log.active_shift()?)?;
    Ok(())
}

fn activity(flag: &str, args: &[String], output: &mut dyn Write) -> Result {
    let log = open_log()?;
    let shift = log.active_shift()?;
    match (flag, args) {
        ("--list", []) => {
            for entry in log.activities(shift)? {
                write_activity(output, shift, entry)?;
            }
        }
        ("--add-at", [time, words @ ..]) if !words.is_empty() => {
            let at = shift.parse_activity_time(time)?;
            write_activity(output, shift, log.record_at(shift, at, &words.join(" "))?)?;
        }
        ("--edit", [key, words @ ..]) if !words.is_empty() => {
            let message = words.join(" ");
            if let Ok(id) = key.parse::<i64>() {
                log.edit_activity(shift, id, None, &message)?;
            } else {
                log.edit_clock_activity(shift, shift.parse_activity_time(key)?, &message)?;
            }
        }
        ("--edit-at", [id, time, words @ ..]) if !words.is_empty() => {
            let at = shift.parse_activity_time(time)?;
            log.edit_activity(shift, id.parse()?, Some(at), &words.join(" "))?;
        }
        ("--delete" | "--undo", []) => log.delete_latest_activity(shift, None)?,
        ("--delete", [key]) => {
            if let Ok(id) = key.parse::<i64>() {
                log.delete_activity(shift, id)?;
            } else {
                log.delete_latest_activity(shift, Some(shift.parse_activity_time(key)?))?;
            }
        }
        ("--clear", []) => writeln!(
            output,
            "Removed {} activities",
            log.clear_activities(shift)?
        )?,
        _ => return Err(format!("unexpected arguments for {flag}. See --help.").into()),
    }
    Ok(())
}

fn write_activity(output: &mut dyn Write, shift: Shift, entry: Activity) -> io::Result<()> {
    writeln!(
        output,
        "{}  {}  {}",
        entry.id,
        entry.label_for_shift(shift),
        entry.message
    )
}

fn handover(flag: &str, args: &[String], output: &mut dyn Write) -> Result {
    let log = open_log()?;
    let shift = log.active_shift()?;
    match (flag, args) {
        ("--handover", []) => {
            for note in log.notes(shift)? {
                writeln!(output, "{}  {}", note.id, note.message)?;
            }
        }
        ("--note", words) if !words.is_empty() => {
            let note = log.add_note(shift, &words.join(" "))?;
            writeln!(output, "Saved handover note {}", note.id)?;
        }
        ("--edit-note", [id, words @ ..]) if !words.is_empty() => {
            log.edit_note(shift, id.parse()?, &words.join(" "))?;
        }
        ("--delete-note", [id]) => log.delete_note(shift, id.parse()?)?,
        _ => return Err(format!("unexpected arguments for {flag}. See --help.").into()),
    }
    Ok(())
}

fn template(flag: &str, args: &[String], output: &mut dyn Write) -> Result {
    let log = open_log()?;
    match (flag, args) {
        ("--templates", []) => {
            for template in log.templates()? {
                writeln!(
                    output,
                    "{}  {}  {}",
                    template.id, template.name, template.message
                )?;
            }
        }
        ("--save-template", [name, words @ ..]) if !words.is_empty() => {
            log.save_template(None, name, &words.join(" "))?;
        }
        ("--edit-template", [id, name, words @ ..]) if !words.is_empty() => {
            log.save_template(Some(id.parse()?), name, &words.join(" "))?;
        }
        ("--delete-template", [id]) => log.delete_template(id.parse()?)?,
        ("--use-template", [id]) => {
            let id: i64 = id.parse()?;
            let template = log
                .templates()?
                .into_iter()
                .find(|row| row.id == id)
                .ok_or("no template with that ID")?;
            let shift = log.active_shift()?;
            write_activity(output, shift, log.record(shift, &template.message)?)?;
        }
        _ => return Err(format!("unexpected arguments for {flag}. See --help.").into()),
    }
    Ok(())
}

fn import(flag: &str, directory: &Path, output: &mut dyn Write) -> Result {
    let batch = LegacyImport::read(directory)?;
    let mut log = open_log()?;
    let shift = log.active_shift()?;
    let counts = batch.counts();
    let activity = if counts.activities == 1 {
        "activity"
    } else {
        "activities"
    };
    let note = if counts.notes == 1 {
        "handover note"
    } else {
        "handover notes"
    };
    let summary = format!(
        "{} {activity} and {} {note}",
        counts.activities, counts.notes
    );
    if flag == "--preview-import" {
        writeln!(output, "Ready to import {summary} into {shift}")?;
        return Ok(());
    }

    match log.import_legacy(shift, &batch)? {
        ImportOutcome::Imported(_) => writeln!(output, "Imported {summary} into {shift}")?,
        ImportOutcome::AlreadyImported => {
            writeln!(output, "This legacy directory was already imported")?
        }
    }
    Ok(())
}
