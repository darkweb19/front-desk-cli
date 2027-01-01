//! Read-only lookup and text extraction for locally stored shift reports.
//!
//! Only the exact legacy basename `YYYYMMDDN.docx` or `YYYYMMDDN.pdf` is
//! accepted. Directory scans are bounded and never recurse through symlinks.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use lopdf::Document;
use quick_xml::Reader;
use quick_xml::events::Event;
use thiserror::Error;
use zip::ZipArchive;

use crate::{Shift, ShiftError};

const MAX_ROOTS: usize = 32;
const MAX_SCAN_ENTRIES: usize = 50_000;
const MAX_SCAN_DEPTH: usize = 12;
const MAX_REPORT_MATCHES: usize = 100;
const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DOCX_ENTRIES: usize = 1_024;
const MAX_DOCX_XML_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PDF_PAGES: usize = 500;
const MAX_TEXT_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReportKind {
    Docx,
    Pdf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ReportLookup {
    stem: String,
    kind: Option<ReportKind>,
}

/// Results from a bounded report-directory scan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportSearch {
    pub paths: Vec<PathBuf>,
    /// True when at least one root or subtree could not be fully inspected.
    pub incomplete: bool,
}

/// A report file parsed into the shift key and searchable plain text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadReport {
    pub shift: Shift,
    pub file_name: String,
    pub text: String,
}

#[derive(Debug, Error)]
pub enum LocalReportError {
    #[error("enter a report name in YYYYMMDDN format, optionally ending in .docx or .pdf")]
    InvalidName,
    #[error("the selected path must be a regular .docx or .pdf report file")]
    InvalidFile,
    #[error("the report exceeds the 16 MiB read limit")]
    SourceTooLarge,
    #[error("the Word archive contains too many entries")]
    TooManyDocxEntries,
    #[error("word/document.xml exceeds the 8 MiB read limit")]
    DocumentXmlTooLarge,
    #[error("the PDF contains more than 500 pages")]
    TooManyPdfPages,
    #[error("extracted report text exceeds the 512 KiB limit")]
    TextTooLarge,
    #[error("the report contains a NUL character")]
    NulCharacter,
    #[error("the report contains no selectable text; it may be a scanned image")]
    NoExtractableText,
    #[error("the report filename contains invalid UTF-8")]
    InvalidFileName,
    #[error("the report text is not valid UTF-8")]
    InvalidUtf8,
    #[error("could not read local report data: {0}")]
    Io(#[from] io::Error),
    #[error("could not read the Word archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("could not parse the Word document XML: {0}")]
    Xml(String),
    #[error("could not parse the PDF: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error("invalid report shift: {0}")]
    Shift(#[from] ShiftError),
}

/// Find report files with an exact legacy basename under the supplied roots.
///
/// `name` may be the nine-digit report stem, or that stem followed by exactly
/// `.docx` or `.pdf`. A stem-only lookup returns both supported file types.
/// Missing roots are ignored; inaccessible roots and skipped symlinks set
/// `incomplete` so callers can explain that results may be partial.
pub fn find_reports(name: &str, roots: &[PathBuf]) -> Result<ReportSearch, LocalReportError> {
    let lookup = parse_lookup(name)?;
    let mut matches = Matches::default();
    let incomplete = walk_reports(roots, |stem, kind, entry| {
        if stem == lookup.stem && lookup.kind.is_none_or(|wanted| wanted == kind) {
            matches.add(entry.path());
        }
    });
    Ok(matches.into_search(incomplete))
}

/// Search the roots once for the reports of several shifts, within the limits of
/// `find_reports`. The results are in the order of `shifts`, and the match limit
/// applies to each shift.
pub(crate) fn find_shift_reports(shifts: &[Shift], roots: &[PathBuf]) -> Vec<ReportSearch> {
    let mut matches: HashMap<String, Matches> = shifts
        .iter()
        .map(|&shift| (report_stem(shift), Matches::default()))
        .collect();
    let incomplete = walk_reports(roots, |stem, _, entry| {
        if let Some(matches) = matches.get_mut(stem) {
            matches.add(entry.path());
        }
    });
    shifts
        .iter()
        .map(|&shift| {
            matches
                .remove(&report_stem(shift))
                .unwrap_or_default()
                .into_search(incomplete)
        })
        .collect()
}

/// The files found for one report, bounded however many copies there are.
#[derive(Default)]
struct Matches {
    paths: BTreeSet<PathBuf>,
    overflowed: bool,
}

impl Matches {
    fn add(&mut self, path: PathBuf) {
        if self.paths.insert(path) && self.paths.len() > MAX_REPORT_MATCHES {
            self.paths.pop_last();
            self.overflowed = true;
        }
    }

    fn into_search(self, incomplete: bool) -> ReportSearch {
        ReportSearch {
            paths: self.paths.into_iter().collect(),
            incomplete: incomplete || self.overflowed,
        }
    }
}

/// Walk the roots within the scan limits, passing every report file to `visit`.
/// Returns whether part of the search could not be inspected.
fn walk_reports(roots: &[PathBuf], mut visit: impl FnMut(&str, ReportKind, &fs::DirEntry)) -> bool {
    let mut incomplete = roots.len() > MAX_ROOTS;
    let mut directories = VecDeque::<(PathBuf, usize)>::new();
    let mut seen_roots = HashSet::<PathBuf>::new();

    for root in roots.iter().take(MAX_ROOTS) {
        match fs::symlink_metadata(root) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                incomplete = true;
                continue;
            }
            Ok(metadata) if !metadata.is_dir() => {
                incomplete = true;
                continue;
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                incomplete = true;
                continue;
            }
        }

        match fs::canonicalize(root) {
            Ok(canonical) if seen_roots.insert(canonical.clone()) => {
                directories.push_back((canonical, 0));
            }
            Ok(_) => {}
            Err(_) => incomplete = true,
        }
    }

    let mut visited_entries = 0usize;
    'scan: while let Some((directory, depth)) = directories.pop_front() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };

        for entry in entries {
            if visited_entries >= MAX_SCAN_ENTRIES {
                incomplete = true;
                break 'scan;
            }
            visited_entries += 1;

            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };

            if file_type.is_symlink() {
                incomplete = true;
                continue;
            }
            if file_type.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    directories.push_back((entry.path(), depth + 1));
                } else {
                    incomplete = true;
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let Some(file_name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some((stem, kind)) = parse_report_filename(&file_name) else {
                continue;
            };
            visit(stem, kind, &entry);
        }
    }

    incomplete
}

/// Return the shift identified by a supported exact report basename.
pub(crate) fn report_shift(name: &str) -> Option<Shift> {
    if name.contains('/') || name.contains('\\') {
        return None;
    }
    let (stem, _) = parse_report_filename(name)?;
    shift_from_stem(stem).ok()
}

/// Read one report and extract bounded plain text from its main document.
pub fn read_report(path: &Path) -> Result<ReadReport, LocalReportError> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(LocalReportError::InvalidFileName)?;
    read_report_as(path, file_name)
}

/// Read a report whose file on disk may not carry the report's own name.
pub(crate) fn read_report_as(path: &Path, file_name: &str) -> Result<ReadReport, LocalReportError> {
    let (stem, kind) = parse_report_filename(file_name).ok_or(LocalReportError::InvalidName)?;
    let shift = shift_from_stem(stem)?;

    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(LocalReportError::InvalidFile);
    }
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(LocalReportError::SourceTooLarge);
    }

    let file = File::open(path)?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.is_file() {
        return Err(LocalReportError::InvalidFile);
    }
    if opened_metadata.len() > MAX_SOURCE_BYTES {
        return Err(LocalReportError::SourceTooLarge);
    }
    let mut bytes = Vec::with_capacity(opened_metadata.len() as usize);
    file.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err(LocalReportError::SourceTooLarge);
    }

    let text = match kind {
        ReportKind::Docx => extract_docx_text(&bytes)?,
        ReportKind::Pdf => extract_pdf_text(&bytes)?,
    };
    let text = normalize_text(text)?;
    if text.trim().is_empty() {
        return Err(LocalReportError::NoExtractableText);
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(LocalReportError::TextTooLarge);
    }

    Ok(ReadReport {
        shift,
        file_name: file_name.to_owned(),
        text,
    })
}

fn parse_lookup(name: &str) -> Result<ReportLookup, LocalReportError> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err(LocalReportError::InvalidName);
    }

    let (stem, kind) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.eq_ignore_ascii_case("docx") => {
            (stem, Some(ReportKind::Docx))
        }
        Some((stem, extension)) if extension.eq_ignore_ascii_case("pdf") => {
            (stem, Some(ReportKind::Pdf))
        }
        Some(_) => return Err(LocalReportError::InvalidName),
        None => (name, None),
    };
    shift_from_stem(stem).map_err(|_| LocalReportError::InvalidName)?;
    Ok(ReportLookup {
        stem: stem.to_owned(),
        kind,
    })
}

fn parse_report_filename(name: &str) -> Option<(&str, ReportKind)> {
    if name.contains('/') || name.contains('\\') {
        return None;
    }
    let (stem, extension) = name.rsplit_once('.')?;
    let kind = if extension.eq_ignore_ascii_case("docx") {
        ReportKind::Docx
    } else if extension.eq_ignore_ascii_case("pdf") {
        ReportKind::Pdf
    } else {
        return None;
    };
    shift_from_stem(stem).ok()?;
    Some((stem, kind))
}

/// The name, without its extension, of a shift's report.
fn report_stem(shift: Shift) -> String {
    format!("{}{}", shift.date().format("%Y%m%d"), shift.code())
}

fn shift_from_stem(stem: &str) -> Result<Shift, ShiftError> {
    let bytes = stem.as_bytes();
    if bytes.len() != 9 || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(ShiftError::Date);
    }
    let year = stem[0..4].parse::<i32>().map_err(|_| ShiftError::Date)?;
    let month = stem[4..6].parse::<u32>().map_err(|_| ShiftError::Date)?;
    let day = stem[6..8].parse::<u32>().map_err(|_| ShiftError::Date)?;
    let code = bytes[8] - b'0';
    let date = NaiveDate::from_ymd_opt(year, month, day).ok_or(ShiftError::Date)?;
    Shift::parse(&date.to_string(), code)
}

fn extract_docx_text(bytes: &[u8]) -> Result<String, LocalReportError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() > MAX_DOCX_ENTRIES {
        return Err(LocalReportError::TooManyDocxEntries);
    }
    let mut document = archive.by_name("word/document.xml")?;
    if document.size() > MAX_DOCX_XML_BYTES {
        return Err(LocalReportError::DocumentXmlTooLarge);
    }
    let mut xml_bytes = Vec::with_capacity(document.size() as usize);
    document
        .by_ref()
        .take(MAX_DOCX_XML_BYTES + 1)
        .read_to_end(&mut xml_bytes)?;
    if xml_bytes.len() as u64 > MAX_DOCX_XML_BYTES {
        return Err(LocalReportError::DocumentXmlTooLarge);
    }
    let xml = std::str::from_utf8(&xml_bytes).map_err(|_| LocalReportError::InvalidUtf8)?;
    extract_word_xml_text(xml)
}

/// Text of a Word body, one paragraph per line. A row of a top-level table stays
/// together, its cells separated by tabs, so report times stay with their entries.
fn extract_word_xml_text(xml: &str) -> Result<String, LocalReportError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut output = String::new();
    let mut in_text = 0usize;
    let mut tables = 0usize;
    // Tab stop definitions share their element name with typed tabs.
    let mut tab_stops = 0usize;
    // Where the current top-level row and its current cell begin in `output`.
    let mut row_start = 0;
    let mut cell_start = None;
    let mut cells = 0usize;

    loop {
        let event = reader
            .read_event()
            .map_err(|error| LocalReportError::Xml(error.to_string()))?;
        match event {
            Event::Start(tag) => {
                let qualified_name = tag.name();
                match local_xml_name(qualified_name.as_ref()) {
                    b"t" => in_text += 1,
                    b"tabs" => tab_stops += 1,
                    b"tbl" => tables += 1,
                    b"tr" if tables == 1 => {
                        if !output.is_empty() && !output.ends_with('\n') {
                            append_text(&mut output, "\n")?;
                        }
                        row_start = output.len();
                        cells = 0;
                    }
                    b"tc" if tables == 1 => {
                        if cells > 0 {
                            append_text(&mut output, "\t")?;
                        }
                        cells += 1;
                        cell_start = Some(output.len());
                    }
                    b"tab" if tab_stops == 0 => append_tab(&mut output, tables)?,
                    b"br" => append_text(&mut output, "\n")?,
                    _ => {}
                }
            }
            Event::Empty(tag) => {
                let qualified_name = tag.name();
                match local_xml_name(qualified_name.as_ref()) {
                    // An empty cell still holds its place in the row.
                    b"tc" if tables == 1 => {
                        if cells > 0 {
                            append_text(&mut output, "\t")?;
                        }
                        cells += 1;
                    }
                    b"tab" if tab_stops == 0 => append_tab(&mut output, tables)?,
                    b"br" => append_text(&mut output, "\n")?,
                    _ => {}
                }
            }
            Event::End(tag) => {
                let qualified_name = tag.name();
                match local_xml_name(qualified_name.as_ref()) {
                    b"t" => in_text = in_text.saturating_sub(1),
                    b"tabs" => tab_stops = tab_stops.saturating_sub(1),
                    b"tbl" => tables = tables.saturating_sub(1),
                    b"p" if !output.ends_with('\n') && cell_start != Some(output.len()) => {
                        append_text(&mut output, "\n")?;
                    }
                    b"tc" if tables == 1 => {
                        if let Some(start) = cell_start.take() {
                            trim_cell(&mut output, start);
                        }
                    }
                    b"tr" if tables == 1 => {
                        if output[row_start..].trim().is_empty() {
                            output.truncate(row_start);
                        } else {
                            append_text(&mut output, "\n")?;
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(text) if in_text > 0 => {
                let value = text
                    .decode()
                    .map_err(|error| LocalReportError::Xml(error.to_string()))?;
                append_text(&mut output, &value)?;
            }
            Event::GeneralRef(reference) if in_text > 0 => {
                let name = reference
                    .decode()
                    .map_err(|error| LocalReportError::Xml(error.to_string()))?;
                let encoded = format!("&{name};");
                let decoded = quick_xml::escape::unescape(&encoded)
                    .map_err(|error| LocalReportError::Xml(error.to_string()))?;
                append_text(&mut output, &decoded)?;
            }
            Event::DocType(_) => {
                return Err(LocalReportError::Xml(
                    "document types are not supported".to_owned(),
                ));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(output.trim_end().to_owned())
}

/// Inside a table a tab only ever separates cells, so a typed one becomes a space.
fn append_tab(output: &mut String, tables: usize) -> Result<(), LocalReportError> {
    append_text(output, if tables == 0 { "\t" } else { " " })
}

fn trim_cell(output: &mut String, start: usize) {
    output.truncate(start + output[start..].trim_end().len());
    let indent = output[start..].len() - output[start..].trim_start().len();
    output.replace_range(start..start + indent, "");
}

fn local_xml_name(name: &[u8]) -> &[u8] {
    name.rsplit(|character| *character == b':')
        .next()
        .unwrap_or(name)
}

fn extract_pdf_text(bytes: &[u8]) -> Result<String, LocalReportError> {
    let mut document = Document::load_mem(bytes)?;
    let pages = document.get_pages();
    if pages.len() > MAX_PDF_PAGES {
        return Err(LocalReportError::TooManyPdfPages);
    }

    let mut output = String::new();
    for page_number in pages.keys() {
        let page_text = match document.extract_text(&[*page_number]) {
            Ok(text) => text,
            Err(error) if matches!(&error, lopdf::Error::ToUnicodeCMap(_)) => {
                // pdf-writer emits these two optional CMap metadata directives,
                // which lopdf's parser does not yet accept. Remove only those
                // known lines in this in-memory copy, then retry extraction.
                normalize_page_cmap_metadata(&mut document, *page_number)?;
                document.extract_text(&[*page_number])?
            }
            Err(error) => return Err(error.into()),
        };
        append_text(&mut output, &page_text)?;
        if !output.ends_with('\n') {
            append_text(&mut output, "\n")?;
        }
    }
    Ok(output.trim_end().to_owned())
}

fn normalize_page_cmap_metadata(
    document: &mut Document,
    page_number: u32,
) -> Result<(), LocalReportError> {
    let page_id = document
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or(lopdf::Error::PageNumberNotFound(page_number))?;
    let cmap_ids = document
        .get_page_fonts(page_id)?
        .values()
        .filter_map(|font| font.get(b"ToUnicode").ok()?.as_reference().ok())
        .collect::<HashSet<_>>();

    for id in cmap_ids {
        let Some(lopdf::Object::Stream(stream)) = document.objects.get(&id) else {
            continue;
        };
        let plain_content = stream.get_plain_content()?;
        let Some(normalized) = normalize_optional_cmap_metadata(&plain_content) else {
            continue;
        };
        document
            .objects
            .get_mut(&id)
            .ok_or(lopdf::Error::ObjectNotFound(id))?
            .as_stream_mut()?
            .set_plain_content(normalized);
    }
    Ok(())
}

fn normalize_optional_cmap_metadata(content: &[u8]) -> Option<Vec<u8>> {
    let mut normalized = Vec::with_capacity(content.len());
    let mut removed = false;
    let mut start = 0usize;

    while start < content.len() {
        let end = content[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(content.len(), |relative| start + relative);
        let line = content[start..end]
            .strip_suffix(b"\r")
            .unwrap_or(&content[start..end]);
        if matches!(line, b"/CMapVersion 1 def" | b"/WMode 0 def") {
            removed = true;
        } else {
            normalized.extend_from_slice(&content[start..end]);
            if end < content.len() {
                normalized.push(b'\n');
            }
        }
        start = end.saturating_add(1);
    }
    removed.then_some(normalized)
}

fn normalize_text(text: String) -> Result<String, LocalReportError> {
    if text.contains('\0') {
        return Err(LocalReportError::NulCharacter);
    }
    let normalized: String = text
        .chars()
        .map(|character| match character {
            '\r' => '\n',
            character if character.is_control() && character != '\n' && character != '\t' => ' ',
            character => character,
        })
        .collect();
    if normalized.len() > MAX_TEXT_BYTES {
        return Err(LocalReportError::TextTooLarge);
    }
    Ok(normalized)
}

fn append_text(target: &mut String, text: &str) -> Result<(), LocalReportError> {
    if target.len().saturating_add(text.len()) > MAX_TEXT_BYTES {
        return Err(LocalReportError::TextTooLarge);
    }
    target.push_str(text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn write_docx(path: &Path, xml: &str) {
        let file = File::create(path).unwrap();
        let mut archive = ZipWriter::new(file);
        archive
            .start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(xml.as_bytes()).unwrap();
        archive.finish().unwrap();
    }

    #[test]
    fn exact_lookup_accepts_stems_and_single_extension_queries() {
        let directory = tempfile::tempdir().unwrap();
        // The search returns canonical paths, including Windows' verbatim prefix.
        let root = directory.path().canonicalize().unwrap();
        let nested = root.join("year").join("month");
        fs::create_dir_all(&nested).unwrap();
        let word = nested.join("202608152.docx");
        let pdf = root.join("202608152.pdf");
        fs::write(&word, b"fixture").unwrap();
        fs::write(&pdf, b"fixture").unwrap();
        for name in [
            "prefix202608152.pdf",
            "202608152.pdf.backup",
            "202613152.docx",
            "20260815x.pdf",
        ] {
            fs::write(directory.path().join(name), b"fixture").unwrap();
        }

        let search = find_reports("202608152", &[directory.path().to_owned()]).unwrap();
        assert!(!search.incomplete);
        assert_eq!(search.paths.len(), 2);
        assert!(search.paths.contains(&word));
        assert!(search.paths.contains(&pdf));

        let search = find_reports("202608152.DOCX", &[directory.path().to_owned()]).unwrap();
        assert_eq!(search.paths, vec![word]);
    }

    #[test]
    fn malformed_and_blank_lookup_names_are_rejected() {
        for name in [
            "",
            " ",
            "202608152.doc",
            "20260815x",
            "202613152",
            "dir/202608152.pdf",
        ] {
            assert!(matches!(
                find_reports(name, &[]),
                Err(LocalReportError::InvalidName)
            ));
        }
    }

    #[test]
    fn lookup_caps_results_and_marks_the_scan_incomplete() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..=MAX_REPORT_MATCHES {
            let folder = directory.path().join(format!("folder-{index:03}"));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("202608152.pdf"), b"fixture").unwrap();
        }

        let result = find_reports("202608152", &[directory.path().to_owned()]).unwrap();
        assert_eq!(result.paths.len(), MAX_REPORT_MATCHES);
        assert!(result.incomplete);
    }

    #[test]
    fn one_search_finds_several_shifts_and_limits_each_of_them() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        for index in 0..=MAX_REPORT_MATCHES {
            let folder = root.join(format!("folder-{index:03}"));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("202608152.pdf"), b"fixture").unwrap();
        }
        let word = root.join("202608153.docx");
        let pdf = root.join("202608153.PDF");
        for path in [&word, &pdf, &root.join("202608161.docx")] {
            fs::write(path, b"fixture").unwrap();
        }

        let shifts = [("2026-08-15", 2), ("2026-08-15", 3), ("2026-08-15", 1)]
            .map(|(date, code)| Shift::parse(date, code).unwrap());
        let found = find_shift_reports(&shifts, std::slice::from_ref(&root));
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].paths.len(), MAX_REPORT_MATCHES);
        assert!(found[0].incomplete);
        assert_eq!(found[1].paths, [pdf, word]);
        assert!(!found[1].incomplete);
        assert!(found[2].paths.is_empty());
        assert!(!found[2].incomplete);

        // A folder that cannot be searched leaves every shift's search partial.
        let blocked = [root.clone(), root.join("202608161.docx")];
        assert!(
            find_shift_reports(&shifts, &blocked)
                .iter()
                .all(|search| search.incomplete)
        );
    }

    #[test]
    fn scan_reports_incomplete_when_it_skips_symlinks_or_exceeds_depth() {
        let directory = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            let linked = directory.path().join("linked");
            let target = directory.path().join("target");
            fs::create_dir(&target).unwrap();
            fs::write(target.join("202608152.pdf"), b"fixture").unwrap();
            std::os::unix::fs::symlink(&target, &linked).unwrap();

            let result = find_reports("202608152", &[directory.path().to_owned()]).unwrap();
            assert!(result.incomplete);
            assert!(!result.paths.iter().any(|path| path.starts_with(&linked)));
        }

        let deep_root = directory.path().join("deep");
        let mut deep = deep_root.clone();
        for index in 0..=MAX_SCAN_DEPTH {
            deep = deep.join(format!("d{index}"));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("202608153.pdf"), b"fixture").unwrap();
        let result = find_reports("202608153", &[deep_root]).unwrap();
        assert!(result.incomplete);
        assert!(result.paths.is_empty());
    }

    #[test]
    fn reads_word_text_with_paragraphs_tabs_and_entities() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("202608152.docx");
        write_docx(
            &path,
            r#"<?xml version="1.0"?><w:document xmlns:w="urn:word"><w:body><w:p><w:r><w:t>Checked &amp; secure</w:t></w:r><w:r><w:tab/><w:t>Lobby</w:t></w:r></w:p><w:p><w:r><w:t>Night shift</w:t></w:r></w:p></w:body></w:document>"#,
        );

        let report = read_report(&path).unwrap();
        assert_eq!(report.shift, Shift::parse("2026-08-15", 2).unwrap());
        assert_eq!(report.file_name, "202608152.docx");
        assert_eq!(report.text, "Checked & secure\tLobby\nNight shift");
    }

    #[test]
    fn keeps_each_top_level_table_row_on_one_line() {
        fn cell(paragraphs: &[&str]) -> String {
            let paragraphs: String = paragraphs
                .iter()
                .map(|text| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
                .collect();
            format!("<w:tc>{paragraphs}</w:tc>")
        }
        let row = |cells: &[String]| format!("<w:tr>{}</w:tr>", cells.concat());
        let nested = format!(
            "<w:tc><w:tbl>{}</w:tbl><w:p/></w:tc>",
            row(&[cell(&["Inner A"]), cell(&["Inner B"])])
        );
        let rows = [
            row(&[cell(&["Time"]), cell(&["Description"])]),
            row(&[cell(&["09:00"]), cell(&["First line", "Second line"])]),
            row(&[cell(&[""]), cell(&["Continued"])]),
            row(&[cell(&[""]), "<w:tc/>".to_owned()]),
            row(&[
                concat!(
                    "<w:tc><w:p><w:pPr><w:tabs><w:tab w:pos=\"720\"/></w:tabs></w:pPr>",
                    "<w:r><w:tab/><w:t>10:00</w:t></w:r></w:p></w:tc>"
                )
                .to_owned(),
                nested,
            ]),
            row(&[cell(&["11:00"]), cell(&[""])]),
            row(&[cell(&["12:00"]), cell(&["Last"])]),
        ]
        .concat();
        let xml = format!(
            "<w:document xmlns:w=\"urn:word\"><w:body><w:p><w:r><w:t>Before</w:t><w:tab/><w:t>table</w:t></w:r></w:p><w:tbl>{rows}</w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p></w:body></w:document>"
        );

        assert_eq!(
            extract_word_xml_text(&xml).unwrap(),
            "Before\ttable\nTime\tDescription\n09:00\tFirst line\nSecond line\n\tContinued\n\
             10:00\tInner A\nInner B\n11:00\t\n12:00\tLast\nAfter"
        );
    }

    #[test]
    fn reports_without_selectable_text_return_a_typed_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("202608152.docx");
        write_docx(
            &path,
            r#"<?xml version="1.0"?><w:document xmlns:w="urn:word"><w:body/></w:document>"#,
        );

        assert!(matches!(
            read_report(&path),
            Err(LocalReportError::NoExtractableText)
        ));
    }

    #[test]
    fn reads_pdf_text_from_a_generated_report() {
        let directory = tempfile::tempdir().unwrap();
        let shift = Shift::parse("2026-08-15", 2).unwrap();
        let mut log = crate::ShiftLog::open(directory.path().join("frontdesk.sqlite3")).unwrap();
        log.add_note(shift, "Generic PDF extraction fixture — résumé")
            .unwrap();
        let snapshot = crate::reporting::ReportSnapshot::load_with_weather(&mut log, shift, || {
            "Test weather".to_owned()
        })
        .unwrap();
        let rendered = snapshot.render_pdf().unwrap();
        let path = directory.path().join("202608152.pdf");
        fs::write(&path, rendered.bytes()).unwrap();

        let report = read_report(&path).unwrap();
        assert_eq!(report.shift, shift);
        assert!(
            report
                .text
                .contains("Generic PDF extraction fixture — résumé")
        );
    }

    #[test]
    fn rejects_oversized_and_symbolic_link_files() {
        let directory = tempfile::tempdir().unwrap();
        let oversized = directory.path().join("202608152.pdf");
        File::create(&oversized)
            .unwrap()
            .set_len(MAX_SOURCE_BYTES + 1)
            .unwrap();
        assert!(matches!(
            read_report(&oversized),
            Err(LocalReportError::SourceTooLarge)
        ));

        #[cfg(unix)]
        {
            let target = directory.path().join("target.pdf");
            fs::write(&target, b"fixture").unwrap();
            let link = directory.path().join("202608153.pdf");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(matches!(
                read_report(&link),
                Err(LocalReportError::InvalidFile)
            ));
        }
    }

    #[test]
    fn report_shift_requires_exact_supported_basenames() {
        assert_eq!(
            report_shift("202608152.docx"),
            Some(Shift::parse("2026-08-15", 2).unwrap())
        );
        assert_eq!(
            report_shift("202608152.PDF"),
            Some(Shift::parse("2026-08-15", 2).unwrap())
        );
        for name in [
            "prefix202608152.pdf",
            "202613152.docx",
            "202608152.doc",
            "a/202608152.pdf",
        ] {
            assert_eq!(report_shift(name), None);
        }
    }

    #[test]
    fn only_known_optional_cmap_metadata_lines_are_removed() {
        let source = b"/CMapVersion 1 def\n/CMapName /Fixture def\n/WMode 0 def\n";
        assert_eq!(
            normalize_optional_cmap_metadata(source),
            Some(b"/CMapName /Fixture def\n".to_vec())
        );
        assert_eq!(normalize_optional_cmap_metadata(b"/WMode 1 def\n"), None);
    }
}
