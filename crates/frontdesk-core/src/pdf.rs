//! PDF rendering and validation, including isolated LibreOffice conversion.
//!
//! The caller provides a private, existing per-job output directory. The
//! converter stages a copy of the Word document and a fresh LibreOffice
//! profile in a unique subdirectory, then installs the validated PDF without
//! replacing an existing file.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_CAPTURE_BYTES: u64 = 1024 * 1024;
const MAX_DIAGNOSTIC_BYTES: usize = 8 * 1024;

/// Errors returned while discovering LibreOffice, converting a Word file, or
/// validating a generated PDF.
#[derive(Debug, Error)]
pub enum PdfError {
    #[error("Install LibreOffice or set FRONTDESK_SOFFICE to its executable")]
    NotFound,
    #[error("FRONTDESK_SOFFICE does not point to an executable file: {0}")]
    InvalidExecutable(PathBuf),
    #[error("the source must be a regular .doc or .docx file: {0}")]
    UnsupportedSource(PathBuf),
    #[error("the output directory must already exist and be a directory: {0}")]
    InvalidOutputDirectory(PathBuf),
    #[error("a PDF already exists at the expected output path: {0}")]
    OutputAlreadyExists(PathBuf),
    #[error("could not {action}: {source}")]
    Io {
        action: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("could not build a file URL for the LibreOffice profile: {0}")]
    InvalidProfilePath(PathBuf),
    #[error("could not start LibreOffice at {executable}: {source}")]
    Start {
        executable: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("LibreOffice conversion exceeded its deadline: {diagnostics}")]
    Timeout { diagnostics: String },
    #[error("LibreOffice produced excessive diagnostic output: {diagnostics}")]
    ExcessiveOutput { diagnostics: String },
    #[error("LibreOffice exited with status {status}: {diagnostics}")]
    ConversionFailed { status: String, diagnostics: String },
    #[error("invalid PDF at {path}: {reason}")]
    InvalidPdf { path: PathBuf, reason: String },
    #[error("could not render the generated Word report as PDF: {0}")]
    Render(#[from] docxide_pdf::Error),
}

/// Render the app's own validated DOCX template without spawning an office suite.
pub(crate) fn render_word_pdf(word: &[u8], name: &Path) -> Result<Vec<u8>, PdfError> {
    let options = docxide_pdf::ConvertOptions::new().compression(docxide_pdf::Compression::Fast);
    let bytes = docxide_pdf::convert(word, &options)?.pdf;
    validate_document(lopdf::Document::load_mem(&bytes), name)?;
    Ok(bytes)
}

/// A LibreOffice executable selected for isolated Word-to-PDF conversion.
#[derive(Clone, Debug)]
pub struct LibreOffice {
    executable: PathBuf,
    timeout: Duration,
}

impl LibreOffice {
    /// Find LibreOffice using `FRONTDESK_SOFFICE`, standard install paths, and
    /// `PATH`. An explicitly configured but invalid override is reported
    /// instead of silently selecting a different installation.
    pub fn discover() -> Result<Self, PdfError> {
        if let Some(override_path) = std::env::var_os("FRONTDESK_SOFFICE") {
            let path = PathBuf::from(override_path);
            if let Some(resolved) = resolve_executable(&path) {
                return Ok(Self::new(resolved));
            }
            return Err(PdfError::InvalidExecutable(path));
        }

        for candidate in default_candidates() {
            if let Some(resolved) = resolve_executable(&candidate) {
                return Ok(Self::new(resolved));
            }
        }

        for candidate in path_candidates(&default_path_names()) {
            if let Some(resolved) = resolve_executable(&candidate) {
                return Ok(Self::new(resolved));
            }
        }

        Err(PdfError::NotFound)
    }

    /// Use a specific executable. The path is made absolute when possible;
    /// discovery and process-start errors are reported separately.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let executable = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map(|directory| directory.join(&path))
                .unwrap_or(path)
        };
        Self {
            executable,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Return the selected executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Convert a `.doc` or `.docx` source to a validated PDF in `output_dir`.
    ///
    /// `output_dir` must already exist and must be private to this conversion
    /// job. The generated PDF uses the source basename with a `.pdf`
    /// extension. Existing output paths are never overwritten.
    pub fn convert(&self, source: &Path, output_dir: &Path) -> Result<PathBuf, PdfError> {
        let (source_name, _extension) = source_name_and_extension(source)?;
        let output_name = pdf_name(&source_name);

        let output_dir = fs::canonicalize(output_dir).map_err(|source| PdfError::Io {
            action: "resolve the output directory",
            source,
        })?;
        if !output_dir.is_dir() {
            return Err(PdfError::InvalidOutputDirectory(output_dir));
        }

        let final_pdf = output_dir.join(&output_name);
        if path_exists(&final_pdf)? {
            return Err(PdfError::OutputAlreadyExists(final_pdf));
        }

        let source_metadata = fs::metadata(source).map_err(|source_error| PdfError::Io {
            action: "read the Word source metadata",
            source: source_error,
        })?;
        if !source_metadata.is_file() {
            return Err(PdfError::UnsupportedSource(source.to_owned()));
        }

        let work = tempfile::Builder::new()
            .prefix(".frontdesk-lo-")
            .tempdir_in(&output_dir)
            .map_err(|source| PdfError::Io {
                action: "create a private conversion directory",
                source,
            })?;
        let profile_dir = work.path().join("profile");
        let converted_dir = work.path().join("converted");
        fs::create_dir(&profile_dir).map_err(|source| PdfError::Io {
            action: "create a private LibreOffice profile",
            source,
        })?;
        fs::create_dir(&converted_dir).map_err(|source| PdfError::Io {
            action: "create a private conversion output directory",
            source,
        })?;

        let staged_input = work.path().join(&source_name);
        copy_source(source, &staged_input)?;

        let profile_dir = fs::canonicalize(&profile_dir).map_err(|source| PdfError::Io {
            action: "resolve the LibreOffice profile path",
            source,
        })?;
        let profile_url = url::Url::from_directory_path(&profile_dir)
            .map_err(|()| PdfError::InvalidProfilePath(profile_dir.clone()))?;

        let output_log = work.path().join("stdout.log");
        let error_log = work.path().join("stderr.log");
        let stdout = File::create(&output_log).map_err(|source| PdfError::Io {
            action: "create a private LibreOffice stdout log",
            source,
        })?;
        let stderr = File::create(&error_log).map_err(|source| PdfError::Io {
            action: "create a private LibreOffice stderr log",
            source,
        })?;

        let mut command = Command::new(&self.executable);
        command
            .arg("--headless")
            .arg("--nologo")
            .arg("--nodefault")
            .arg("--nolockcheck")
            .arg("--nofirststartwizard")
            .arg(format!("-env:UserInstallation={profile_url}"))
            .arg("--convert-to")
            .arg("pdf:writer_pdf_Export")
            .arg("--outdir")
            .arg(&converted_dir)
            .arg(&staged_input)
            .current_dir(self.executable.parent().unwrap_or(work.path()))
            .env_remove("PYTHONHOME")
            .env_remove("PYTHONPATH")
            .env_remove("UNO_PATH")
            .env_remove("URE_BOOTSTRAP")
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));

        configure_process_group(&mut command);

        let mut child = command.spawn().map_err(|source| PdfError::Start {
            executable: self.executable.clone(),
            source,
        })?;

        let status = match wait_for_process(&mut child, self.timeout, &output_log, &error_log) {
            Ok(WaitOutcome::Finished(status)) => status,
            Ok(WaitOutcome::TimedOut) => {
                let diagnostics = read_diagnostics(&output_log, &error_log);
                return Err(PdfError::Timeout { diagnostics });
            }
            Ok(WaitOutcome::OutputLimit) => {
                let diagnostics = read_diagnostics(&output_log, &error_log);
                return Err(PdfError::ExcessiveOutput { diagnostics });
            }
            Err(source) => {
                terminate_process_tree(&mut child);
                return Err(PdfError::Io {
                    action: "wait for LibreOffice",
                    source,
                });
            }
        };

        let diagnostics = read_diagnostics(&output_log, &error_log);
        if !status.success() {
            return Err(PdfError::ConversionFailed {
                status: status_label(status),
                diagnostics,
            });
        }

        let converted_pdf = converted_dir.join(output_name);
        validate_pdf(&converted_pdf)?;

        tempfile::TempPath::try_from_path(converted_pdf)
            .map_err(|source| PdfError::Io {
                action: "resolve converted PDF",
                source,
            })?
            .persist_noclobber(&final_pdf)
            .map_err(|source| {
                let source = source.error;
                if source.kind() == io::ErrorKind::AlreadyExists {
                    PdfError::OutputAlreadyExists(final_pdf.clone())
                } else {
                    PdfError::Io {
                        action: "install the validated PDF without overwriting",
                        source,
                    }
                }
            })?;

        Ok(final_pdf)
    }

    #[cfg(all(test, unix))]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Check the PDF signature, end marker, parseable document structure, and a
/// nonempty page tree.
pub fn validate_pdf(path: &Path) -> Result<(), PdfError> {
    let mut file = File::open(path).map_err(|source| PdfError::Io {
        action: "open the generated PDF",
        source,
    })?;
    let metadata = file.metadata().map_err(|source| PdfError::Io {
        action: "read the generated PDF metadata",
        source,
    })?;
    if !metadata.is_file() || metadata.len() < 9 {
        return invalid_pdf(path, "the file is empty or too short");
    }

    let mut header = [0; 5];
    file.read_exact(&mut header)
        .map_err(|source| PdfError::Io {
            action: "read the generated PDF header",
            source,
        })?;
    if &header != b"%PDF-" {
        return invalid_pdf(path, "the file does not start with a PDF signature");
    }

    let tail_length = metadata.len().min(2048);
    file.seek(SeekFrom::End(-(tail_length as i64)))
        .map_err(|source| PdfError::Io {
            action: "seek to the end of the generated PDF",
            source,
        })?;
    let mut tail = vec![0; tail_length as usize];
    file.read_exact(&mut tail).map_err(|source| PdfError::Io {
        action: "read the generated PDF trailer",
        source,
    })?;
    if !tail.windows(5).any(|window| window == b"%%EOF") {
        return invalid_pdf(path, "the file has no PDF end marker");
    }

    validate_document(lopdf::Document::load(path), path)
}

fn validate_document(
    document: lopdf::Result<lopdf::Document>,
    path: &Path,
) -> Result<(), PdfError> {
    let document = document.map_err(|error| PdfError::InvalidPdf {
        path: path.to_owned(),
        reason: format!("the PDF structure could not be parsed: {error}"),
    })?;
    if document.get_pages().is_empty() {
        return invalid_pdf(path, "the PDF has no pages");
    }

    Ok(())
}

fn source_name_and_extension(source: &Path) -> Result<(OsString, OsString), PdfError> {
    let source_name = source
        .file_name()
        .map(OsStr::to_os_string)
        .ok_or_else(|| PdfError::UnsupportedSource(source.to_owned()))?;
    let extension = source
        .extension()
        .map(OsStr::to_os_string)
        .filter(|extension| {
            extension.eq_ignore_ascii_case("doc") || extension.eq_ignore_ascii_case("docx")
        })
        .ok_or_else(|| PdfError::UnsupportedSource(source.to_owned()))?;
    Ok((source_name, extension))
}

fn pdf_name(source_name: &OsStr) -> OsString {
    let mut name = PathBuf::from(source_name);
    name.set_extension("pdf");
    name.into_os_string()
}

fn copy_source(source: &Path, destination: &Path) -> Result<(), PdfError> {
    let mut source_file = File::open(source).map_err(|source| PdfError::Io {
        action: "open the Word source",
        source,
    })?;
    let mut staged = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|source| PdfError::Io {
            action: "create the staged Word copy",
            source,
        })?;
    io::copy(&mut source_file, &mut staged).map_err(|source| PdfError::Io {
        action: "copy the Word source into the private conversion directory",
        source,
    })?;
    staged.flush().map_err(|source| PdfError::Io {
        action: "flush the staged Word copy",
        source,
    })?;
    Ok(())
}

fn path_exists(path: &Path) -> Result<bool, PdfError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(PdfError::Io {
            action: "check the expected PDF output path",
            source,
        }),
    }
}

fn invalid_pdf<T>(path: &Path, reason: &str) -> Result<T, PdfError> {
    Err(PdfError::InvalidPdf {
        path: path.to_owned(),
        reason: reason.to_owned(),
    })
}

fn configure_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
}

enum WaitOutcome {
    Finished(ExitStatus),
    TimedOut,
    OutputLimit,
}

fn wait_for_process(
    child: &mut Child,
    timeout: Duration,
    stdout_path: &Path,
    stderr_path: &Path,
) -> io::Result<WaitOutcome> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(WaitOutcome::Finished(status));
        }

        if capture_size(stdout_path)? + capture_size(stderr_path)? > MAX_CAPTURE_BYTES {
            terminate_process_tree(child);
            return Ok(WaitOutcome::OutputLimit);
        }

        let elapsed = started.elapsed();
        if elapsed >= timeout {
            terminate_process_tree(child);
            return Ok(WaitOutcome::TimedOut);
        }

        thread::sleep(POLL_INTERVAL.min(timeout.saturating_sub(elapsed)));
    }
}

fn capture_size(path: &Path) -> io::Result<u64> {
    fs::metadata(path).map(|metadata| metadata.len())
}

fn terminate_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // LibreOffice is started in a fresh process group, so this also stops
        // soffice.bin and other children spawned for this conversion.
        let process_group = -(child.id() as libc::pid_t);
        // SAFETY: `process_group` is the positive child pid negated; the child
        // was placed in this unique group before it was spawned.
        let _ = unsafe { libc::kill(process_group, libc::SIGKILL) };
    }

    #[cfg(windows)]
    {
        // `taskkill /T` is a Windows utility (not a shell); it terminates the
        // Office process tree. The direct child kill below is a fallback.
        let pid = child.id().to_string();
        let mut taskkill = Command::new("taskkill");
        taskkill
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        use std::os::windows::process::CommandExt;
        taskkill.creation_flags(0x0800_0000);
        let _ = taskkill.status();
    }

    let _ = child.kill();
    let _ = child.wait();
}

fn read_diagnostics(stdout_path: &Path, stderr_path: &Path) -> String {
    let stdout = read_log_prefix(stdout_path);
    let stderr = read_log_prefix(stderr_path);
    let stdout = diagnostic_text(&stdout);
    let stderr = diagnostic_text(&stderr);
    match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => "no diagnostic output was captured".to_owned(),
        (false, true) => format!("stdout: {stdout}"),
        (true, false) => format!("stderr: {stderr}"),
        (false, false) => format!("stdout: {stdout}\nstderr: {stderr}"),
    }
}

fn read_log_prefix(path: &Path) -> Vec<u8> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::with_capacity(MAX_DIAGNOSTIC_BYTES);
    let _ = file
        .take(MAX_DIAGNOSTIC_BYTES as u64)
        .read_to_end(&mut bytes);
    bytes
}

fn diagnostic_text(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(bytes).trim().to_owned();
    if bytes.len() == MAX_DIAGNOSTIC_BYTES {
        text.push_str(" … [truncated]");
    }
    text.replace(['\n', '\r'], " | ")
}

fn status_label(status: ExitStatus) -> String {
    status
        .code()
        .map(|code| format!("code {code}"))
        .unwrap_or_else(|| "termination by signal".to_owned())
}

fn resolve_executable(path: &Path) -> Option<PathBuf> {
    if is_executable_file(path) {
        return fs::canonicalize(path)
            .ok()
            .or_else(|| Some(path.to_owned()));
    }

    if path.components().count() != 1 {
        return None;
    }

    let names = executable_variants(path.as_os_str());
    for candidate in path_candidates(&names) {
        if is_executable_file(&candidate) {
            return fs::canonicalize(&candidate).ok().or(Some(candidate));
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn path_candidates(names: &[OsString]) -> Vec<PathBuf> {
    let Some(path) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    std::env::split_paths(&path)
        .flat_map(|directory| names.iter().map(move |name| directory.join(name)))
        .collect()
}

fn default_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        vec![
            PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.com"),
            PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.exe"),
            PathBuf::from(r"C:\Program Files (x86)\LibreOffice\program\soffice.com"),
            PathBuf::from(r"C:\Program Files (x86)\LibreOffice\program\soffice.exe"),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        const SOFFICE: &str = "Applications/LibreOffice.app/Contents/MacOS/soffice";
        let mut candidates = vec![Path::new("/").join(SOFFICE)];
        // In-app setup installs here when /Applications is not writable.
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(Path::new(&home).join(SOFFICE));
        }
        candidates
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![
            PathBuf::from("/usr/bin/soffice"),
            PathBuf::from("/usr/local/bin/soffice"),
        ]
    }
}

fn default_path_names() -> Vec<OsString> {
    #[cfg(windows)]
    {
        vec![OsString::from("soffice.com"), OsString::from("soffice.exe")]
    }
    #[cfg(not(windows))]
    {
        vec![OsString::from("soffice"), OsString::from("libreoffice")]
    }
}

fn executable_variants(name: &OsStr) -> Vec<OsString> {
    #[cfg(windows)]
    {
        let path = Path::new(name);
        if path.extension().is_some() {
            return vec![name.to_os_string()];
        }
        vec![
            name.to_os_string(),
            path.with_extension("com").into_os_string(),
            path.with_extension("exe").into_os_string(),
        ]
    }
    #[cfg(not(windows))]
    {
        vec![name.to_os_string()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn child_is_running(pid: &str) -> bool {
        #[cfg(target_os = "linux")]
        {
            let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
                Ok(stat) => stat,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
                Err(error) => panic!("could not inspect the timed-out converter child: {error}"),
            };
            let (_, remainder) = stat
                .rsplit_once(')')
                .expect("the timed-out converter child has an invalid /proc stat entry");
            let state = remainder
                .split_whitespace()
                .next()
                .expect("the timed-out converter child has no /proc state");
            state != "Z"
        }
        #[cfg(not(target_os = "linux"))]
        {
            let probe = Command::new("kill")
                .args(["-0", pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .expect("could not inspect the timed-out converter child");
            probe.success()
        }
    }

    #[cfg(unix)]
    fn assert_child_terminated(pid: &str) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while child_is_running(pid) {
            assert!(
                Instant::now() < deadline,
                "timed-out LibreOffice child is still running"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn make_pdf(page_count: usize) -> Vec<u8> {
        let mut bytes = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {page_count} >>",
                (0..page_count)
                    .map(|page| format!("{} 0 R", page + 3))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
            .into_bytes(),
        ];
        for page in 0..page_count {
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> /Contents {} 0 R >>",
                    page_count + page + 3
                )
                .into_bytes(),
            );
        }
        for _ in 0..page_count {
            objects.push(b"<< /Length 0 >>\nstream\n\nendstream".to_vec());
        }

        for (index, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            bytes.extend_from_slice(object);
            bytes.extend_from_slice(b"\nendobj\n");
        }
        let xref_offset = bytes.len();
        bytes.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        bytes.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        bytes
    }

    #[test]
    fn validates_a_parseable_pdf_with_pages() {
        let directory = tempfile::tempdir().unwrap();
        let pdf = directory.path().join("valid.pdf");
        fs::write(&pdf, make_pdf(1)).unwrap();

        validate_pdf(&pdf).unwrap();
    }

    #[test]
    fn rejects_malformed_empty_and_zero_page_pdfs() {
        let directory = tempfile::tempdir().unwrap();
        let malformed = directory.path().join("malformed.pdf");
        fs::write(&malformed, b"not a pdf").unwrap();
        assert!(matches!(
            validate_pdf(&malformed),
            Err(PdfError::InvalidPdf { .. })
        ));

        let zero_pages = directory.path().join("zero-pages.pdf");
        fs::write(&zero_pages, make_pdf(0)).unwrap();
        assert!(matches!(
            validate_pdf(&zero_pages),
            Err(PdfError::InvalidPdf { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn converts_through_a_private_profile_and_preserves_an_existing_output() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let job_dir = directory.path().join("job output ü space");
        fs::create_dir(&job_dir).unwrap();
        let source = directory.path().join("report ü space.DOCX");
        fs::write(&source, b"word source bytes").unwrap();
        let executable = directory.path().join("fake soffice");
        let profile_log = job_dir.join("profile-uri.txt");
        let script = format!(
            "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do\n  case \"$1\" in\n    --outdir) outdir=\"$2\"; shift 2;;\n    --convert-to) shift 2;;\n    -env:UserInstallation=*) profile=\"$1\"; shift;;\n    --*) shift;;\n    *) input=\"$1\"; shift;;\n  esac\ndone\nprintf '%s\\n' \"$profile\" > '{}'\nname=\"${{input##*/}}\"\nstem=\"${{name%.*}}\"\ncat > \"$outdir/$stem.pdf\" <<'PDF'\n{}\nPDF\n",
            profile_log.display(),
            String::from_utf8(make_pdf(1)).unwrap().trim_end()
        );
        fs::write(&executable, script).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();

        let converter = LibreOffice::new(&executable);
        let output = converter.convert(&source, &job_dir).unwrap();
        let expected = fs::canonicalize(&job_dir)
            .unwrap()
            .join("report ü space.pdf");
        assert_eq!(output, expected);
        validate_pdf(&output).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"word source bytes");
        assert!(
            fs::read_to_string(job_dir.join("profile-uri.txt"))
                .unwrap()
                .contains("%20")
        );
        fs::remove_file(profile_log).unwrap();
        assert_eq!(fs::read_dir(&job_dir).unwrap().count(), 1);

        let previous = b"keep existing destination";
        fs::write(&output, previous).unwrap();
        let error = converter.convert(&source, &job_dir).unwrap_err();
        assert!(matches!(error, PdfError::OutputAlreadyExists(_)));
        assert_eq!(fs::read(&output).unwrap(), previous);
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_the_conversion_process_group() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let output_dir = directory.path().join("output");
        fs::create_dir(&output_dir).unwrap();
        let source = directory.path().join("timeout.doc");
        fs::write(&source, b"not important to the fake converter").unwrap();
        let executable = directory.path().join("slow-soffice");
        let pid_file = directory.path().join("child.pid");
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\nsleep 20 &\necho $! > '{}'\nwait\n",
                pid_file.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();

        let error = LibreOffice::new(&executable)
            .with_timeout(Duration::from_millis(500))
            .convert(&source, &output_dir)
            .unwrap_err();
        assert!(matches!(error, PdfError::Timeout { .. }));

        let child_pid = fs::read_to_string(pid_file).unwrap();
        let child_pid = child_pid.trim();
        assert_child_terminated(child_pid);
        assert_eq!(fs::read_dir(&output_dir).unwrap().count(), 0);
    }
}
