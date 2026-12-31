use std::io::Write;

use frontdesk_core::Shift;
use frontdesk_core::history::{HistoryQuery, ImportedReport, PublicationFilter};

use crate::{Result, open_log};

const PAGE_SIZE: usize = 20;

pub(crate) fn search(args: &[String], output: &mut dyn Write) -> Result {
    let (text, args) = match args {
        [text, rest @ ..] if !text.starts_with("--") => (text.as_str(), rest),
        _ => ("", args),
    };
    let mut fields = args.chunks_exact(2);
    if !fields.remainder().is_empty() {
        return Err("Each history filter needs a value. See --help.".into());
    }

    let mut from = "";
    let mut through = "";
    let mut code = "";
    let mut publication = PublicationFilter::Any;
    let mut offset = 0usize;
    for pair in &mut fields {
        let (name, value) = (pair[0].as_str(), pair[1].as_str());
        match name {
            "--from" => from = value,
            "--through" => through = value,
            "--code" => code = value,
            "--publication" => {
                publication = match value {
                    "any" => PublicationFilter::Any,
                    "no-jobs" => PublicationFilter::NoJobs,
                    "pending" => PublicationFilter::Pending,
                    "published" => PublicationFilter::Published,
                    _ => return Err("Use any, no-jobs, pending, or published.".into()),
                };
            }
            "--offset" => offset = value.parse()?,
            _ => return Err(format!("Unknown history filter {name}. See --help.").into()),
        }
    }

    let query = HistoryQuery::parse(text, from, through, code, publication)?;
    let page = open_log()?.search_history(&query, offset, PAGE_SIZE)?;
    if page.rows.is_empty() {
        writeln!(output, "No matching shifts")?;
    }
    for row in page.rows {
        writeln!(
            output,
            "{}  Activities {}  Notes {}  Published {}/{}",
            row.shift,
            row.activity_count,
            row.note_count,
            row.published_count,
            row.publication_count,
        )?;
    }
    if page.has_more {
        writeln!(
            output,
            "More shifts are available at --offset {}.",
            offset + PAGE_SIZE
        )?;
    }
    Ok(())
}

pub(crate) fn detail(args: &[String], output: &mut dyn Write) -> Result {
    let [date, code] = args else {
        return Err("Use --history-shift YYYY-MM-DD CODE.".into());
    };
    let shift = Shift::parse(date, code.parse()?)?;
    let detail = open_log()?.history_detail(shift)?;
    writeln!(output, "{shift}")?;
    let imported_only = detail.activities.is_empty() && detail.notes.is_empty();
    writeln!(output, "Activities")?;
    for activity in detail.activities {
        writeln!(
            output,
            "  {}  {}",
            activity.label_for_shift(shift),
            activity.message
        )?;
    }
    writeln!(output, "Handover notes")?;
    for note in detail.notes {
        writeln!(output, "  {}", note.message)?;
    }
    if imported_only {
        for report in &detail.imported_reports {
            imported(report, output)?;
        }
    }
    writeln!(output, "Publication jobs")?;
    for job in detail.publications {
        writeln!(output, "  #{}  {}  {}", job.id, job.file_name, job.stage)?;
    }
    Ok(())
}

fn imported(report: &ImportedReport, output: &mut dyn Write) -> Result {
    writeln!(output, "Imported report {}", report.file_name)?;
    let Some(records) = &report.records else {
        writeln!(output, "  No timed activities found in this report.")?;
        return Ok(());
    };
    writeln!(output, "  Activities")?;
    for activity in &records.activities {
        writeln!(output, "    {}  {}", activity.time, activity.message)?;
    }
    writeln!(output, "  Handover notes")?;
    for note in &records.notes {
        writeln!(output, "    {note}")?;
    }
    Ok(())
}
