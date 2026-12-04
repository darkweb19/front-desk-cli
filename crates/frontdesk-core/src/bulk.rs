//! Durable, bounded parallel publication of existing Word reports.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::thread;

use thiserror::Error;

use crate::ShiftLog;
use crate::pdf::LibreOffice;
use crate::publication::{PublicationError, PublicationQueue, PublishedReport};

const MAX_WORKERS: usize = 8;

#[derive(Debug, Error)]
pub enum BatchError {
    #[error("Could not open the publication queue: {0}")]
    Queue(#[from] crate::Error),
}

/// Outcome for one input, in the same order as the input list. Once a job is
/// queued its ID is returned even if conversion or archiving fails, allowing a
/// later retry from the committed publication stage.
#[derive(Debug)]
pub struct BatchItemResult {
    pub source: PathBuf,
    pub job_id: Option<i64>,
    pub outcome: Result<PublishedReport, String>,
}

/// Snapshot all selected Word files into the durable queue, then publish them
/// using at most eight independent LibreOffice workers. Passing zero selects a
/// CPU-based limit. Selected originals are never moved or deleted.
pub fn publish_word_batch(
    database_path: &Path,
    sources: &[PathBuf],
    report_root: &Path,
    archive_root: &Path,
    max_workers: usize,
) -> Result<Vec<BatchItemResult>, BatchError> {
    publish_with(
        database_path,
        sources,
        report_root,
        archive_root,
        max_workers,
        &|word, output| Ok(LibreOffice::discover()?.convert(word, output)?),
    )
}

fn publish_with(
    database_path: &Path,
    sources: &[PathBuf],
    report_root: &Path,
    archive_root: &Path,
    max_workers: usize,
    convert: &(impl Fn(&Path, &Path) -> Result<PathBuf, PublicationError> + Sync),
) -> Result<Vec<BatchItemResult>, BatchError> {
    let spool = database_path.with_file_name("publication");
    let log = ShiftLog::open(database_path)?;
    let queue = PublicationQueue::new(&log, spool.clone());
    let mut pending = VecDeque::new();
    let mut results = Vec::with_capacity(sources.len());
    for source in sources {
        let queued = queue.enqueue_word(source, report_root, archive_root);
        let (job_id, outcome) = match queued {
            Ok(id) => {
                pending.push_back((results.len(), id));
                (
                    Some(id),
                    Err(format!("Publication worker stopped; retry job {id}.")),
                )
            }
            Err(error) => (None, Err(error.to_string())),
        };
        results.push(BatchItemResult {
            source: source.clone(),
            job_id,
            outcome,
        });
    }
    drop(log);

    let workers = worker_limit(max_workers).min(pending.len());
    if workers == 0 {
        return Ok(results);
    }
    let pending = Mutex::new(pending);
    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let sender = sender.clone();
            let pending = &pending;
            let spool = &spool;
            handles.push(scope.spawn(move || {
                let log = ShiftLog::open(database_path).map_err(|error| error.to_string());
                loop {
                    let next = match pending.lock() {
                        Ok(mut pending) => pending.pop_front(),
                        Err(_) => return,
                    };
                    let Some((index, id)) = next else { break };
                    let result = match &log {
                        Ok(log) => PublicationQueue::new(log, spool.clone())
                            .resume_with(id, |word, output| convert(word, output))
                            .map_err(|error| error.to_string()),
                        Err(error) => Err(format!("Could not open publication queue: {error}")),
                    };
                    if sender.send((index, result)).is_err() {
                        break;
                    }
                }
            }));
        }
        // If a worker panics, any unreported queued item retains its retry ID.
        for handle in handles {
            let _ = handle.join();
        }
    });
    drop(sender);
    for (index, outcome) in receiver {
        results[index].outcome = outcome;
    }
    Ok(results)
}

fn worker_limit(requested: usize) -> usize {
    if requested == 0 {
        thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, MAX_WORKERS)
    } else {
        requested.clamp(1, MAX_WORKERS)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::publication::PublicationStage;

    #[test]
    fn queues_before_parallel_work_and_reports_failures_per_file() {
        let tmp = tempfile::tempdir().unwrap();
        let database = tmp.path().join("data.sqlite3");
        let reports = tmp.path().join("daily");
        let archive = tmp.path().join("archive");
        fs::create_dir(&reports).unwrap();
        let sources: Vec<_> = ["202608152.docx", "202609152.DOC", "bad.docx"]
            .into_iter()
            .map(|name| tmp.path().join(name))
            .collect();
        for source in &sources {
            fs::write(source, b"source").unwrap();
        }
        let barrier = Barrier::new(2);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let results = publish_with(&database, &sources, &reports, &archive, 2, &|_, output| {
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(count, Ordering::SeqCst);
            let log = ShiftLog::open(&database).unwrap();
            let queue = PublicationQueue::new(&log, database.with_file_name("publication"));
            assert_eq!(queue.jobs().unwrap().len(), 2);
            barrier.wait();
            let pdf = output.join("converted.pdf");
            fs::write(&pdf, b"pdf bytes")?;
            active.fetch_sub(1, Ordering::SeqCst);
            Ok(pdf)
        })
        .unwrap();
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert!(results[0].outcome.is_ok());
        assert!(results[1].outcome.is_ok());
        assert!(results[2].outcome.is_err());
        assert!(results[0].job_id.is_some() && results[1].job_id.is_some());
        assert!(results[2].job_id.is_none());
        assert!(sources.iter().all(|source| source.exists()));
        assert!(
            reports
                .join("2026 Shift Reports/SHIFT REPORT - AUGUST 2026/202608152.pdf")
                .is_file()
        );
        assert!(
            reports
                .join("2026 Shift Reports/SHIFT REPORT - SEPTEMBER 2026/202609152.pdf")
                .is_file()
        );
        let log = ShiftLog::open(&database).unwrap();
        let jobs = PublicationQueue::new(&log, database.with_file_name("publication"))
            .jobs()
            .unwrap();
        assert!(
            jobs.iter()
                .all(|job| job.stage == PublicationStage::Complete)
        );
    }

    #[test]
    fn duplicate_destinations_in_a_parallel_batch_never_overwrite_or_share_success() {
        let tmp = tempfile::tempdir().unwrap();
        let database = tmp.path().join("data.sqlite3");
        let reports = tmp.path().join("daily");
        let archive = tmp.path().join("archive");
        fs::create_dir(&reports).unwrap();
        let left = tmp.path().join("left");
        let right = tmp.path().join("right");
        fs::create_dir(&left).unwrap();
        fs::create_dir(&right).unwrap();
        let sources = [left.join("202608152.docx"), right.join("202608152.docx")];
        for source in &sources {
            fs::write(source, b"same source").unwrap();
        }
        let barrier = Barrier::new(2);
        let results = publish_with(&database, &sources, &reports, &archive, 2, &|_, output| {
            barrier.wait();
            let pdf = output.join("converted.pdf");
            fs::write(&pdf, b"same pdf")?;
            Ok(pdf)
        })
        .unwrap();
        assert_eq!(
            results
                .iter()
                .filter(|result| result.outcome.is_ok())
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| result.outcome.is_err())
                .count(),
            1
        );
        assert!(results.iter().all(|result| result.job_id.is_some()));
        assert!(sources.iter().all(|source| source.exists()));
        let destination =
            reports.join("2026 Shift Reports/SHIFT REPORT - AUGUST 2026/202608152.pdf");
        assert_eq!(fs::read(destination).unwrap(), b"same pdf");
        assert_eq!(fs::read_dir(archive.join("202608")).unwrap().count(), 1);
    }

    #[test]
    fn failed_conversion_retains_a_retryable_job_and_source() {
        let tmp = tempfile::tempdir().unwrap();
        let database = tmp.path().join("data.sqlite3");
        let reports = tmp.path().join("daily");
        fs::create_dir(&reports).unwrap();
        let source = tmp.path().join("202608152.docx");
        fs::write(&source, b"source").unwrap();
        let results = publish_with(
            &database,
            std::slice::from_ref(&source),
            &reports,
            &tmp.path().join("archive"),
            3,
            &|_, _| {
                Err(PublicationError::Io(std::io::Error::other(
                    "conversion failed",
                )))
            },
        )
        .unwrap();
        assert!(results[0].job_id.is_some());
        assert!(results[0].outcome.is_err());
        assert_eq!(fs::read(source).unwrap(), b"source");
        let log = ShiftLog::open(&database).unwrap();
        let jobs = PublicationQueue::new(&log, database.with_file_name("publication"))
            .jobs()
            .unwrap();
        assert_eq!(jobs[0].stage, PublicationStage::Queued);
    }

    #[test]
    fn worker_count_has_a_fixed_upper_bound() {
        assert_eq!(worker_limit(100), 8);
        assert_eq!(worker_limit(1), 1);
        assert!((1..=8).contains(&worker_limit(0)));
    }
}
