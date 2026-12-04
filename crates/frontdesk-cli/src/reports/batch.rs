use std::io::Write;
use std::path::{Path, PathBuf};

use frontdesk_core::{bulk::publish_word_batch, default_database_path};

pub(super) fn publish(
    reports: &Path,
    archive: &Path,
    files: &[PathBuf],
    output: &mut dyn Write,
) -> crate::Result {
    let results = publish_word_batch(&default_database_path()?, files, reports, archive, 0)?;
    let mut failures = 0;
    for item in results {
        match item.outcome {
            Ok(report) => writeln!(
                output,
                "{} -> {}",
                item.source.display(),
                report.pdf.display()
            )?,
            Err(error) => {
                failures += 1;
                write!(output, "{}: {error}", item.source.display())?;
                if let Some(id) = item.job_id {
                    write!(output, " (job {id})")?;
                }
                writeln!(output)?;
            }
        }
    }
    if failures > 0 {
        return Err(format!("{failures} reports could not be published").into());
    }
    Ok(())
}
