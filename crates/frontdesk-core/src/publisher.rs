//! Report filename validation and publisher destination routing.
//!
//! A report filename has an ASCII `YYYYMMDD` date followed by one ASCII
//! shift-code digit and a `.doc` or `.docx` extension. Paths returned here are
//! joined to the caller-provided roots.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};

pub use crate::dropbox::{DropboxDiscoveryError, discover_daily_reports_root};

const MONTH_NAMES: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

/// A validated legacy shift report filename and its publication date.
///
/// Parsed names preserve the original basename (including extension casing)
/// for archive routing. Names created with [`ReportName::new`] use the
/// canonical `YYYYMMDD<digit>.docx` basename.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportName {
    date: NaiveDate,
    shift_code: u8,
    stem: String,
    archive_basename: String,
}

impl ReportName {
    /// Parses a report path if its filename matches the legacy naming rules.
    ///
    /// Only the final path component is examined. Temporary Office lock files
    /// beginning with `~$`, non-ASCII digits, impossible dates, and extensions
    /// other than `.doc` and `.docx` are rejected.
    pub fn parse(path: &Path) -> Option<Self> {
        let file_name = path.file_name()?.to_str()?;
        if file_name.starts_with("~$") {
            return None;
        }

        let extension = path.extension()?.to_str()?;
        if !extension.eq_ignore_ascii_case("doc") && !extension.eq_ignore_ascii_case("docx") {
            return None;
        }

        let stem = path.file_stem()?.to_str()?;
        let (date, shift_code) = parse_stem(stem)?;

        Some(Self {
            date,
            shift_code,
            stem: stem.to_owned(),
            archive_basename: file_name.to_owned(),
        })
    }

    /// Creates a canonical report name for generated report routing.
    ///
    /// Returns `None` if the date cannot be represented by the legacy
    /// four-digit year format or if the shift code is not a single digit.
    pub fn new(date: NaiveDate, shift_code: u8) -> Option<Self> {
        if !supported_year(date.year()) || shift_code > 9 {
            return None;
        }

        let stem = format!(
            "{:04}{:02}{:02}{shift_code}",
            date.year(),
            date.month(),
            date.day()
        );
        Some(Self {
            date,
            shift_code,
            archive_basename: format!("{stem}.docx"),
            stem,
        })
    }

    /// Returns the calendar date encoded in the report name.
    pub fn date(&self) -> NaiveDate {
        self.date
    }

    /// Returns the one-digit legacy shift code.
    pub fn shift_code(&self) -> u8 {
        self.shift_code
    }

    pub fn word_basename(&self) -> &str {
        &self.archive_basename
    }

    pub fn pdf_basename(&self) -> String {
        format!("{}.pdf", self.stem)
    }

    /// Builds the PDF destination path beneath `root`.
    ///
    /// The path is `<root>/<year> Shift Reports/SHIFT REPORT - <MONTH> <YYYY>/<stem>.pdf`,
    /// with the English month name always uppercase.
    pub fn destination_path(&self, root: &Path) -> PathBuf {
        self.month_directory(&self.year_directory(root))
            .join(self.pdf_basename())
    }

    /// Creates the year and month folders under an existing publication root.
    /// The destination itself is left available for no-overwrite installation.
    pub fn prepare_destination(&self, root: &Path) -> io::Result<PathBuf> {
        require_directory(root)?;
        let year = self.year_directory(root);
        create_directory(&year)?;
        create_directory(&self.month_directory(&year))?;
        Ok(self.destination_path(root))
    }

    fn year_directory(&self, root: &Path) -> PathBuf {
        root.join(format!("{} Shift Reports", self.date.year()))
    }

    fn month_directory(&self, year_directory: &Path) -> PathBuf {
        let year = self.date.year();
        let month_name = MONTH_NAMES[self.date.month0() as usize];
        year_directory.join(format!("SHIFT REPORT - {month_name} {year:04}"))
    }

    /// Builds the archive path for the original Word report beneath `root`.
    ///
    /// The path is `<root>/YYYYMM/<original basename>`. A name created with
    /// [`ReportName::new`] uses its canonical `.docx` basename.
    pub fn archive_path(&self, root: &Path) -> PathBuf {
        root.join(format!("{:04}{:02}", self.date.year(), self.date.month()))
            .join(&self.archive_basename)
    }
}

fn create_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => require_directory(path),
        result => result,
    }
}

fn require_directory(path: &Path) -> io::Result<()> {
    if fs::metadata(path)?.is_dir() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} must be a directory", path.display()),
        ))
    }
}

fn parse_stem(stem: &str) -> Option<(NaiveDate, u8)> {
    let bytes = stem.as_bytes();
    if bytes.len() != 9 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }

    let year = stem[0..4].parse().ok()?;
    let month = stem[4..6].parse().ok()?;
    let day = stem[6..8].parse().ok()?;
    let shift_code = bytes[8] - b'0';

    // Use civil calendar years in the supported four-digit range.
    if !supported_year(year) {
        return None;
    }

    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    Some((date, shift_code))
}

fn supported_year(year: i32) -> bool {
    (1..=9999).contains(&year)
}

#[cfg(test)]
mod tests {
    use super::ReportName;
    use chrono::NaiveDate;
    use std::path::{Path, PathBuf};

    #[test]
    fn parses_legacy_names_and_all_single_digit_shift_codes() {
        for shift_code in 0..=9 {
            let filename = format!("20260815{shift_code}.docx");
            let report = ReportName::parse(Path::new(&filename)).expect("valid legacy name");

            assert_eq!(report.date(), NaiveDate::from_ymd_opt(2026, 8, 15).unwrap());
            assert_eq!(report.shift_code(), shift_code);
        }

        assert!(ReportName::parse(Path::new("202608152.DoC")).is_some());
        assert!(ReportName::parse(Path::new("202608152.DOCX")).is_some());
    }

    #[test]
    fn rejects_names_outside_the_exact_legacy_format() {
        for filename in [
            "20260815.docx",          // eight date digits and no code
            "2026081500.docx",        // two shift-code digits
            "202608152.pdf",          // unsupported extension
            "202608152.docm",         // unsupported Word extension
            "202602302.docx",         // impossible day
            "202613012.docx",         // impossible month
            "000001012.docx",         // year zero
            "20260815x.docx",         // non-digit shift code
            "２０２６０８１５2.docx", // non-ASCII date digits
            "~$202608152.docx",       // Office lock file
        ] {
            assert!(
                ReportName::parse(Path::new(filename)).is_none(),
                "unexpectedly accepted {filename}"
            );
        }
    }

    #[test]
    fn accepts_leap_day_and_rejects_non_leap_day() {
        let leap_report = ReportName::parse(Path::new("202402292.docx")).unwrap();
        assert_eq!(
            leap_report.date(),
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()
        );
        assert!(ReportName::parse(Path::new("202302292.docx")).is_none());
    }

    #[test]
    fn builds_exact_destination_and_archive_paths() {
        let report = ReportName::parse(Path::new("202403152.DOCX")).unwrap();

        let expected_destination = PathBuf::from("reports")
            .join("2024 Shift Reports")
            .join("SHIFT REPORT - MARCH 2024")
            .join("202403152.pdf");
        let expected_archive = PathBuf::from("archive")
            .join("202403")
            .join("202403152.DOCX");

        assert_eq!(
            report.destination_path(Path::new("reports")),
            expected_destination
        );
        assert_eq!(report.archive_path(Path::new("archive")), expected_archive);
    }

    #[test]
    fn new_creates_canonical_names_and_rejects_unrepresentable_values() {
        let date = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let report = ReportName::new(date, 2).unwrap();

        assert_eq!(report.date(), date);
        assert_eq!(report.shift_code(), 2);
        assert_eq!(
            report.destination_path(Path::new("reports")),
            PathBuf::from("reports")
                .join("2024 Shift Reports")
                .join("SHIFT REPORT - FEBRUARY 2024")
                .join("202402292.pdf")
        );
        assert_eq!(
            report.archive_path(Path::new("archive")),
            PathBuf::from("archive")
                .join("202402")
                .join("202402292.docx")
        );

        assert!(ReportName::new(date, 10).is_none());
        assert!(ReportName::new(NaiveDate::from_ymd_opt(0, 1, 1).unwrap(), 2).is_none());
    }
}
