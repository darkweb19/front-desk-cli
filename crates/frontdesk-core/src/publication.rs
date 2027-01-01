use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use thiserror::Error;

use crate::file_install::install_new_file;
use crate::pdf::{LibreOffice, PdfError};
use crate::publisher::ReportName;
use crate::reporting::{ExportError, ReportSnapshot};
use crate::{Shift, ShiftLog};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
pub enum PublicationStage {
    Queued = 0,
    PdfReady = 1,
    ArchivePending = 2,
    Complete = 3,
}

impl TryFrom<i64> for PublicationStage {
    type Error = PublicationError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Queued),
            1 => Ok(Self::PdfReady),
            2 => Ok(Self::ArchivePending),
            3 => Ok(Self::Complete),
            _ => Err(PublicationError::InvalidJob),
        }
    }
}

impl fmt::Display for PublicationStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Queued => "Queued",
            Self::PdfReady => "PDF ready",
            Self::ArchivePending => "Published, archive pending",
            Self::Complete => "Published and archived",
        })
    }
}

#[derive(Debug, Error)]
pub enum PublicationError {
    #[error("use a Word report named YYYYMMDD followed by one shift-code digit")]
    InvalidReportName,
    #[error("the source report is not a regular file")]
    InvalidSource,
    #[error("publication job {0} does not exist")]
    UnknownJob(i64),
    #[error("invalid data in the publication job")]
    InvalidJob,
    #[error("this publication job is already running. Try again after it finishes")]
    Busy,
    #[error("a file already exists at {0}")]
    Duplicate(PathBuf),
    #[error("the published PDF changed or is missing at {0}")]
    ChangedPublication(PathBuf),
    #[error("the archived Word report changed or is missing at {0}")]
    ChangedArchive(PathBuf),
    #[error("could not access the publication queue: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("publication file operation failed: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Export(#[from] ExportError),
    #[error(transparent)]
    Pdf(#[from] PdfError),
}

pub struct JobStatus {
    pub id: i64,
    pub file_name: String,
    pub stage: PublicationStage,
}

/// A report file that a publication job wrote or kept for a shift.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedReport {
    pub path: PathBuf,
    /// The report's own name. An archive copy can carry a suffix on disk.
    pub file_name: String,
}

#[derive(Debug)]
pub struct PublishedReport {
    pub pdf: PathBuf,
    pub archive: PathBuf,
}

struct Job {
    name: ReportName,
    stage: PublicationStage,
    spool_name: String,
    report_root: PathBuf,
    archive_root: PathBuf,
    archive_name: Option<String>,
}

/// A local publication journal with one worker per job and durable retries.
pub struct PublicationQueue<'a> {
    log: &'a ShiftLog,
    spool_root: PathBuf,
}

impl<'a> PublicationQueue<'a> {
    pub fn new(log: &'a ShiftLog, spool_root: PathBuf) -> Self {
        Self { log, spool_root }
    }

    /// Snapshot a manually selected Word file. The selected original stays in place.
    pub fn enqueue_word(
        &self,
        source: &Path,
        report_root: &Path,
        archive_root: &Path,
    ) -> Result<i64, PublicationError> {
        let name = ReportName::parse(source).ok_or(PublicationError::InvalidReportName)?;
        if !source.metadata()?.is_file() {
            return Err(PublicationError::InvalidSource);
        }
        self.enqueue(&name, report_root, archive_root, |path| {
            let mut input = File::open(source)?;
            if !input.metadata()?.is_file() {
                return Err(PublicationError::InvalidSource);
            }
            let mut snapshot = File::create_new(path)?;
            io::copy(&mut input, &mut snapshot)?;
            snapshot.sync_all()?;
            Ok(())
        })
    }

    pub fn enqueue_snapshot(
        &self,
        snapshot: &ReportSnapshot,
        report_root: &Path,
        archive_root: &Path,
    ) -> Result<i64, PublicationError> {
        let name = snapshot.report_name()?;
        self.enqueue(&name, report_root, archive_root, |path| {
            snapshot.write_word(path)?;
            Ok(())
        })
    }

    fn enqueue(
        &self,
        name: &ReportName,
        report_root: &Path,
        archive_root: &Path,
        write_source: impl FnOnce(&Path) -> Result<(), PublicationError>,
    ) -> Result<i64, PublicationError> {
        let report_root = normalized_root(report_root)?;
        let archive_root = normalized_root(archive_root)?;
        fs::create_dir_all(&self.spool_root)?;
        let spool = tempfile::Builder::new()
            .prefix("job-")
            .tempdir_in(&self.spool_root)?;
        write_source(&spool.path().join(name.word_basename()))?;
        let spool_name = spool
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(PublicationError::InvalidJob)?;
        self.log.connection.execute(
            "INSERT INTO publication_job (file_name, spool_name, report_root, archive_root, stage)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                name.word_basename(),
                spool_name,
                encode_path(&report_root),
                encode_path(&archive_root),
                PublicationStage::Queued as i64,
            ],
        )?;
        let _ = spool.keep();
        Ok(self.log.connection.last_insert_rowid())
    }

    pub fn jobs(&self) -> Result<Vec<JobStatus>, PublicationError> {
        let mut statement = self
            .log
            .connection
            .prepare("SELECT id, file_name, stage FROM publication_job ORDER BY id DESC")?;
        let mut rows = statement.query([])?;
        let mut jobs = Vec::new();
        while let Some(row) = rows.next()? {
            jobs.push(JobStatus {
                id: row.get(0)?,
                file_name: row.get(1)?,
                stage: PublicationStage::try_from(row.get::<_, i64>(2)?)?,
            });
        }
        Ok(jobs)
    }

    /// Where a shift's publication jobs keep its report, newest job first and,
    /// within a job, the queue's Word copy, the archived Word report, then the
    /// published PDF. Listing them does not check that the files still exist.
    pub fn recorded_reports(&self, shift: Shift) -> Result<Vec<RecordedReport>, PublicationError> {
        let mut statement = self
            .log
            .connection
            .prepare("SELECT id, file_name FROM publication_job ORDER BY id DESC")?;
        let jobs = statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut reports = Vec::new();
        for (id, file_name) in jobs {
            let matches = ReportName::parse(Path::new(&file_name)).is_some_and(|name| {
                name.date() == shift.date() && name.shift_code() == shift.code()
            });
            if !matches {
                continue;
            }
            let job = match self.load(id) {
                Ok(job) => job,
                Err(PublicationError::Database(error @ rusqlite::Error::SqliteFailure(..))) => {
                    return Err(error.into());
                }
                // One damaged job must not hide the files of the others.
                Err(_) => continue,
            };
            let word_name = job.name.word_basename();
            // Old binary Word files cannot be read; their published PDF can.
            if Path::new(word_name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("docx"))
            {
                let queued = self.spool_root.join(&job.spool_name).join(word_name);
                for path in std::iter::once(queued).chain(job.archive_path().ok()) {
                    reports.push(RecordedReport {
                        path,
                        file_name: word_name.to_owned(),
                    });
                }
            }
            // Before this stage, a PDF at the destination is another job's.
            if matches!(
                job.stage,
                PublicationStage::ArchivePending | PublicationStage::Complete
            ) {
                reports.push(RecordedReport {
                    path: job.name.destination_path(&job.report_root),
                    file_name: job.name.pdf_basename(),
                });
            }
        }
        Ok(reports)
    }

    pub fn resume(&self, id: i64) -> Result<PublishedReport, PublicationError> {
        self.resume_with(id, |word, output| {
            Ok(LibreOffice::discover()?.convert(word, output)?)
        })
    }

    pub(crate) fn resume_with(
        &self,
        id: i64,
        convert: impl FnOnce(&Path, &Path) -> Result<PathBuf, PublicationError>,
    ) -> Result<PublishedReport, PublicationError> {
        let _worker = self.lock_worker(id)?;
        let mut job = self.load(id)?;
        let spool = self.spool_root.join(&job.spool_name);
        let word = spool.join(job.name.word_basename());
        let staged_pdf = spool.join("validated.pdf");
        let pdf = job.name.destination_path(&job.report_root);

        if job.stage == PublicationStage::Complete {
            let archive = job.archive_path()?;
            if !files_match(&staged_pdf, &pdf)? {
                return Err(PublicationError::ChangedPublication(pdf));
            }
            if !files_match(&word, &archive)? {
                return Err(PublicationError::ChangedArchive(archive));
            }
            return Ok(PublishedReport { pdf, archive });
        }

        let mut fresh_pdf = false;
        if job.stage == PublicationStage::Queued {
            require_vacant(&pdf)?;
            let output = tempfile::tempdir_in(&spool)?;
            let converted = convert(&word, output.path())?;
            // No publication occurs until the ready state is committed. A
            // conversion interrupted before that can be recreated safely.
            match fs::remove_file(&staged_pdf) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            install_new_file(&converted, &staged_pdf)?;
            require_vacant(&pdf)?;
            self.claim_pdf_and_set_ready(id, &mut job, &pdf)?;
            fresh_pdf = true;
        }

        if job.stage == PublicationStage::PdfReady {
            // A v3 journal may already be ready without a claim. Claim it on
            // first retry; new jobs acquire the claim with the ready stage.
            self.ensure_claim(id, 0, &pdf)?;
            job.name.prepare_destination(&job.report_root)?;
            match install_new_file(&staged_pdf, &pdf) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if fresh_pdf || !files_match(&staged_pdf, &pdf)? {
                        self.reset_pdf(id, &mut job)?;
                        return Err(PublicationError::Duplicate(pdf));
                    }
                    // An interrupted install can already be in place. Only
                    // recover it when it is identical to the staged PDF.
                }
                Err(error) => return Err(error.into()),
            }
            self.set_stage(id, &mut job, PublicationStage::ArchivePending)?;
        }

        // Keep ownership until both the PDF and the archive are committed.
        // This also adds claims for archive-pending jobs from older versions.
        self.ensure_claim(id, 0, &pdf)?;
        if !files_match(&staged_pdf, &pdf)? {
            return Err(PublicationError::ChangedPublication(pdf));
        }
        let preferred = job.name.archive_path(&job.archive_root);
        let archive_dir = preferred.parent().ok_or(PublicationError::InvalidJob)?;
        fs::create_dir_all(archive_dir)?;
        loop {
            let fresh_archive = job.archive_name.is_none();
            if fresh_archive {
                self.reserve_archive(id, &mut job, &preferred)?;
            }
            let archive = job.archive_path()?;
            if !fresh_archive {
                match self.ensure_claim(id, 1, &archive) {
                    Ok(()) => {}
                    Err(PublicationError::Duplicate(_)) => {
                        // An old job's chosen path is owned by another job;
                        // use a distinct name instead of adopting its bytes.
                        self.clear_archive(id, &mut job)?;
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }
            match install_new_file(&word, &archive) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if fresh_archive || !files_match(&word, &archive)? {
                        self.clear_archive(id, &mut job)?;
                        continue;
                    }
                }
                Err(error) => return Err(error.into()),
            }
            self.complete(id, &mut job)?;
            return Ok(PublishedReport { pdf, archive });
        }
    }

    fn lock_worker(&self, id: i64) -> Result<File, PublicationError> {
        fs::create_dir_all(&self.spool_root)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.spool_root.join(format!(".job-{id}.lock")))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(PublicationError::Busy),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    fn claim_pdf_and_set_ready(
        &self,
        id: i64,
        job: &mut Job,
        pdf: &Path,
    ) -> Result<(), PublicationError> {
        let tx = self.log.connection.unchecked_transaction()?;
        if !claim(&tx, id, 0, pdf)? {
            return Err(PublicationError::Duplicate(pdf.to_owned()));
        }
        tx.execute(
            "UPDATE publication_job SET stage = ?2 WHERE id = ?1",
            params![id, PublicationStage::PdfReady as i64],
        )?;
        tx.commit()?;
        job.stage = PublicationStage::PdfReady;
        Ok(())
    }

    fn ensure_claim(&self, id: i64, kind: i64, path: &Path) -> Result<(), PublicationError> {
        if claim(&self.log.connection, id, kind, path)? {
            Ok(())
        } else {
            Err(PublicationError::Duplicate(path.to_owned()))
        }
    }

    fn reset_pdf(&self, id: i64, job: &mut Job) -> Result<(), PublicationError> {
        let tx = self.log.connection.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM publication_claim WHERE kind = 0 AND job_id = ?1",
            [id],
        )?;
        tx.execute(
            "UPDATE publication_job SET stage = ?2 WHERE id = ?1",
            params![id, PublicationStage::Queued as i64],
        )?;
        tx.commit()?;
        job.stage = PublicationStage::Queued;
        Ok(())
    }

    fn reserve_archive(
        &self,
        id: i64,
        job: &mut Job,
        preferred: &Path,
    ) -> Result<(), PublicationError> {
        let original = job.name.word_basename();
        let (stem, extension) = original
            .rsplit_once('.')
            .ok_or(PublicationError::InvalidJob)?;
        for suffix in 0_u32.. {
            let name = match suffix {
                0 => original.to_owned(),
                1 => format!("{stem}-{}.{extension}", job.spool_name),
                _ => format!("{stem}-{}-{}.{extension}", job.spool_name, suffix - 1),
            };
            let path = preferred.with_file_name(&name);
            if path_present(&path)? {
                continue;
            }
            let tx = self.log.connection.unchecked_transaction()?;
            if !claim(&tx, id, 1, &path)? {
                continue;
            }
            tx.execute(
                "UPDATE publication_job SET archive_name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
            tx.commit()?;
            job.archive_name = Some(name);
            return Ok(());
        }
        unreachable!()
    }

    fn clear_archive(&self, id: i64, job: &mut Job) -> Result<(), PublicationError> {
        let tx = self.log.connection.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM publication_claim WHERE kind = 1 AND job_id = ?1",
            [id],
        )?;
        tx.execute(
            "UPDATE publication_job SET archive_name = NULL WHERE id = ?1",
            [id],
        )?;
        tx.commit()?;
        job.archive_name = None;
        Ok(())
    }

    fn complete(&self, id: i64, job: &mut Job) -> Result<(), PublicationError> {
        let tx = self.log.connection.unchecked_transaction()?;
        tx.execute(
            "UPDATE publication_job SET stage = ?2 WHERE id = ?1",
            params![id, PublicationStage::Complete as i64],
        )?;
        tx.execute("DELETE FROM publication_claim WHERE job_id = ?1", [id])?;
        tx.commit()?;
        job.stage = PublicationStage::Complete;
        Ok(())
    }

    fn load(&self, id: i64) -> Result<Job, PublicationError> {
        let row = self
            .log
            .connection
            .query_row(
                "SELECT file_name, spool_name, report_root, archive_root, stage, archive_name
             FROM publication_job WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or(PublicationError::UnknownJob(id))?;
        let (file, spool_name, report_root, archive_root, stage, archive_name) = row;
        let name = ReportName::parse(Path::new(&file)).ok_or(PublicationError::InvalidJob)?;
        if !is_spool_name(&spool_name) {
            return Err(PublicationError::InvalidJob);
        }
        Ok(Job {
            name,
            spool_name,
            stage: PublicationStage::try_from(stage)?,
            report_root: decode_path(report_root)?,
            archive_root: decode_path(archive_root)?,
            archive_name,
        })
    }

    fn set_stage(
        &self,
        id: i64,
        job: &mut Job,
        stage: PublicationStage,
    ) -> Result<(), PublicationError> {
        self.log.connection.execute(
            "UPDATE publication_job SET stage = ?2 WHERE id = ?1",
            params![id, stage as i64],
        )?;
        job.stage = stage;
        Ok(())
    }
}

pub(crate) fn is_spool_name(name: &str) -> bool {
    name.starts_with("job-")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

impl Job {
    fn archive_path(&self) -> Result<PathBuf, PublicationError> {
        let name = self
            .archive_name
            .as_deref()
            .ok_or(PublicationError::InvalidJob)?;
        if name.is_empty() || name.contains(['/', '\\', ':']) || matches!(name, "." | "..") {
            return Err(PublicationError::InvalidJob);
        }
        Ok(self
            .name
            .archive_path(&self.archive_root)
            .with_file_name(name))
    }
}

fn path_present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn require_vacant(path: &Path) -> Result<(), PublicationError> {
    if path_present(path)? {
        return Err(PublicationError::Duplicate(path.to_path_buf()));
    }
    Ok(())
}

fn normalized_root(root: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(root)?;
    Ok(fs::canonicalize(&absolute).unwrap_or(absolute))
}

// Resolve existing parents so alternate symlink paths to the same folder do
// not produce different claims. The destination name may not yet exist.
fn claim_key(path: &Path) -> io::Result<Vec<u8>> {
    let mut parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing destination parent"))?;
    let mut tail = vec![
        path.file_name()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "missing destination filename")
            })?
            .to_os_string(),
    ];
    while !parent.exists() {
        if let Some(name) = parent.file_name() {
            tail.push(name.to_os_string());
        }
        parent = parent.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing existing destination parent",
            )
        })?;
    }
    let mut normalized = fs::canonicalize(parent)?;
    for name in tail.iter().rev() {
        normalized.push(name);
    }
    Ok(encode_path(&normalized))
}

fn claim(
    connection: &rusqlite::Connection,
    id: i64,
    kind: i64,
    path: &Path,
) -> Result<bool, PublicationError> {
    let key = claim_key(path)?;
    let owner: i64 = connection.query_row(
        "INSERT INTO publication_claim (kind, path, job_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (kind, path) DO UPDATE SET job_id = publication_claim.job_id
         RETURNING job_id",
        params![kind, key, id],
        |row| row.get(0),
    )?;
    Ok(owner == id)
}

fn files_match(expected: &Path, actual: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(actual) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut expected = File::open(expected)?;
    let mut actual = File::open(actual)?;
    let mut remaining = expected.metadata()?.len();
    if metadata.len() != remaining {
        return Ok(false);
    }
    let mut left = [0_u8; 8192];
    let mut right = [0_u8; 8192];
    while remaining > 0 {
        let count = remaining.min(left.len() as u64) as usize;
        expected.read_exact(&mut left[..count])?;
        actual.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
        remaining -= count as u64;
    }
    Ok(actual.metadata()?.len() == metadata.len())
}

// Queue paths are local to the machine. Keep native path units losslessly.
#[cfg(unix)]
fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(unix)]
fn decode_path(data: Vec<u8>) -> Result<PathBuf, PublicationError> {
    use std::os::unix::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_vec(data));
    if !path.is_absolute() {
        return Err(PublicationError::InvalidJob);
    }
    Ok(path)
}

#[cfg(windows)]
fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(windows)]
fn decode_path(data: Vec<u8>) -> Result<PathBuf, PublicationError> {
    use std::os::windows::ffi::OsStringExt;
    let units = data.chunks_exact(2);
    if !units.remainder().is_empty() {
        return Err(PublicationError::InvalidJob);
    }
    let units: Vec<_> = units
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
    if !path.is_absolute() {
        return Err(PublicationError::InvalidJob);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORD_NAME: &str = "202608152.DOCX";
    const SOURCE: &[u8] = b"staged Word source";
    const PDF: &[u8] = b"output from a successful adapter";

    struct Fixture {
        workspace: tempfile::TempDir,
        source: PathBuf,
        reports: PathBuf,
        archive: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let workspace = tempfile::tempdir().unwrap();
            // The queue canonicalizes existing roots. Windows temporary paths
            // may use short names, and macOS exposes /var through a symlink.
            let root = fs::canonicalize(workspace.path()).unwrap();
            let source = root.join(WORD_NAME);
            let reports = root.join("reports");
            let archive = root.join("archive");
            fs::write(&source, SOURCE).unwrap();
            fs::create_dir(&reports).unwrap();
            Self {
                workspace,
                source,
                reports,
                archive,
            }
        }

        fn log(&self) -> ShiftLog {
            ShiftLog::open(self.workspace.path().join("data.sqlite3")).unwrap()
        }

        fn queue<'a>(&self, log: &'a ShiftLog) -> PublicationQueue<'a> {
            PublicationQueue::new(log, self.workspace.path().join("publication"))
        }

        fn enqueue(&self, queue: &PublicationQueue<'_>) -> i64 {
            queue
                .enqueue_word(&self.source, &self.reports, &self.archive)
                .unwrap()
        }
    }

    fn convert(word: &Path, output: &Path) -> Result<PathBuf, PublicationError> {
        assert_eq!(fs::read(word)?, SOURCE);
        let pdf = output.join("converted.pdf");
        fs::write(&pdf, PDF)?;
        Ok(pdf)
    }

    #[test]
    fn existing_pdf_blocks_conversion_and_leaves_the_word_file_available() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let report = ReportName::parse(&fixture.source).unwrap();
        let destination = report.prepare_destination(&fixture.reports).unwrap();
        fs::write(&destination, b"existing report").unwrap();
        let id = fixture.enqueue(&queue);

        let error = queue
            .resume_with(id, |_, _| panic!("duplicate should not be converted"))
            .unwrap_err();

        assert!(matches!(error, PublicationError::Duplicate(path) if path == destination));
        assert_eq!(fs::read(destination).unwrap(), b"existing report");
        assert_eq!(fs::read(&fixture.source).unwrap(), SOURCE);
        assert!(!fixture.archive.exists());
        assert_eq!(queue.jobs().unwrap()[0].stage, PublicationStage::Queued);
    }

    #[test]
    fn retries_archiving_after_reopen_without_reconverting_or_recapturing_input() {
        let fixture = Fixture::new();
        // A regular file at the archive root forces archiving to fail.
        fs::write(&fixture.archive, b"temporarily unavailable").unwrap();
        let id = {
            let log = fixture.log();
            let queue = fixture.queue(&log);
            let id = fixture.enqueue(&queue);
            assert!(queue.resume_with(id, convert).is_err());
            assert_eq!(
                queue.jobs().unwrap()[0].stage,
                PublicationStage::ArchivePending
            );
            id
        };
        fs::remove_file(&fixture.archive).unwrap();
        fs::write(&fixture.source, b"updated original").unwrap();

        let log = fixture.log();
        let queue = fixture.queue(&log);
        let published = queue
            .resume_with(id, |_, _| panic!("published PDF should not be converted"))
            .unwrap();

        assert_eq!(fs::read(&published.pdf).unwrap(), PDF);
        assert_eq!(fs::read(&published.archive).unwrap(), SOURCE);
        assert_eq!(fs::read(&fixture.source).unwrap(), b"updated original");
        assert_eq!(queue.jobs().unwrap()[0].stage, PublicationStage::Complete);
        let repeated = queue
            .resume_with(id, |_, _| panic!("finished job should not be converted"))
            .unwrap();
        assert_eq!(published.archive, repeated.archive);
    }

    #[test]
    fn recovers_an_interrupted_pdf_install_by_matching_the_saved_artifact() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let id = fixture.enqueue(&queue);
        let mut job = queue.load(id).unwrap();
        let spool = queue.spool_root.join(&job.spool_name);
        fs::write(spool.join("validated.pdf"), PDF).unwrap();
        queue
            .set_stage(id, &mut job, PublicationStage::PdfReady)
            .unwrap();
        let destination = job.name.prepare_destination(&fixture.reports).unwrap();
        fs::write(&destination, PDF).unwrap();

        let result = queue
            .resume_with(id, |_, _| panic!("ready PDF should not be converted"))
            .unwrap();

        assert_eq!(result.pdf, destination);
        assert_eq!(fs::read(result.archive).unwrap(), SOURCE);
        assert_eq!(queue.jobs().unwrap()[0].stage, PublicationStage::Complete);
    }

    #[test]
    fn chooses_an_archive_suffix_without_replacing_an_existing_word_file() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let id = fixture.enqueue(&queue);
        let preferred = fixture.archive.join("202608").join(WORD_NAME);
        fs::create_dir_all(preferred.parent().unwrap()).unwrap();
        fs::write(&preferred, b"older archived report").unwrap();

        let result = queue.resume_with(id, convert).unwrap();

        assert_ne!(result.archive, preferred);
        assert_eq!(result.archive.parent(), preferred.parent());
        assert_eq!(fs::read(&preferred).unwrap(), b"older archived report");
        assert_eq!(fs::read(&result.archive).unwrap(), SOURCE);
    }

    #[test]
    fn ready_jobs_wait_for_the_current_worker() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let id = fixture.enqueue(&queue);
        let worker = queue.lock_worker(id).unwrap();

        assert!(matches!(
            queue.resume_with(id, |_, _| unreachable!()),
            Err(PublicationError::Busy)
        ));
        assert_eq!(queue.jobs().unwrap()[0].stage, PublicationStage::Queued);

        drop(worker);
        assert!(queue.resume_with(id, convert).is_ok());
    }

    #[test]
    fn resume_refuses_a_replaced_pdf_before_archiving() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        fs::write(&fixture.archive, b"temporarily unavailable").unwrap();
        let id = fixture.enqueue(&queue);
        assert!(queue.resume_with(id, convert).is_err());
        assert_eq!(
            queue.jobs().unwrap()[0].stage,
            PublicationStage::ArchivePending
        );
        fs::remove_file(&fixture.archive).unwrap();

        let report = ReportName::parse(&fixture.source).unwrap();
        let actual = report.destination_path(&fixture.reports);
        fs::write(&actual, b"externally replaced PDF").unwrap();

        let error = queue
            .resume_with(id, |_, _| panic!("published PDF should not be converted"))
            .unwrap_err();
        assert!(matches!(error, PublicationError::ChangedPublication(path) if path == actual));
        assert!(!fixture.archive.exists());
        assert_eq!(fs::read(&fixture.source).unwrap(), SOURCE);
    }

    #[test]
    fn competing_jobs_cannot_adopt_another_jobs_identical_pdf() {
        let fixture = Fixture::new();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let first = fixture.enqueue(&queue);
        let second = fixture.enqueue(&queue);
        let mut job = queue.load(first).unwrap();
        let staged = queue.spool_root.join(&job.spool_name).join("validated.pdf");
        fs::write(staged, PDF).unwrap();
        let destination = job.name.destination_path(&fixture.reports);
        queue
            .claim_pdf_and_set_ready(first, &mut job, &destination)
            .unwrap();

        let failure = queue.resume_with(second, convert).unwrap_err();
        assert!(matches!(failure, PublicationError::Duplicate(ref path) if *path == destination));
        assert!(!destination.exists());
        let result = queue
            .resume_with(first, |_, _| panic!("PDF is already staged"))
            .unwrap();
        assert_eq!(fs::read(result.pdf).unwrap(), PDF);
        assert!(matches!(
            queue.resume_with(second, |_, _| panic!("duplicate should not convert")),
            Err(PublicationError::Duplicate(_))
        ));
    }

    #[test]
    fn archive_reservations_choose_distinct_names_across_jobs() {
        let fixture = Fixture::new();
        let other_reports = fixture.workspace.path().join("other-reports");
        fs::create_dir(&other_reports).unwrap();
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let first = fixture.enqueue(&queue);
        let second = queue
            .enqueue_word(&fixture.source, &other_reports, &fixture.archive)
            .unwrap();
        let mut first_job = queue.load(first).unwrap();
        let preferred = first_job.name.archive_path(&fixture.archive);
        fs::create_dir_all(preferred.parent().unwrap()).unwrap();
        queue
            .reserve_archive(first, &mut first_job, &preferred)
            .unwrap();

        let second_result = queue.resume_with(second, convert).unwrap();
        assert_ne!(second_result.archive, preferred);
        let first_result = queue.resume_with(first, convert).unwrap();
        assert_eq!(first_result.archive, preferred);
        assert_eq!(fs::read(first_result.archive).unwrap(), SOURCE);
        assert_eq!(fs::read(second_result.archive).unwrap(), SOURCE);
    }

    #[test]
    fn migration_preserves_a_v3_job_ready_for_interrupted_install_recovery() {
        let fixture = Fixture::new();
        let id = {
            let log = fixture.log();
            let queue = fixture.queue(&log);
            let id = fixture.enqueue(&queue);
            let mut job = queue.load(id).unwrap();
            fs::write(
                queue.spool_root.join(&job.spool_name).join("validated.pdf"),
                PDF,
            )
            .unwrap();
            queue
                .set_stage(id, &mut job, PublicationStage::PdfReady)
                .unwrap();
            let destination = job.name.prepare_destination(&fixture.reports).unwrap();
            fs::write(destination, PDF).unwrap();
            log.connection
                .execute_batch(
                    "DROP TABLE shift_weather;
                     DROP TABLE imported_report; DROP TABLE shift_guards; DROP TABLE guard_preset;
                     DROP TABLE guard_profile; DROP TABLE publication_claim;
                     DROP TABLE shift_draft; PRAGMA user_version = 3;",
                )
                .unwrap();
            id
        };
        let log = fixture.log();
        let queue = fixture.queue(&log);
        let result = queue
            .resume_with(id, |_, _| panic!("ready PDF should not be converted"))
            .unwrap();
        assert_eq!(fs::read(result.pdf).unwrap(), PDF);
        assert_eq!(fs::read(result.archive).unwrap(), SOURCE);
    }

    #[test]
    fn recorded_reports_list_newest_jobs_first_and_skip_damaged_ones() {
        let directory = tempfile::tempdir().unwrap();
        let log = ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        let spool = directory.path().join("publication");
        let reports = directory.path().join("reports");
        let archive = directory.path().join("archive");
        let add = |file_name: &str, spool_name: &str, stage: i64, archive_name: Option<&str>| {
            log.connection
                .execute(
                    "INSERT INTO publication_job
                     (file_name, spool_name, report_root, archive_root, stage, archive_name)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        file_name,
                        spool_name,
                        encode_path(&reports),
                        encode_path(&archive),
                        stage,
                        archive_name
                    ],
                )
                .unwrap();
        };
        add("202608152.doc", "job-old", 3, Some("202608152.doc"));
        add("202608152.docx", "../outside", 3, None);
        add("202608152.docx", "job-damaged", 3, None);
        log.connection
            .execute(
                "UPDATE publication_job SET report_root = ?1 WHERE spool_name = 'job-damaged'",
                params![encode_path(Path::new("relative"))],
            )
            .unwrap();
        add("202608153.docx", "job-other", 3, None);
        add(
            "202608152.docx",
            "job-done",
            3,
            Some("202608152-job-done.docx"),
        );
        add("202608152.DOCX", "job-queued", 0, None);

        let listed = PublicationQueue::new(&log, spool.clone())
            .recorded_reports(Shift::parse("2026-08-15", 2).unwrap())
            .unwrap();
        let name = ReportName::parse(Path::new("202608152.docx")).unwrap();
        let expected = [
            (spool.join("job-queued/202608152.DOCX"), "202608152.DOCX"),
            (spool.join("job-done/202608152.docx"), "202608152.docx"),
            (
                name.archive_path(&archive)
                    .with_file_name("202608152-job-done.docx"),
                "202608152.docx",
            ),
            (name.destination_path(&reports), "202608152.pdf"),
            (name.destination_path(&reports), "202608152.pdf"),
        ]
        .map(|(path, file_name)| RecordedReport {
            path,
            file_name: file_name.to_owned(),
        });
        assert_eq!(listed, expected);
    }
}
