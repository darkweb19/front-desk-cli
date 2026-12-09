use crate::Result;
use std::io::Write;
use std::path::{Path, PathBuf};

use frontdesk_core::publication::PublicationQueue;
use frontdesk_core::reporting::ReportSnapshot;
use frontdesk_core::{ShiftLog, default_database_path};

mod args;
mod batch;

use args::ReportCommand;
pub(crate) use args::parse;

pub(crate) fn run(command: ReportCommand, output: &mut dyn Write) -> Result {
    match command {
        ReportCommand::ReportPreview => preview(output),
        ReportCommand::Generate(directory) => generate(directory, false, output),
        ReportCommand::GeneratePdf(directory) => generate(directory, true, output),
        ReportCommand::PublishBatch {
            report_root,
            archive_root,
            sources,
        } => batch::publish(&report_root, &archive_root, &sources, output),
        ReportCommand::PublishWord {
            source,
            report_root,
            archive_root,
        } => publish_word(&source, &report_root, &archive_root, output),
        ReportCommand::GenerateAndPublish {
            report_root,
            archive_root,
        } => generate_and_publish(&report_root, &archive_root, output),
        ReportCommand::RetryPublication(id) => retry_publication(&id, output),
        ReportCommand::PublicationJobs => publication_jobs(output),
    }
}

fn preview(output: &mut dyn Write) -> Result {
    let mut log = crate::open_log()?;
    let shift = log.active_shift()?;
    let snapshot = ReportSnapshot::load(&mut log, shift)?;

    writeln!(output, "Shift: {}", snapshot.shift)?;
    writeln!(output, "On duty: {}", snapshot.guards.details.on_duty)?;
    writeln!(output, "Relieved: {}", snapshot.guards.details.relieved)?;
    writeln!(output, "Relieved by: {}", snapshot.guards.details.relieving)?;
    writeln!(output, "Activities:")?;
    if snapshot.activities.is_empty() {
        writeln!(output, "  (none)")?;
    } else {
        for activity in &snapshot.activities {
            writeln!(
                output,
                "  {}  {}",
                activity.label_for_shift(snapshot.shift),
                activity.message
            )?;
        }
    }

    writeln!(output, "Handover notes:")?;
    if snapshot.notes.is_empty() {
        writeln!(output, "  (none)")?;
    } else {
        for note in &snapshot.notes {
            writeln!(output, "  {}", note.message)?;
        }
    }
    writeln!(output, "Weather: {}", snapshot.weather)?;
    Ok(())
}

fn generate(directory: Option<PathBuf>, pdf: bool, output: &mut dyn Write) -> Result {
    let directory = match directory {
        Some(directory) => directory,
        None => std::env::current_dir()?,
    };
    let snapshot = load_active_snapshot()?;
    let path = if pdf {
        snapshot.export_pdf(&directory)?
    } else {
        snapshot.export_word(&directory)?
    };
    writeln!(output, "Created {}", path.display())?;
    Ok(())
}

fn publish_word(
    source: &Path,
    report_root: &Path,
    archive_root: &Path,
    output: &mut dyn Write,
) -> Result {
    let log = crate::open_log()?;
    let queue = publication_queue(&log)?;
    let id = queue.enqueue_word(source, report_root, archive_root)?;
    announce_job(id, output)?;
    finish_publication(&queue, id, output)
}

fn generate_and_publish(report_root: &Path, archive_root: &Path, output: &mut dyn Write) -> Result {
    let mut log = crate::open_log()?;
    let shift = log.active_shift()?;
    let snapshot = ReportSnapshot::load(&mut log, shift)?;
    let queue = publication_queue(&log)?;
    let id = queue.enqueue_snapshot(&snapshot, report_root, archive_root)?;
    announce_job(id, output)?;
    finish_publication(&queue, id, output)
}

fn retry_publication(raw_id: &std::ffi::OsStr, output: &mut dyn Write) -> Result {
    let text = raw_id.to_str().ok_or("publication ID must be Unicode")?;
    let id = text.parse::<i64>()?;
    let log = crate::open_log()?;
    let queue = publication_queue(&log)?;
    writeln!(output, "Retrying publication {id}")?;
    output.flush()?;
    finish_publication(&queue, id, output)
}

fn publication_jobs(output: &mut dyn Write) -> Result {
    let log = crate::open_log()?;
    let queue = publication_queue(&log)?;
    for job in queue.jobs()? {
        writeln!(output, "{}  {}  {}", job.id, job.stage, job.file_name)?;
    }
    Ok(())
}

fn finish_publication(queue: &PublicationQueue<'_>, id: i64, output: &mut dyn Write) -> Result {
    let published = queue.resume(id).map_err(|error| {
        format!(
            "publication {id} failed: {error}. Retry with --retry-publication {id}. Use --publication-jobs to review queued work."
        )
    })?;
    writeln!(
        output,
        "Published PDF: {}\nArchived Word report: {}",
        published.pdf.display(),
        published.archive.display()
    )?;
    Ok(())
}

fn announce_job(id: i64, output: &mut dyn Write) -> Result {
    writeln!(output, "Publication job {id}")?;
    output.flush()?;
    Ok(())
}

fn load_active_snapshot() -> Result<ReportSnapshot> {
    let mut log = crate::open_log()?;
    let shift = log.active_shift()?;
    Ok(ReportSnapshot::load(&mut log, shift)?)
}

fn publication_queue(log: &ShiftLog) -> Result<PublicationQueue<'_>> {
    let spool_root = default_database_path()?.with_file_name("publication");
    Ok(PublicationQueue::new(log, spool_root))
}
