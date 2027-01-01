//! Populate the canonical Word report without changing the embedded template.
//!
//! The report is assembled and checked in memory before any bytes are written to
//! the supplied writer. The caller is responsible for installing it atomically.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::{Cursor, Read, Seek, Write};
use std::ops::Range;
use std::sync::OnceLock;

use chrono::{NaiveDate, NaiveTime, TimeDelta};
use quick_xml::{
    Reader, escape,
    events::{BytesStart, Event},
};
use thiserror::Error;
use zip::{ZipArchive, ZipWriter};

use crate::guards::GuardDetails;
use crate::shift::parse_clock_time;
use crate::{Activity, Note, Shift};

mod table;

const TEMPLATE: &[u8] = include_bytes!("../../../legacy/tm/internal/template/Templates.docx");
const DOCUMENT: &str = "word/document.xml";
/// The paragraph Word requires after a table, kept to a tenth of a point so that
/// it has next to no chance of spilling onto a page of its own.
const CLOSING_PARAGRAPH: &str = concat!(
    "<w:p><w:pPr>",
    "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"2\" w:lineRule=\"exact\"/>",
    "</w:pPr></w:p>"
);
/// Blank activity rows in the template's table. A report with more activities
/// gets a copy of the last one for each of the others.
pub(crate) const TEMPLATE_ACTIVITY_ROWS: usize = 24;
const FIRST_ACTIVITY_ROW: usize = 3;
const START_HANDOVER_ROW: usize = 1;
const FIXED_ACTIVITY_ROW: usize = 2;
const ADDRESS_LABEL: &str = "Site Address:";
const START_TIME_LABEL: &str = "Shift Start time:";
const END_TIME_LABEL: &str = "Shift End time:";
const HEADER_TIME_FORMAT: &str = "%H%M";

impl GuardDetails {
    /// First fixed duty entry in the report, before the logged activities.
    pub fn opening_description(&self) -> String {
        format!(
            "S/G {} on site; on duty. Met S/G {}; received a set of keys, site cell phone and one radio walkie-talkie.",
            self.on_duty, self.relieved,
        )
    }

    /// Final handoff, after the logged activities.
    pub fn closing_description(&self) -> String {
        format!(
            "S/G {} off duty, handed over the keys and site cell phone to {}.",
            self.on_duty, self.relieving,
        )
    }

    /// Heading above the notes for the next guard, even when no notes were logged.
    pub fn handoff_heading(&self) -> String {
        format!("Note to S/O {}:", self.relieving)
    }
}

#[derive(Debug, Error)]
pub enum ReportError {
    #[error("handover note cannot be empty")]
    EmptyNote,
    #[error("{0} contains a character that cannot be written to a Word document")]
    InvalidText(&'static str),
    #[error("the shift start and end times must use HH:MM")]
    InvalidShiftTime,
    #[error("invalid Word template or report: {0}")]
    Template(String),
    #[error("Word archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("could not read or write Word report: {0}")]
    Io(#[from] std::io::Error),
}

/// Render the selected shift into the tracked Word template.
///
/// Activities and notes appear in their supplied order; activity times are
/// shown on the Toronto clock. The activity table grows past the template's
/// blank rows as needed. A blank weather value uses the legacy fallback.
/// Validate and atomically install the output separately from this function.
pub fn render_docx(
    shift: Shift,
    activities: &[Activity],
    notes: &[Note],
    weather: &str,
    output: impl Write + Seek,
) -> Result<(), ReportError> {
    render_docx_inner(shift, activities, notes, weather, None, output)
}

/// Render a report with the selected guards and shift hours.
///
/// The supplied names and times are placed into the existing template text runs so its
/// labels, styles, and layout remain unchanged.
pub fn render_docx_with_guards(
    shift: Shift,
    activities: &[Activity],
    notes: &[Note],
    weather: &str,
    guards: &GuardDetails,
    output: impl Write + Seek,
) -> Result<(), ReportError> {
    render_docx_inner(shift, activities, notes, weather, Some(guards), output)
}

fn render_docx_inner(
    shift: Shift,
    activities: &[Activity],
    notes: &[Note],
    weather: &str,
    guards: Option<&GuardDetails>,
    mut output: impl Write + Seek,
) -> Result<(), ReportError> {
    let bytes = render_from_template(TEMPLATE, shift, activities, notes, weather, guards)?;
    output.write_all(&bytes)?;
    Ok(())
}

/// Read the guard names and hours in the tracked template for use as legacy defaults.
pub(crate) fn template_guard_details() -> Result<GuardDetails, ReportError> {
    let mut archive = ZipArchive::new(Cursor::new(TEMPLATE))?;
    let mut file = archive.by_name(DOCUMENT)?;
    let mut document = Vec::new();
    file.read_to_end(&mut document)?;
    let xml = std::str::from_utf8(&document)
        .map_err(|error| template_error(format!("word/document.xml is not UTF-8: {error}")))?;
    let tree = XmlTree::parse(xml)?;
    let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS)?;
    structure.header_guards(&tree)
}

/// The site address printed in the header of every report.
pub(crate) fn template_site_address() -> Result<String, ReportError> {
    static ADDRESS: OnceLock<String> = OnceLock::new();
    if let Some(address) = ADDRESS.get() {
        return Ok(address.clone());
    }
    let mut archive = ZipArchive::new(Cursor::new(TEMPLATE))?;
    let mut document = String::new();
    archive.by_name(DOCUMENT)?.read_to_string(&mut document)?;
    let tree = XmlTree::parse(&document)?;
    let row = tree
        .child(0, "w:body")
        .and_then(|body| tree.child(body, "w:tbl"))
        .and_then(|table| tree.child(table, "w:tr"))
        .ok_or_else(|| template_error("header row not found"))?;
    let cell = child_with_label(&tree, row, "w:tc", ADDRESS_LABEL)?;
    let address = value_after_label(&tree, cell, ADDRESS_LABEL)?;
    Ok(ADDRESS.get_or_init(|| address).clone())
}

fn template_error(message: impl Into<String>) -> ReportError {
    ReportError::Template(message.into())
}

fn valid_xml_text(text: &str) -> bool {
    text.chars().all(|c| matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
}

fn render_from_template(
    template: &[u8],
    shift: Shift,
    activities: &[Activity],
    notes: &[Note],
    weather: &str,
    guards: Option<&GuardDetails>,
) -> Result<Vec<u8>, ReportError> {
    for activity in activities {
        if !valid_xml_text(&activity.message) {
            return Err(ReportError::InvalidText("activity"));
        }
    }
    for note in notes {
        if note.message.trim().is_empty() {
            return Err(ReportError::EmptyNote);
        }
        if !valid_xml_text(&note.message) {
            return Err(ReportError::InvalidText("handover note"));
        }
    }
    let weather = if weather.trim().is_empty() {
        "Weather unavailable"
    } else {
        weather
    };
    if !valid_xml_text(weather) {
        return Err(ReportError::InvalidText("weather"));
    }

    let mut archive = ZipArchive::new(Cursor::new(template))?;
    let mut names = HashSet::new();
    let mut document = None;
    // Read every member to check its compression and CRC, including members
    // that will be copied in their original compressed form.
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name().to_owned();
        if !names.insert(name.clone()) {
            return Err(template_error(format!("duplicate archive entry {name}")));
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if name == DOCUMENT {
            document = Some(data);
        }
    }
    let document = document.ok_or_else(|| template_error("word/document.xml is missing"))?;
    let xml = std::str::from_utf8(&document)
        .map_err(|e| template_error(format!("word/document.xml is not UTF-8: {e}")))?;
    let rows = activities.len().max(TEMPLATE_ACTIVITY_ROWS);
    let xml = fit_activity_rows(xml, rows)?;
    let xml = xml.as_ref();
    let tree = XmlTree::parse(xml)?;
    let structure = Structure::validate(&tree, rows)?;
    let mut edits = Vec::new();

    set_cell_text(
        &tree,
        structure.date_cell,
        &format!("Date: {}.", shift.date().format("%d %B, %Y")),
        false,
        &mut edits,
    )?;
    for (index, &node) in structure.weather_values.iter().enumerate() {
        replace_text(
            &tree,
            node,
            if index == 0 { weather } else { "" },
            &mut edits,
        )?;
    }
    set_signature_date(&tree, structure.signature_date, shift.date(), &mut edits)?;

    let mut note_content = String::new();
    let heading_properties = tree
        .child(structure.note_heading, "w:pPr")
        .map(|p| &xml[tree.nodes[p].range.clone()])
        .unwrap_or("");
    for note in notes {
        if let Some(content) = table::render(&note.message, heading_properties, 23) {
            note_content.push_str(&content);
        } else {
            table::append_paragraph(
                &mut note_content,
                note.message.replace("\r\n", "\n").split('\n'),
                heading_properties,
                23,
            );
        }
    }
    if !note_content.is_empty() {
        append_child(&tree, structure.note_cell, &note_content, &mut edits)?;
    }
    let fixed_cells = tree.children(structure.activity_rows[FIXED_ACTIVITY_ROW], "w:tc");
    // The template's fixed rows can abbreviate the on-duty name. Use the
    // full header names for all handoffs even before a shift has been saved.
    let defaults;
    let guards = match guards {
        Some(guards) => guards,
        None => {
            defaults = structure.header_guards(&tree)?;
            &defaults
        }
    };
    let relieved_update = format!(
        "Got updates from {} and checked emails/shift reports.",
        guards.relieved
    );
    let times = FixedTimes::for_shift(guards)?;
    set_cell_text(&tree, fixed_cells[0], &times.update, false, &mut edits)?;
    set_cell_text(&tree, fixed_cells[1], &relieved_update, false, &mut edits)?;
    set_shift_times(&tree, &structure, &times, &mut edits)?;
    set_guard_details(&tree, &structure, guards, &mut edits)?;
    for (index, activity) in activities.iter().enumerate() {
        let cells = tree.children(structure.activity_rows[FIRST_ACTIVITY_ROW + index], "w:tc");
        set_cell_text(&tree, cells[0], &activity.toronto_time(), true, &mut edits)?;
        if let Some(content) = table::render(&activity.message, "", 26) {
            if let Some(placeholder) = tree.child(cells[1], "w:p") {
                replace(&mut edits, tree.nodes[placeholder].range.clone(), content);
            } else {
                append_child(&tree, cells[1], &content, &mut edits)?;
            }
        } else {
            set_cell_text(&tree, cells[1], &activity.message, true, &mut edits)?;
        }
    }
    let modified = apply_edits(xml, edits)?;
    // Reparse and recheck the contract after the edits before creating the ZIP.
    let modified_tree = XmlTree::parse(&modified)?;
    Structure::validate(&modified_tree, rows)?;

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.set_raw_comment(archive.comment().into());
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        if entry.name() == DOCUMENT {
            let options = entry.options();
            writer.start_file(DOCUMENT, options)?;
            writer.write_all(modified.as_bytes())?;
        } else {
            writer.raw_copy_file(entry)?;
        }
    }
    let bytes = writer.finish()?.into_inner();
    validate_output(&bytes, rows)?;
    Ok(bytes)
}

/// Check the template, then give its activity table `rows` activity rows.
///
/// Each row past the blank ones is a copy of the last blank row, inserted after
/// it so that the fixed closing entries still follow the activities.
fn fit_activity_rows(template: &str, rows: usize) -> Result<Cow<'_, str>, ReportError> {
    let tree = XmlTree::parse(template)?;
    let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS)?;
    let extra = rows.saturating_sub(TEMPLATE_ACTIVITY_ROWS);
    if extra == 0 {
        return Ok(Cow::Borrowed(template));
    }
    let last_blank = structure.activity_rows[FIRST_ACTIVITY_ROW + TEMPLATE_ACTIVITY_ROWS - 1];
    let copies = without_paragraph_ids(&tree, last_blank)?.repeat(extra);
    let end = tree.nodes[last_blank].range.end;
    let mut edits = Vec::new();
    replace(&mut edits, end..end, copies);
    trim_closing_space(&tree, &mut edits)?;
    Ok(Cow::Owned(apply_edits(template, edits)?))
}

/// Take the spare space out of the end of the report.
///
/// The template finishes with an empty row under the signature and two empty
/// paragraphs. In a longer report the signature can end at the foot of a page,
/// where that space spills onto a blank page of its own. Only blocks that print
/// nothing are touched, and Word still gets the paragraph it needs after a table.
fn trim_closing_space(tree: &XmlTree<'_>, edits: &mut Vec<Edit>) -> Result<(), ReportError> {
    let body = tree
        .child(0, "w:body")
        .ok_or_else(|| template_error("document body not found"))?;
    let mut blocks = &tree.nodes[body].children[..];
    if let [before @ .., last] = blocks
        && tree.nodes[*last].name == "w:sectPr"
    {
        blocks = before;
    }
    let Some(last_table) = blocks.iter().rposition(|&i| tree.nodes[i].name == "w:tbl") else {
        return Ok(());
    };

    let empty_cell = |cell: usize| {
        tree.nodes[cell]
            .children
            .iter()
            .all(|&i| tree.nodes[i].name == "w:tcPr" || tree.is_spacer_paragraph(i))
    };
    let table_rows = tree.children(blocks[last_table], "w:tr");
    if let [_, .., row] = table_rows[..]
        && tree.nodes[row].children.iter().all(|&i| {
            tree.nodes[i].name == "w:trPr" || (tree.nodes[i].name == "w:tc" && empty_cell(i))
        })
    {
        replace(edits, tree.nodes[row].range.clone(), "");
    }

    let spare = &blocks[last_table + 1..];
    if let (Some(&first), Some(&last)) = (spare.first(), spare.last())
        && spare.iter().all(|&i| tree.is_spacer_paragraph(i))
    {
        let range = tree.nodes[first].range.start..tree.nodes[last].range.end;
        replace(edits, range, CLOSING_PARAGRAPH);
    }
    Ok(())
}

/// An element's XML without its Word paragraph IDs, which must be unique in a
/// document and so cannot be repeated by a copy.
fn without_paragraph_ids(tree: &XmlTree<'_>, element: usize) -> Result<String, ReportError> {
    let range = tree.nodes[element].range.clone();
    let mut edits = Vec::new();
    for node in &tree.nodes[tree.subtree(element)] {
        let mut reader = Reader::from_str(&tree.xml[node.range.start..node.open_end]);
        let (Event::Start(tag) | Event::Empty(tag)) = reader
            .read_event()
            .map_err(|e| template_error(e.to_string()))?
        else {
            return Err(template_error("invalid element in activity row"));
        };
        let mut kept = BytesStart::new(node.name.as_str());
        let mut removed = false;
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|e| template_error(e.to_string()))?;
            if matches!(attribute.key.as_ref(), b"w14:paraId" | b"w14:textId") {
                removed = true;
            } else {
                kept.push_attribute(attribute);
            }
        }
        if removed {
            let content = std::str::from_utf8(&kept).map_err(|e| template_error(e.to_string()))?;
            let close = if node.empty { "/>" } else { ">" };
            replace(
                &mut edits,
                node.range.start - range.start..node.open_end - range.start,
                format!("<{content}{close}"),
            );
        }
    }
    apply_edits(&tree.xml[range], edits)
}

fn validate_output(bytes: &[u8], rows: usize) -> Result<(), ReportError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut names = HashSet::new();
    let mut found = false;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name().to_owned();
        if !names.insert(name.clone()) {
            return Err(template_error(format!(
                "duplicate generated archive entry {name}"
            )));
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if name == DOCUMENT {
            found = true;
            let xml = std::str::from_utf8(&data).map_err(|e| template_error(e.to_string()))?;
            let tree = XmlTree::parse(xml)?;
            Structure::validate(&tree, rows)?;
        }
    }
    if !found {
        return Err(template_error("generated document.xml is missing"));
    }
    Ok(())
}

// Byte ranges allow targeted XML edits without reserializing unrelated Word XML.
#[derive(Debug)]
struct Node {
    name: String,
    parent: Option<usize>,
    children: Vec<usize>,
    range: Range<usize>,
    open_end: usize,
    close_start: usize,
    empty: bool,
}
struct XmlTree<'a> {
    xml: &'a str,
    nodes: Vec<Node>,
}
impl<'a> XmlTree<'a> {
    fn parse(xml: &'a str) -> Result<Self, ReportError> {
        if !valid_xml_text(xml) {
            return Err(template_error("invalid XML character"));
        }
        let mut reader = Reader::from_str(xml);
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut roots = 0;
        loop {
            let start = reader.buffer_position() as usize;
            let event = reader
                .read_event()
                .map_err(|e| template_error(format!("parse word/document.xml: {e}")))?;
            let end = reader.buffer_position() as usize;
            match event {
                Event::Start(tag) | Event::Empty(tag) => {
                    let empty = xml.as_bytes().get(end.saturating_sub(2)) == Some(&b'/');
                    let name = std::str::from_utf8(tag.name().as_ref())
                        .map_err(|e| template_error(e.to_string()))?
                        .to_owned();
                    for attribute in tag.attributes() {
                        let attribute = attribute
                            .map_err(|e| template_error(format!("invalid XML attribute: {e}")))?;
                        let value = attribute
                            .decoded_and_normalized_value(
                                quick_xml::XmlVersion::Explicit1_0,
                                reader.decoder(),
                            )
                            .map_err(|e| template_error(format!("invalid XML attribute: {e}")))?;
                        if !valid_xml_text(&value) {
                            return Err(template_error(
                                "invalid XML character reference in attribute",
                            ));
                        }
                    }
                    let parent = stack.last().copied();
                    if parent.is_none() {
                        roots += 1;
                    }
                    let index = nodes.len();
                    nodes.push(Node {
                        name,
                        parent,
                        children: Vec::new(),
                        range: start..end,
                        open_end: end,
                        close_start: end,
                        empty,
                    });
                    if let Some(parent) = parent {
                        nodes[parent].children.push(index);
                    }
                    if !empty {
                        stack.push(index);
                    }
                }
                Event::End(_) => {
                    let index = stack
                        .pop()
                        .ok_or_else(|| template_error("unexpected XML closing tag"))?;
                    nodes[index].close_start = start;
                    nodes[index].range.end = end;
                }
                Event::Text(text) => {
                    let value = text.decode().map_err(|e| template_error(e.to_string()))?;
                    if stack.is_empty() && !value.trim().is_empty() {
                        return Err(template_error("text outside document root"));
                    }
                }
                Event::GeneralRef(reference) => {
                    let value = reference
                        .decode()
                        .map_err(|e| template_error(e.to_string()))?;
                    let encoded = format!("&{value};");
                    let decoded = escape::unescape(&encoded)
                        .map_err(|e| template_error(format!("invalid XML entity: {e}")))?;
                    if !valid_xml_text(&decoded) {
                        return Err(template_error("invalid XML character reference"));
                    }
                }
                Event::DocType(_) => {
                    return Err(template_error("XML document types are unsupported"));
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if !stack.is_empty()
            || roots != 1
            || nodes.first().map(|n| n.name.as_str()) != Some("w:document")
        {
            return Err(template_error("invalid Word document root"));
        }
        Ok(Self { xml, nodes })
    }
    fn child(&self, parent: usize, name: &str) -> Option<usize> {
        self.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&i| self.nodes[i].name == name)
    }
    fn children(&self, parent: usize, name: &str) -> Vec<usize> {
        self.nodes[parent]
            .children
            .iter()
            .copied()
            .filter(|&i| self.nodes[i].name == name)
            .collect()
    }
    /// Indexes of an element and everything inside it. Nodes are stored in
    /// document order, so these are contiguous.
    fn subtree(&self, root: usize) -> Range<usize> {
        let end = self.nodes[root].range.end;
        let inside = self.nodes[root + 1..].partition_point(|node| node.range.start < end);
        root..root + 1 + inside
    }
    fn descendants(&self, parent: usize, name: &str) -> Vec<usize> {
        self.subtree(parent)
            .skip(1)
            .filter(|&i| self.nodes[i].name == name)
            .collect()
    }
    /// A paragraph with nothing but spacing and run formatting, so it cannot
    /// print anything, break the page or end a section.
    fn is_spacer_paragraph(&self, index: usize) -> bool {
        self.nodes[index].name == "w:p"
            && self.nodes[index].children.iter().all(|&properties| {
                self.nodes[properties].name == "w:pPr"
                    && self.nodes[properties]
                        .children
                        .iter()
                        .all(|&i| matches!(self.nodes[i].name.as_str(), "w:rPr" | "w:spacing"))
            })
    }
    fn text_node(&self, index: usize) -> Result<String, ReportError> {
        let node = &self.nodes[index];
        if node.empty {
            return Ok(String::new());
        }
        if !node.children.is_empty() {
            return Err(template_error("nested markup in Word text"));
        }
        let raw = &self.xml[node.open_end..node.close_start];
        if raw.contains('<') {
            return Err(template_error("unsupported markup in Word text"));
        }
        Ok(escape::unescape(raw)
            .map_err(|e| template_error(format!("invalid Word text: {e}")))?
            .into_owned())
    }
    fn text(&self, index: usize) -> Result<String, ReportError> {
        let mut value = String::new();
        for text in self.descendants(index, "w:t") {
            value.push_str(&self.text_node(text)?);
        }
        Ok(value)
    }
}

struct Structure {
    on_duty_cell: usize,
    relieved_cell: usize,
    relieving_cell: usize,
    start_time: usize,
    end_time: usize,
    date_cell: usize,
    weather_values: Vec<usize>,
    activity_rows: Vec<usize>,
    note_cell: usize,
    note_heading: usize,
    start_handover_time: usize,
    start_handover_cell: usize,
    closing_entry_time: usize,
    end_handover_time: usize,
    end_handover_cell: usize,
    signature_paragraph: usize,
    signature_date: usize,
}

/// The one child element of this kind whose text starts with a header label.
fn child_with_label(
    tree: &XmlTree<'_>,
    parent: usize,
    name: &str,
    label: &str,
) -> Result<usize, ReportError> {
    let mut found = None;
    for child in tree.children(parent, name) {
        if tree.text(child)?.trim_start().starts_with(label) && found.replace(child).is_some() {
            return Err(template_error(format!("multiple {label} header labels")));
        }
    }
    found.ok_or_else(|| template_error(format!("{label} header label not found")))
}

fn value_after_label(tree: &XmlTree<'_>, cell: usize, label: &str) -> Result<String, ReportError> {
    let text = tree.text(cell)?;
    let value = text
        .trim_start()
        .strip_prefix(label)
        .ok_or_else(|| template_error(format!("{label} header label not found")))?
        .trim();
    if value.is_empty() {
        return Err(template_error(format!("{label} header value not found")));
    }
    Ok(value.to_owned())
}

/// A header time as HH:MM. The template writes these without a colon.
fn header_time(tree: &XmlTree<'_>, paragraph: usize, label: &str) -> Result<String, ReportError> {
    let value = value_after_label(tree, paragraph, label)?;
    let time = NaiveTime::parse_from_str(&value, HEADER_TIME_FORMAT)
        .map_err(|_| template_error(format!("invalid {label} header value")))?;
    Ok(time.format("%H:%M").to_string())
}

impl Structure {
    fn header_guards(&self, tree: &XmlTree<'_>) -> Result<GuardDetails, ReportError> {
        Ok(GuardDetails {
            on_duty: value_after_label(tree, self.on_duty_cell, "Security Guard:")?,
            relieved: value_after_label(tree, self.relieved_cell, "Relieved:")?,
            relieving: value_after_label(tree, self.relieving_cell, "Relieved by:")?,
            start_time: header_time(tree, self.start_time, START_TIME_LABEL)?,
            end_time: header_time(tree, self.end_time, END_TIME_LABEL)?,
        })
    }

    /// Check the template contract for a table with `rows` activity rows.
    fn validate(tree: &XmlTree<'_>, rows: usize) -> Result<Self, ReportError> {
        let body = tree
            .child(0, "w:body")
            .ok_or_else(|| template_error("document body not found"))?;
        let tables = tree.children(body, "w:tbl");
        if tables.len() < 2 {
            return Err(template_error("activity table not found"));
        }
        let header = tree.children(tables[0], "w:tr");
        if header.len() < 3 {
            return Err(template_error("header date row not found"));
        }
        let on_duty_cell = child_with_label(tree, header[0], "w:tc", "Security Guard:")?;
        let relieved_cell = child_with_label(tree, header[1], "w:tc", "Relieved:")?;
        let relieving_cell = child_with_label(tree, header[1], "w:tc", "Relieved by:")?;
        let date_cells = tree.children(header[2], "w:tc");
        if date_cells.len() < 2 || !tree.text(date_cells[1])?.trim().starts_with("Date:") {
            return Err(template_error("expected date label not found"));
        }
        let start_time = child_with_label(tree, date_cells[0], "w:p", START_TIME_LABEL)?;
        let end_time = child_with_label(tree, date_cells[0], "w:p", END_TIME_LABEL)?;
        let weather_cells = tree.children(header[1], "w:tc");
        if weather_cells.len() < 3 {
            return Err(template_error("weather cell not found"));
        }
        let mut weather_nodes = Vec::new();
        for paragraph in tree.children(weather_cells[2], "w:p") {
            for run in tree.children(paragraph, "w:r") {
                weather_nodes.extend(tree.children(run, "w:t"));
            }
        }
        if weather_nodes.len() < 2 || tree.text_node(weather_nodes[0])? != "Weather Condition: " {
            return Err(template_error("expected weather label and value not found"));
        }
        let activity_rows = tree.children(tables[1], "w:tr");
        let rows_end = FIRST_ACTIVITY_ROW + rows;
        if activity_rows.len() < rows_end {
            return Err(template_error(format!(
                "activity table has {} rows and needs at least {rows_end}",
                activity_rows.len()
            )));
        }
        let start_handover_cells = tree.children(activity_rows[START_HANDOVER_ROW], "w:tc");
        if start_handover_cells.len() < 2 {
            return Err(template_error(
                "guard handover row at shift start not found",
            ));
        }
        let start_handover_text = tree.text(start_handover_cells[1])?;
        if !start_handover_text.starts_with("S/G ")
            || !start_handover_text.contains(" on site;")
            || !start_handover_text.contains("Met S/G ")
            || !start_handover_text.contains("; received")
        {
            return Err(template_error(
                "expected guard handover details at shift start not found",
            ));
        }
        // A fixed duty entry sits between the activity rows and the handoff.
        let closing_row = rows_end + 1;
        if activity_rows.len() <= closing_row {
            return Err(template_error("guard handover row at shift end not found"));
        }
        let closing_entry_cells = tree.children(activity_rows[rows_end], "w:tc");
        if closing_entry_cells.len() < 2 {
            return Err(template_error("closing duty entry not found"));
        }
        let end_handover_cells = tree.children(activity_rows[closing_row], "w:tc");
        if end_handover_cells.len() < 2 {
            return Err(template_error("guard handover row at shift end not found"));
        }
        let end_handover_text = tree.text(end_handover_cells[1])?;
        if !end_handover_text.starts_with("S/G ")
            || !end_handover_text.contains(" off duty,")
            || !end_handover_text.contains(" to ")
        {
            return Err(template_error(
                "expected guard handover details at shift end not found",
            ));
        }
        let headings = tree.children(activity_rows[0], "w:tc");
        if headings.len() < 2
            || tree.text(headings[0])?.trim() != "Time"
            || !tree
                .text(headings[1])?
                .contains("Description of Duties Performed")
        {
            return Err(template_error("activity table headings not found"));
        }
        for (index, row) in activity_rows
            .iter()
            .enumerate()
            .take(rows_end)
            .skip(FIXED_ACTIVITY_ROW)
        {
            if tree.children(*row, "w:tc").len() < 2 {
                return Err(template_error(format!(
                    "activity row {index} does not contain two cells"
                )));
            }
        }
        let mut note_section = None;
        let note_cells = tables
            .iter()
            .skip(2)
            .flat_map(|&table| tree.children(table, "w:tr"))
            .flat_map(|row| tree.children(row, "w:tc"))
            .flat_map(|cell| tree.children(cell, "w:tbl"))
            .flat_map(|table| tree.children(table, "w:tr"))
            .flat_map(|row| tree.children(row, "w:tc"));
        for cell in note_cells {
            let Some(heading) = tree.child(cell, "w:p") else {
                continue;
            };
            let text = tree.text(heading)?;
            let Some(recipient) = text.trim().strip_prefix("Note to S/O ") else {
                continue;
            };
            if recipient
                .strip_suffix(':')
                .is_none_or(|name| name.trim().is_empty())
            {
                return Err(template_error("invalid handoff note heading"));
            }
            if note_section.replace((cell, heading)).is_some() {
                return Err(template_error("multiple note sections"));
            }
        }
        let (note_cell, note_heading) =
            note_section.ok_or_else(|| template_error("note section not found"))?;
        let row = tree.nodes[note_cell]
            .parent
            .ok_or_else(|| template_error("invalid note table"))?;
        let table = tree.nodes[row]
            .parent
            .ok_or_else(|| template_error("invalid note table"))?;
        let container = tree.nodes[table]
            .parent
            .ok_or_else(|| template_error("note table is not inside signature block"))?;
        if tree.nodes[row].name != "w:tr"
            || tree.nodes[table].name != "w:tbl"
            || tree.nodes[container].name != "w:tc"
        {
            return Err(template_error("invalid note table structure"));
        }
        let mut signature_paragraph = None;
        let mut signature_date = None;
        for paragraph in tree.children(container, "w:p") {
            let text = tree.text(paragraph)?;
            let text = text.trim();
            if text.starts_with("Signature:") && signature_paragraph.replace(paragraph).is_some() {
                return Err(template_error("multiple signatures"));
            }
            if let Some(date) = text.strip_prefix("Date:") {
                if signature_date.replace(paragraph).is_some() {
                    return Err(template_error("multiple signature dates"));
                }
                let date = date.trim();
                let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .map_err(|_| template_error("invalid signature date"))?;
                if parsed.format("%Y-%m-%d").to_string() != date {
                    return Err(template_error("invalid signature date"));
                }
            }
        }
        Ok(Self {
            on_duty_cell,
            relieved_cell,
            relieving_cell,
            start_time,
            end_time,
            date_cell: date_cells[1],
            weather_values: weather_nodes[1..].to_vec(),
            activity_rows,
            note_cell,
            note_heading,
            start_handover_time: start_handover_cells[0],
            start_handover_cell: start_handover_cells[1],
            closing_entry_time: closing_entry_cells[0],
            end_handover_time: end_handover_cells[0],
            end_handover_cell: end_handover_cells[1],
            signature_paragraph: signature_paragraph
                .ok_or_else(|| template_error("signature missing beneath note section"))?,
            signature_date: signature_date
                .ok_or_else(|| template_error("signature date missing"))?,
        })
    }
}

/// Times printed around the logged activities, worked out from the shift's hours.
struct FixedTimes {
    header_start: String,
    header_end: String,
    arrival: String,
    update: String,
    closing_entry: String,
    handoff: String,
}

impl FixedTimes {
    /// The gaps are the template's own: a 07:00 to 15:00 shift gets the 06:50,
    /// 07:15, 14:30 and 15:00 entries it has always had. They wrap at midnight.
    fn for_shift(guards: &GuardDetails) -> Result<Self, ReportError> {
        let parse = |time| parse_clock_time(time).map_err(|_| ReportError::InvalidShiftTime);
        let start = parse(&guards.start_time)?;
        let end = parse(&guards.end_time)?;
        let clock = |time: NaiveTime| time.format("%H:%M").to_string();
        Ok(Self {
            header_start: start.format(HEADER_TIME_FORMAT).to_string(),
            header_end: end.format(HEADER_TIME_FORMAT).to_string(),
            arrival: clock(start - TimeDelta::minutes(10)),
            update: clock(start + TimeDelta::minutes(15)),
            closing_entry: clock(end - TimeDelta::minutes(30)),
            handoff: clock(end),
        })
    }
}

fn set_shift_times(
    tree: &XmlTree<'_>,
    structure: &Structure,
    times: &FixedTimes,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    for (target, label, value) in [
        (structure.start_time, START_TIME_LABEL, &times.header_start),
        (structure.end_time, END_TIME_LABEL, &times.header_end),
        (structure.start_handover_time, "", &times.arrival),
        (structure.closing_entry_time, "", &times.closing_entry),
        (structure.end_handover_time, "", &times.handoff),
    ] {
        replace_labeled_text(tree, target, label, value, edits)?;
    }
    Ok(())
}

fn set_guard_details(
    tree: &XmlTree<'_>,
    structure: &Structure,
    guards: &GuardDetails,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    for name in [&guards.on_duty, &guards.relieved, &guards.relieving] {
        if !valid_xml_text(name) {
            return Err(ReportError::InvalidText("guard name"));
        }
    }
    // Word can merge both names into one run. Replace each complete description
    // once while leaving the paragraph, run styling and surrounding spaces intact.
    for (target, label, value) in [
        (structure.on_duty_cell, "Security Guard:", &guards.on_duty),
        (structure.relieved_cell, "Relieved:", &guards.relieved),
        (structure.relieving_cell, "Relieved by:", &guards.relieving),
        (structure.signature_paragraph, "Signature:", &guards.on_duty),
        (
            structure.start_handover_cell,
            "",
            &guards.opening_description(),
        ),
        (
            structure.end_handover_cell,
            "",
            &guards.closing_description(),
        ),
        (structure.note_heading, "", &guards.handoff_heading()),
    ] {
        replace_labeled_text(tree, target, label, value, edits)?;
    }
    Ok(())
}

fn replace_labeled_text(
    tree: &XmlTree<'_>,
    parent: usize,
    label: &str,
    value: &str,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    let text = tree.text(parent)?;
    let after_label = text
        .trim_start()
        .strip_prefix(label)
        .ok_or_else(|| template_error(format!("expected {label:?} label not found")))?
        .trim_start();
    let start = text.len() - after_label.len();
    let span = start..start + after_label.trim_end().len();
    if &text[span.clone()] == value {
        return Ok(());
    }

    let mut offset = 0;
    let mut written = false;
    for node in tree.descendants(parent, "w:t") {
        let original = tree.text_node(node)?;
        let node_start = offset;
        let node_end = node_start + original.len();
        if node_start < span.end && node_end > span.start {
            let local_start = span.start.saturating_sub(node_start).min(original.len());
            let local_end = span.end.saturating_sub(node_start).min(original.len());
            let mut replacement = String::new();
            replacement.push_str(&original[..local_start]);
            if !written {
                replacement.push_str(value);
                written = true;
            }
            replacement.push_str(&original[local_end..]);
            replace_text(tree, node, &replacement, edits)?;
        }
        offset = node_end;
    }
    if !written {
        return Err(template_error("text to replace not found"));
    }
    Ok(())
}

struct Edit {
    range: Range<usize>,
    replacement: String,
}
fn replace(edits: &mut Vec<Edit>, range: Range<usize>, replacement: impl Into<String>) {
    edits.push(Edit {
        range,
        replacement: replacement.into(),
    });
}
fn append_child(
    tree: &XmlTree<'_>,
    parent: usize,
    content: &str,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    let node = &tree.nodes[parent];
    if node.empty {
        let opening = &tree.xml[node.range.start..node.range.end - 2];
        replace(
            edits,
            node.range.clone(),
            format!("{opening}>{content}</{}>", node.name),
        );
    } else {
        replace(edits, node.close_start..node.close_start, content);
    }
    Ok(())
}
fn replace_text(
    tree: &XmlTree<'_>,
    index: usize,
    value: &str,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    let node = &tree.nodes[index];
    // Validate the existing text before replacing it.
    tree.text_node(index)?;
    if node.empty {
        let opening = &tree.xml[node.range.start..node.range.end - 2];
        replace(
            edits,
            node.range.clone(),
            format!(
                "{opening}>{}</{}>",
                escape::partial_escape(value),
                node.name
            ),
        );
    } else {
        replace(
            edits,
            node.open_end..node.close_start,
            escape::partial_escape(value).into_owned(),
        );
    }
    Ok(())
}
fn set_signature_date(
    tree: &XmlTree<'_>,
    paragraph: usize,
    date: NaiveDate,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    let text = tree.text(paragraph)?;
    let mut start = text
        .find("Date:")
        .ok_or_else(|| template_error("signature date label missing"))?
        + "Date:".len();
    start += text[start..].len()
        - text[start..]
            .trim_start_matches([' ', '\t', '\r', '\n'])
            .len();
    let mut offset = 0;
    let mut written = false;
    for node in tree.descendants(paragraph, "w:t") {
        let original = tree.text_node(node)?;
        let end = offset + original.len();
        if end > start {
            let prefix = if offset < start {
                &original[..start - offset]
            } else {
                ""
            };
            let value = if written {
                prefix.to_owned()
            } else {
                written = true;
                format!("{prefix}{}", date.format("%Y-%m-%d"))
            };
            replace_text(tree, node, &value, edits)?;
        }
        offset = end;
    }
    if !written {
        return Err(template_error("signature date value missing"));
    }
    Ok(())
}
fn set_cell_text(
    tree: &XmlTree<'_>,
    cell: usize,
    value: &str,
    activity: bool,
    edits: &mut Vec<Edit>,
) -> Result<(), ReportError> {
    let text_nodes = tree.descendants(cell, "w:t");
    let mut handled_empty_run = None;
    if text_nodes.is_empty() {
        let text = format!(
            "<w:t xml:space=\"preserve\">{}</w:t>",
            escape::partial_escape(value)
        );
        if let Some(paragraph) = tree.child(cell, "w:p") {
            if let Some(run) = tree.child(paragraph, "w:r") {
                if tree.nodes[run].empty && activity {
                    let opening =
                        &tree.xml[tree.nodes[run].range.start..tree.nodes[run].range.end - 2];
                    replace(
                        edits,
                        tree.nodes[run].range.clone(),
                        format!(
                            "{opening}><w:rPr><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/></w:rPr>{text}</w:r>"
                        ),
                    );
                    handled_empty_run = Some(run);
                } else {
                    append_child(tree, run, &text, edits)?;
                }
            } else {
                let properties = if activity {
                    "<w:rPr><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/></w:rPr>"
                } else {
                    ""
                };
                append_child(
                    tree,
                    paragraph,
                    &format!("<w:r>{properties}{text}</w:r>"),
                    edits,
                )?;
            }
        } else {
            let properties = if activity {
                "<w:rPr><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/></w:rPr>"
            } else {
                ""
            };
            append_child(
                tree,
                cell,
                &format!("<w:p><w:r>{properties}{text}</w:r></w:p>"),
                edits,
            )?;
        }
    } else {
        for (index, text) in text_nodes.into_iter().enumerate() {
            replace_text(tree, text, if index == 0 { value } else { "" }, edits)?;
        }
    }
    if activity {
        for run in tree.descendants(cell, "w:r") {
            if Some(run) != handled_empty_run {
                set_run_size(tree, run, edits)?;
            }
        }
    }
    Ok(())
}
fn set_run_size(tree: &XmlTree<'_>, run: usize, edits: &mut Vec<Edit>) -> Result<(), ReportError> {
    const SIZES: &str = "<w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/>";
    let Some(properties) = tree.child(run, "w:rPr") else {
        let node = &tree.nodes[run];
        if node.empty {
            return append_child(tree, run, &format!("<w:rPr>{SIZES}</w:rPr>"), edits);
        }
        replace(
            edits,
            node.open_end..node.open_end,
            format!("<w:rPr>{SIZES}</w:rPr>"),
        );
        return Ok(());
    };
    let node = &tree.nodes[properties];
    if node.empty {
        return append_child(tree, properties, SIZES, edits);
    }
    let mut missing = String::new();
    for size_name in ["w:sz", "w:szCs"] {
        if let Some(size) = tree.child(properties, size_name) {
            let size_node = &tree.nodes[size];
            // Preserve other size attributes while updating the Word value.
            let raw = &tree.xml[size_node.range.start..size_node.open_end];
            let mut reader = Reader::from_str(raw);
            let tag = match reader
                .read_event()
                .map_err(|e| template_error(e.to_string()))?
            {
                Event::Start(tag) | Event::Empty(tag) => tag,
                _ => return Err(template_error("invalid font size element")),
            };
            let mut opening = format!("<{size_name}");
            let mut found = false;
            for attribute in tag.attributes() {
                let attribute = attribute.map_err(|e| template_error(e.to_string()))?;
                let name = std::str::from_utf8(attribute.key.as_ref())
                    .map_err(|e| template_error(e.to_string()))?;
                opening.push(' ');
                opening.push_str(name);
                opening.push_str("=\"");
                if name == "w:val" {
                    opening.push_str("26");
                    found = true;
                } else {
                    opening.push_str(
                        std::str::from_utf8(&attribute.value)
                            .map_err(|e| template_error(e.to_string()))?,
                    );
                }
                opening.push('"');
            }
            if !found {
                opening.push_str(" w:val=\"26\"");
            }
            opening.push_str(if size_node.empty { "/>" } else { ">" });
            replace(edits, size_node.range.start..size_node.open_end, opening);
        } else {
            missing.push_str(&format!("<{size_name} w:val=\"26\"/>"));
        }
    }
    if !missing.is_empty() {
        replace(edits, node.close_start..node.close_start, missing);
    }
    Ok(())
}
fn apply_edits(xml: &str, mut edits: Vec<Edit>) -> Result<String, ReportError> {
    edits.sort_by_key(|edit| {
        (
            edit.range.start,
            edit.range.end,
            !edit.replacement.starts_with("<w:rPr>"),
        )
    });
    let mut output = String::new();
    let mut offset = 0;
    for edit in edits {
        if edit.range.start < offset
            || edit.range.end > xml.len()
            || !xml.is_char_boundary(edit.range.start)
            || !xml.is_char_boundary(edit.range.end)
        {
            return Err(template_error("overlapping or invalid document edits"));
        }
        output.push_str(&xml[offset..edit.range.start]);
        output.push_str(&edit.replacement);
        offset = edit.range.end;
    }
    output.push_str(&xml[offset..]);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn shift() -> Shift {
        Shift::parse("2025-12-31", 2).unwrap()
    }
    fn activity(id: i64, text: &str) -> Activity {
        Activity {
            id,
            occurred_at: "2026-01-01T03:05:00Z".parse().unwrap(),
            message: text.into(),
        }
    }
    fn note(id: i64, text: &str) -> Note {
        Note {
            id,
            occurred_at: "2026-01-01T03:05:00Z".parse().unwrap(),
            message: text.into(),
        }
    }
    fn document(data: &[u8]) -> String {
        let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
        let mut file = archive.by_name(DOCUMENT).unwrap();
        let mut xml = String::new();
        file.read_to_string(&mut xml).unwrap();
        xml
    }
    fn archive_contents(data: &[u8], raw: bool) -> HashMap<String, Vec<u8>> {
        let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
        let mut result = HashMap::new();
        for i in 0..archive.len() {
            let mut file = if raw {
                archive.by_index_raw(i).unwrap()
            } else {
                archive.by_index(i).unwrap()
            };
            let name = file.name().to_owned();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            assert!(result.insert(name, bytes).is_none());
        }
        result
    }
    fn template_with_document(xml: &str) -> Vec<u8> {
        let mut archive = ZipArchive::new(Cursor::new(TEMPLATE)).unwrap();
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..archive.len() {
            let file = archive.by_index(i).unwrap();
            if file.name() == DOCUMENT {
                writer.start_file(DOCUMENT, file.options()).unwrap();
                writer.write_all(xml.as_bytes()).unwrap();
            } else {
                writer.raw_copy_file(file).unwrap();
            }
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn pasted_table_is_editable_with_seven_cells_and_word_line_breaks() {
        let pasted = concat!(
            "| **Floor 4** | **Sample Resident** | **Visitor** | **2 of 5** | ",
            "**Blue Hatchback**<br>**TEST123** | **2026-12-11**<br>**11:09 AM** | ",
            "**2026-12-11**<br>**05:09 PM** |\r\n",
            "| :---: | :---: | :---: | :---: | :---: | :---: | :---: |"
        );
        let mut output = Cursor::new(Vec::new());
        render_docx(shift(), &[activity(1, pasted)], &[], "", &mut output).unwrap();
        let xml = document(output.get_ref());
        let tree = XmlTree::parse(&xml).unwrap();
        let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let cells = tree.children(structure.activity_rows[FIRST_ACTIVITY_ROW], "w:tc");
        assert_eq!(tree.text(cells[0]).unwrap(), "22:05");
        let table = tree.child(cells[1], "w:tbl").unwrap();
        let borders = tree.descendants(table, "w:tblBorders")[0];
        assert!(tree.child(borders, "w:insideV").is_some());
        let row = tree.children(table, "w:tr");
        assert_eq!(row.len(), 1);
        assert_eq!(tree.children(row[0], "w:tc").len(), 7);
        let vehicle = tree.children(row[0], "w:tc")[4];
        assert_eq!(tree.text(vehicle).unwrap(), "Blue HatchbackTEST123");
        assert_eq!(tree.descendants(vehicle, "w:br").len(), 1);
        let paragraph = tree.child(vehicle, "w:p").unwrap();
        for run in tree.children(paragraph, "w:r") {
            if !tree.text(run).unwrap().is_empty() {
                let bold = tree.descendants(run, "w:b")[0];
                assert!(xml[tree.nodes[bold].range.clone()].contains("w:val=\"1\""));
            }
        }
        let alignment = tree.descendants(vehicle, "w:jc")[0];
        assert!(xml[tree.nodes[alignment].range.clone()].contains("w:val=\"center\""));
        assert!(tree.child(cells[1], "w:p").unwrap() > table);
        assert!(!xml.contains(pasted.lines().nth(1).unwrap()));
    }

    #[test]
    fn recovers_a_table_saved_by_the_single_line_activity_field() {
        let flattened = "| Floor 4 | **Check-in**<br>11:09 AM || :---: | :---: |";
        let mut output = Cursor::new(Vec::new());
        render_docx(shift(), &[activity(1, flattened)], &[], "", &mut output).unwrap();
        let xml = document(output.get_ref());
        let tree = XmlTree::parse(&xml).unwrap();
        let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let description = tree.children(structure.activity_rows[FIRST_ACTIVITY_ROW], "w:tc")[1];
        let table = tree.child(description, "w:tbl").unwrap();
        let cells = tree.descendants(table, "w:tc");
        assert_eq!(cells.len(), 2);
        assert_eq!(tree.text(cells[0]).unwrap(), "Floor 4");
        assert_eq!(tree.text(cells[1]).unwrap(), "Check-in11:09 AM");
        assert_eq!(tree.descendants(cells[1], "w:br").len(), 1);
    }

    #[test]
    fn table_body_preserves_prose_escaping_and_handover_notes() {
        let plain = "Gate A | Gate B\n| --- |";
        let handover = concat!(
            "Parking update\n\n",
            "Location | Status\n",
            ":--- | ---:\n",
            "Note to next guard | A & B \\| <tag><br />**Done**\n\n",
            "End of update"
        );
        let mut output = Cursor::new(Vec::new());
        render_docx(
            shift(),
            &[activity(1, plain)],
            &[note(1, handover)],
            "",
            &mut output,
        )
        .unwrap();
        let xml = document(output.get_ref());
        let tree = XmlTree::parse(&xml).unwrap();
        let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let cells = tree.children(structure.activity_rows[FIRST_ACTIVITY_ROW], "w:tc");
        assert!(tree.child(cells[1], "w:tbl").is_none());
        assert_eq!(tree.text(cells[1]).unwrap(), plain);
        let table = tree.child(structure.note_cell, "w:tbl").unwrap();
        let rows = tree.children(table, "w:tr");
        assert_eq!(rows.len(), 2);
        let cells = tree.children(rows[1], "w:tc");
        assert_eq!(tree.text(cells[0]).unwrap(), "Note to next guard");
        assert_eq!(tree.text(cells[1]).unwrap(), "A & B | <tag>Done");
        assert_eq!(tree.descendants(cells[1], "w:br").len(), 1);
        let align = tree.descendants(cells[1], "w:jc")[0];
        assert!(xml[tree.nodes[align].range.clone()].contains("w:val=\"right\""));
        let paragraphs = tree.children(structure.note_cell, "w:p");
        assert!(paragraphs[1] < table);
        assert_eq!(tree.text(paragraphs[1]).unwrap(), "Parking update");
        assert!(paragraphs.last().unwrap() > &table);
        assert_eq!(
            tree.text(*paragraphs.last().unwrap()).unwrap(),
            "End of update"
        );
    }

    #[test]
    fn selected_date_toronto_times_notes_and_members_match_legacy() {
        let activities = [activity(1, "A < B & C > D")];
        let notes = [
            note(2, "First <note> & message\r\nnext line"),
            note(1, "Second note"),
        ];
        let mut output = Cursor::new(Vec::new());
        render_docx(
            shift(),
            &activities,
            &notes,
            "Rain / -1.2 °C (ECCC)",
            &mut output,
        )
        .unwrap();
        let bytes = output.into_inner();
        let xml = document(&bytes);
        let tree = XmlTree::parse(&xml).unwrap();
        let s = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        assert_eq!(tree.text(s.date_cell).unwrap(), "Date: 31 December, 2025.");
        assert_eq!(
            tree.text(s.signature_date).unwrap().trim(),
            "Date:            2025-12-31"
        );
        assert_eq!(
            tree.text_node(s.weather_values[0]).unwrap(),
            "Rain / -1.2 °C (ECCC)"
        );
        for n in &s.weather_values[1..] {
            assert_eq!(tree.text_node(*n).unwrap(), "");
        }
        let fixed = tree.children(s.activity_rows[2], "w:tc");
        assert_eq!(tree.text(fixed[0]).unwrap(), "07:15");
        let defaults = template_guard_details().unwrap();
        assert_eq!(s.header_guards(&tree).unwrap(), defaults);
        assert_eq!(
            value_after_label(&tree, s.signature_paragraph, "Signature:").unwrap(),
            defaults.on_duty
        );
        assert_eq!(
            tree.text(fixed[1]).unwrap(),
            format!(
                "Got updates from {} and checked emails/shift reports.",
                defaults.relieved
            )
        );
        assert_eq!(
            tree.text(s.start_handover_cell).unwrap().trim(),
            defaults.opening_description()
        );
        assert_eq!(
            tree.text(s.end_handover_cell).unwrap().trim(),
            defaults.closing_description()
        );
        assert_eq!(
            tree.text(s.note_heading).unwrap().trim(),
            defaults.handoff_heading()
        );
        let cells = tree.children(s.activity_rows[3], "w:tc");
        assert_eq!(tree.text(cells[0]).unwrap(), "22:05");
        assert_eq!(tree.text(cells[1]).unwrap(), activities[0].message);
        for cell in cells {
            for run in tree.descendants(cell, "w:r") {
                let pr = tree.child(run, "w:rPr").unwrap();
                for name in ["w:sz", "w:szCs"] {
                    let size = tree.child(pr, name).unwrap();
                    assert!(xml[tree.nodes[size].range.clone()].contains("w:val=\"26\""));
                }
            }
        }
        let paragraphs = tree.children(s.note_cell, "w:p");
        assert_eq!(paragraphs.len(), 3);
        assert_eq!(
            tree.text(paragraphs[1]).unwrap(),
            "First <note> & messagenext line"
        );
        assert_eq!(tree.descendants(paragraphs[1], "w:br").len(), 1);
        assert_eq!(tree.text(paragraphs[2]).unwrap(), "Second note");
        let note_xml = &xml[tree.nodes[paragraphs[1]].range.clone()];
        assert!(note_xml.contains(
            "<w:b w:val=\"0\"/><w:bCs w:val=\"0\"/><w:sz w:val=\"23\"/><w:szCs w:val=\"23\"/>"
        ));
        assert!(note_xml.contains("xml:space=\"preserve\""));
        for raw in [false, true] {
            let before = archive_contents(TEMPLATE, raw);
            let after = archive_contents(&bytes, raw);
            assert_eq!(before.len(), after.len());
            for (name, data) in before {
                if name != DOCUMENT {
                    assert_eq!(after.get(&name), Some(&data), "member {name}");
                }
            }
        }
        let original = document(TEMPLATE);
        let original_tree = XmlTree::parse(&original).unwrap();
        let original_structure =
            Structure::validate(&original_tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let original_heading = original_structure.note_heading;
        assert_eq!(
            &original[original_tree.nodes[original_heading].range.clone()],
            &xml[tree.nodes[paragraphs[0]].range.clone()]
        );
        // Restoring the weather and removing added notes must recover the
        // original blocks, allowing for the signature name and date edits.
        let mut restored = Vec::new();
        for (generated, source) in s
            .weather_values
            .iter()
            .zip(&original_structure.weather_values)
        {
            replace_text(
                &tree,
                *generated,
                &original_tree.text_node(*source).unwrap(),
                &mut restored,
            )
            .unwrap();
        }
        for paragraph in &paragraphs[1..] {
            replace(&mut restored, tree.nodes[*paragraph].range.clone(), "");
        }
        let mut signature_edits = Vec::new();
        replace_labeled_text(
            &original_tree,
            original_structure.signature_paragraph,
            "Signature:",
            &defaults.on_duty,
            &mut signature_edits,
        )
        .unwrap();
        set_signature_date(
            &original_tree,
            original_structure.signature_date,
            shift().date(),
            &mut signature_edits,
        )
        .unwrap();
        let expected_signature_xml = apply_edits(&original, signature_edits).unwrap();
        let expected_tree = XmlTree::parse(&expected_signature_xml).unwrap();
        let expected_structure =
            Structure::validate(&expected_tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let restored = apply_edits(&xml, restored).unwrap();
        let restored_tree = XmlTree::parse(&restored).unwrap();
        let restored_structure =
            Structure::validate(&restored_tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let ancestor_cell = |tree: &XmlTree<'_>, cell: usize| {
            let row = tree.nodes[cell].parent.unwrap();
            let table = tree.nodes[row].parent.unwrap();
            tree.nodes[table].parent.unwrap()
        };
        let old_signature = ancestor_cell(&expected_tree, expected_structure.note_cell);
        let new_signature = ancestor_cell(&restored_tree, restored_structure.note_cell);
        assert_eq!(
            &expected_signature_xml[expected_tree.nodes[old_signature].range.clone()],
            &restored[restored_tree.nodes[new_signature].range.clone()]
        );
        let weather_cell = |tree: &XmlTree<'_>, value: usize| {
            let run = tree.nodes[value].parent.unwrap();
            let paragraph = tree.nodes[run].parent.unwrap();
            tree.nodes[paragraph].parent.unwrap()
        };
        let old_weather = weather_cell(&original_tree, original_structure.weather_values[0]);
        let new_weather = weather_cell(&restored_tree, restored_structure.weather_values[0]);
        assert_eq!(
            &original[original_tree.nodes[old_weather].range.clone()],
            &restored[restored_tree.nodes[new_weather].range.clone()]
        );
    }

    #[test]
    fn custom_guards_replace_header_signature_and_handover_values() {
        let guards = GuardDetails {
            on_duty: "Sample Duty Guard".into(),
            relieved: "Sample Relieved Guard".into(),
            relieving: "Sample Relieving Guard".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let mut output = Cursor::new(Vec::new());
        render_docx_with_guards(shift(), &[], &[], "", &guards, &mut output).unwrap();

        let xml = document(&output.into_inner());
        let tree = XmlTree::parse(&xml).unwrap();
        let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        assert_eq!(
            tree.text(structure.on_duty_cell).unwrap(),
            "Security Guard:  Sample Duty Guard"
        );
        assert_eq!(
            tree.text(structure.relieved_cell).unwrap(),
            "Relieved: Sample Relieved Guard"
        );
        assert_eq!(
            tree.text(structure.relieving_cell).unwrap(),
            "Relieved by: Sample Relieving Guard"
        );
        assert_eq!(
            tree.text(structure.signature_paragraph).unwrap(),
            "Signature:  Sample Duty Guard"
        );
        assert_eq!(
            tree.text(structure.note_cell).unwrap(),
            "Note to S/O Sample Relieving Guard: "
        );
        let fixed_cells = tree.children(structure.activity_rows[FIXED_ACTIVITY_ROW], "w:tc");
        assert_eq!(
            tree.text(fixed_cells[1]).unwrap(),
            "Got updates from Sample Relieved Guard and checked emails/shift reports."
        );
        assert_eq!(
            tree.text(structure.start_handover_cell).unwrap(),
            "S/G Sample Duty Guard on site; on duty. Met S/G Sample Relieved Guard; received a set of keys, site cell phone and one radio walkie-talkie. "
        );
        assert_eq!(
            tree.text(structure.end_handover_cell).unwrap(),
            "S/G Sample Duty Guard off duty, handed over the keys and site cell phone to Sample Relieving Guard."
        );
        assert_eq!(
            tree.text(structure.signature_date).unwrap().trim(),
            "Date:            2025-12-31"
        );

        let defaults = template_guard_details().unwrap();
        let template_xml = document(TEMPLATE);
        let template_tree = XmlTree::parse(&template_xml).unwrap();
        let template_structure =
            Structure::validate(&template_tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        assert_eq!(
            defaults.on_duty,
            value_after_label(
                &template_tree,
                template_structure.on_duty_cell,
                "Security Guard:"
            )
            .unwrap()
        );
        assert_eq!(
            defaults.relieved,
            value_after_label(
                &template_tree,
                template_structure.relieved_cell,
                "Relieved:"
            )
            .unwrap()
        );
        assert_eq!(
            defaults.relieving,
            value_after_label(
                &template_tree,
                template_structure.relieving_cell,
                "Relieved by:"
            )
            .unwrap()
        );

        let bad_guards = GuardDetails {
            on_duty: "Invalid\u{1} Guard".into(),
            ..guards
        };
        let mut unchanged = Cursor::new(b"existing".to_vec());
        assert!(
            render_docx_with_guards(shift(), &[], &[], "", &bad_guards, &mut unchanged).is_err()
        );
        assert_eq!(unchanged.into_inner(), b"existing");
    }

    #[test]
    fn merged_handover_runs_and_escaped_names_preserve_all_activities_and_notes() {
        // Word may save either description as one text run spanning both names.
        let original = document(TEMPLATE);
        let tree = XmlTree::parse(&original).unwrap();
        let structure = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let mut edits = Vec::new();
        for cell in [structure.start_handover_cell, structure.end_handover_cell] {
            set_cell_text(&tree, cell, &tree.text(cell).unwrap(), false, &mut edits).unwrap();
        }
        let template = template_with_document(&apply_edits(&original, edits).unwrap());
        let guards = GuardDetails {
            on_duty: "Example A & B".into(),
            relieved: "Example <C>".into(),
            relieving: "D. Éxample".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let activities: Vec<_> = (0..TEMPLATE_ACTIVITY_ROWS)
            .map(|id| activity(id as i64, &format!("S/G example entry {id}")))
            .collect();
        let notes = [note(
            1,
            "Note to S/O Example: keep this text & punctuation.",
        )];
        let output =
            render_from_template(&template, shift(), &activities, &notes, "", Some(&guards))
                .unwrap();

        let xml = document(&output);
        let tree = XmlTree::parse(&xml).unwrap();
        let s = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        assert_eq!(s.header_guards(&tree).unwrap(), guards);
        assert_eq!(
            tree.text(s.start_handover_cell).unwrap().trim(),
            guards.opening_description()
        );
        assert_eq!(
            tree.text(s.end_handover_cell).unwrap().trim(),
            guards.closing_description()
        );
        assert_eq!(
            tree.text(s.note_heading).unwrap().trim(),
            guards.handoff_heading()
        );
        let paragraphs = tree.children(s.note_cell, "w:p");
        assert_eq!(tree.text(paragraphs[1]).unwrap(), notes[0].message);
        for (index, activity) in activities.iter().enumerate() {
            let cells = tree.children(s.activity_rows[FIRST_ACTIVITY_ROW + index], "w:tc");
            assert_eq!(tree.text(cells[1]).unwrap(), activity.message);
        }
    }

    #[test]
    fn full_template_weather_fallback_and_invalid_inputs_do_not_touch_writer() {
        let activities: Vec<_> = (0..24).map(|i| activity(i, &format!("Item {i}"))).collect();
        let mut output = Cursor::new(Vec::new());
        render_docx(shift(), &activities, &[], "", &mut output).unwrap();
        let xml = document(&output.into_inner());
        let tree = XmlTree::parse(&xml).unwrap();
        let s = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        assert_eq!(
            tree.text_node(s.weather_values[0]).unwrap(),
            "Weather unavailable"
        );
        let cells = tree.children(s.activity_rows[26], "w:tc");
        assert_eq!(tree.text(cells[1]).unwrap(), "Item 23");
        for (activities, notes, weather) in [
            (&[][..], &[note(1, " \n\t")][..], ""),
            (&[activity(1, "bad\u{1}")][..], &[][..], ""),
            (&[][..], &[][..], "bad\u{0}"),
        ] {
            let mut output = Cursor::new(b"existing".to_vec());
            assert!(render_docx(shift(), activities, notes, weather, &mut output).is_err());
            assert_eq!(output.into_inner(), b"existing");
        }
    }

    #[test]
    fn shift_hours_set_the_header_and_the_entries_around_the_activities() {
        let guards = |start: &str, end: &str| GuardDetails {
            on_duty: "Sample Duty Guard".into(),
            relieved: "Sample Relieved Guard".into(),
            relieving: "Sample Relieving Guard".into(),
            start_time: start.into(),
            end_time: end.into(),
        };
        let activities: Vec<_> = (0..=TEMPLATE_ACTIVITY_ROWS)
            .map(|i| activity(i as i64, "Item"))
            .collect();
        for (start, end, header, [arrival, update, closing, handoff]) in [
            (
                "07:00",
                "15:00",
                ["0700", "1500"],
                ["06:50", "07:15", "14:30", "15:00"],
            ),
            (
                "15:00",
                "23:00",
                ["1500", "2300"],
                ["14:50", "15:15", "22:30", "23:00"],
            ),
            (
                "23:00",
                "07:00",
                ["2300", "0700"],
                ["22:50", "23:15", "06:30", "07:00"],
            ),
            // The entries themselves can cross midnight.
            (
                "00:05",
                "00:10",
                ["0005", "0010"],
                ["23:55", "00:20", "23:40", "00:10"],
            ),
        ] {
            let guards = guards(start, end);
            // One report fits the template and the other adds a row.
            for activities in [&activities[..1], &activities[..]] {
                let rows = activities.len().max(TEMPLATE_ACTIVITY_ROWS);
                let mut output = Cursor::new(Vec::new());
                render_docx_with_guards(shift(), activities, &[], "", &guards, &mut output)
                    .unwrap();
                let xml = document(output.get_ref());
                let tree = XmlTree::parse(&xml).unwrap();
                let s = Structure::validate(&tree, rows).unwrap();
                assert_eq!(s.header_guards(&tree).unwrap(), guards);
                assert_eq!(
                    tree.text(s.start_time).unwrap(),
                    format!("Shift Start time:{}", header[0])
                );
                assert_eq!(
                    tree.text(s.end_time).unwrap(),
                    format!("Shift End time: {}", header[1])
                );
                let time = |row: usize| {
                    let cells = tree.children(s.activity_rows[row], "w:tc");
                    tree.text(cells[0]).unwrap()
                };
                assert_eq!(time(START_HANDOVER_ROW), arrival);
                assert_eq!(time(FIXED_ACTIVITY_ROW), update);
                assert_eq!(time(FIRST_ACTIVITY_ROW), "22:05");
                assert_eq!(time(FIRST_ACTIVITY_ROW + rows), closing);
                assert_eq!(time(FIRST_ACTIVITY_ROW + rows + 1), handoff);
            }
        }

        let mut unchanged = Cursor::new(b"existing".to_vec());
        for guards in [guards("7 AM", "15:00"), guards("07:00", "")] {
            assert!(matches!(
                render_docx_with_guards(shift(), &[], &[], "", &guards, &mut unchanged),
                Err(ReportError::InvalidShiftTime)
            ));
        }
        assert_eq!(unchanged.into_inner(), b"existing");
    }

    fn paragraph_ids(xml: &str) -> Vec<&str> {
        xml.split("w14:paraId=\"")
            .skip(1)
            .map(|rest| &rest[..rest.find('"').unwrap()])
            .collect()
    }

    #[test]
    fn longer_reports_keep_every_activity_in_order_before_the_closing_entries() {
        let guards = GuardDetails {
            on_duty: "Sample Duty Guard".into(),
            relieved: "Sample Relieved Guard".into(),
            relieving: "Sample Relieving Guard".into(),
            start_time: "07:00".into(),
            end_time: "15:00".into(),
        };
        let notes = [note(1, "Parcel held at the desk")];
        for count in [25, 60] {
            let mut activities: Vec<_> = (0..count)
                .map(|i| activity(i as i64, &format!("Item {i}")))
                .collect();
            // The first copied row and the last one also handle special content.
            activities[24].message = "Gate <B> & \"C\" reopened at the caf\u{e9}".into();
            if count > 25 {
                activities[count - 1].message =
                    "| Floor 4 | Clear & locked |\n| --- | --- |".into();
            }
            let mut output = Cursor::new(Vec::new());
            render_docx_with_guards(shift(), &activities, &notes, "Clear", &guards, &mut output)
                .unwrap();
            let bytes = output.into_inner();
            let xml = document(&bytes);
            let tree = XmlTree::parse(&xml).unwrap();
            let s = Structure::validate(&tree, count).unwrap();

            // Three rows above the activities and three below them.
            assert_eq!(s.activity_rows.len(), count + 6);
            for (index, activity) in activities.iter().enumerate() {
                let cells = tree.children(s.activity_rows[FIRST_ACTIVITY_ROW + index], "w:tc");
                assert_eq!(tree.text(cells[0]).unwrap(), "22:05");
                if let Some(table) = tree.child(cells[1], "w:tbl") {
                    let inner = tree.descendants(table, "w:tc");
                    assert_eq!(index, count - 1);
                    assert_eq!(tree.text(inner[0]).unwrap(), "Floor 4");
                    assert_eq!(tree.text(inner[1]).unwrap(), "Clear & locked");
                    continue;
                }
                assert_eq!(tree.text(cells[1]).unwrap(), activity.message);
                for cell in cells {
                    for run in tree.descendants(cell, "w:r") {
                        let properties = tree.child(run, "w:rPr").unwrap();
                        let size = tree.child(properties, "w:sz").unwrap();
                        assert!(xml[tree.nodes[size].range.clone()].contains("w:val=\"26\""));
                    }
                }
            }
            let closing_entry = s.activity_rows[FIRST_ACTIVITY_ROW + count];
            let cells = tree.children(closing_entry, "w:tc");
            assert_eq!(tree.text(cells[0]).unwrap(), "14:30");
            let handoff = tree.nodes[s.end_handover_cell].parent.unwrap();
            assert_eq!(handoff, s.activity_rows[FIRST_ACTIVITY_ROW + count + 1]);
            assert_eq!(
                tree.text(s.end_handover_cell).unwrap().trim(),
                guards.closing_description()
            );
            assert_eq!(
                tree.text(s.start_handover_cell).unwrap().trim(),
                guards.opening_description()
            );
            assert_eq!(s.header_guards(&tree).unwrap(), guards);
            assert_eq!(
                value_after_label(&tree, s.signature_paragraph, "Signature:").unwrap(),
                guards.on_duty
            );
            assert_eq!(
                tree.text(s.signature_date).unwrap().trim(),
                "Date:            2025-12-31"
            );
            assert_eq!(
                tree.text(s.note_cell).unwrap(),
                format!("{} {}", guards.handoff_heading(), notes[0].message)
            );

            let ids = paragraph_ids(&xml);
            assert_eq!(
                ids.len(),
                ids.iter().collect::<HashSet<_>>().len(),
                "paragraph IDs must stay unique"
            );
            let before = archive_contents(TEMPLATE, true);
            let after = archive_contents(&bytes, true);
            assert_eq!(before.len(), after.len());
            for (name, data) in before {
                if name != DOCUMENT {
                    assert_eq!(after.get(&name), Some(&data), "member {name}");
                }
            }
        }
    }

    #[test]
    fn reports_that_fit_the_template_keep_its_rows() {
        let original = document(TEMPLATE);
        let tree = XmlTree::parse(&original).unwrap();
        let template = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        for count in [0, 2, TEMPLATE_ACTIVITY_ROWS] {
            let activities: Vec<_> = (0..count).map(|i| activity(i as i64, "Item")).collect();
            let mut output = Cursor::new(Vec::new());
            render_docx(shift(), &activities, &[], "", &mut output).unwrap();
            let xml = document(output.get_ref());
            let rendered_tree = XmlTree::parse(&xml).unwrap();
            let rendered = Structure::validate(&rendered_tree, TEMPLATE_ACTIVITY_ROWS).unwrap();

            assert_eq!(rendered.activity_rows.len(), template.activity_rows.len());
            assert_eq!(paragraph_ids(&xml), paragraph_ids(&original));
            // Unused blank rows and the spare row after the handoff are untouched.
            for index in (FIRST_ACTIVITY_ROW + count..FIRST_ACTIVITY_ROW + TEMPLATE_ACTIVITY_ROWS)
                .chain([template.activity_rows.len() - 1])
            {
                assert_eq!(
                    xml[rendered_tree.nodes[rendered.activity_rows[index]]
                        .range
                        .clone()],
                    original[tree.nodes[template.activity_rows[index]].range.clone()],
                    "row {index} with {count} activities"
                );
            }
        }
    }

    /// The last body table's row count, and the XML between it and the section
    /// properties.
    fn report_ending(data: &[u8]) -> (usize, String) {
        let xml = document(data);
        let tree = XmlTree::parse(&xml).unwrap();
        let body = tree.child(0, "w:body").unwrap();
        let table = *tree.children(body, "w:tbl").last().unwrap();
        let section = tree.child(body, "w:sectPr").unwrap();
        let after = &xml[tree.nodes[table].range.end..tree.nodes[section].range.start];
        (tree.children(table, "w:tr").len(), after.to_owned())
    }

    #[test]
    fn only_a_longer_report_gives_up_the_space_after_the_signature() {
        let activities: Vec<_> = (0..=TEMPLATE_ACTIVITY_ROWS)
            .map(|i| activity(i as i64, "Item"))
            .collect();
        let render = |template: &[u8], activities: &[Activity]| {
            render_from_template(template, shift(), activities, &[], "", None).unwrap()
        };
        let (rows, after) = report_ending(&render(TEMPLATE, &activities[1..]));
        assert_eq!(rows, 2);
        assert_eq!(after.matches("<w:p ").count(), 2);
        assert_eq!(
            report_ending(&render(TEMPLATE, &activities)),
            (1, CLOSING_PARAGRAPH.to_owned())
        );

        // A template that prints something in that space keeps it.
        const PRINTED: &str = "<w:p><w:r><w:t>Site copy</w:t></w:r></w:p>";
        let original = document(TEMPLATE);
        let tree = XmlTree::parse(&original).unwrap();
        let body = tree.child(0, "w:body").unwrap();
        let table = *tree.children(body, "w:tbl").last().unwrap();
        let last_row = *tree.children(table, "w:tr").last().unwrap();
        let cell_paragraph = tree.descendants(last_row, "w:p")[0];
        let end = tree.nodes[tree.child(body, "w:sectPr").unwrap()]
            .range
            .start;
        let mut edits = Vec::new();
        replace(
            &mut edits,
            tree.nodes[cell_paragraph].range.clone(),
            PRINTED,
        );
        replace(&mut edits, end..end, PRINTED);
        let template = template_with_document(&apply_edits(&original, edits).unwrap());
        let (rows, after) = report_ending(&render(&template, &activities));
        assert_eq!(rows, 2);
        assert!(after.ends_with(PRINTED));
        assert!(!after.contains(CLOSING_PARAGRAPH));
    }

    #[test]
    fn rejects_malformed_templates_and_missing_contract_elements() {
        assert!(render_from_template(b"not a zip", shift(), &[], &[], "", None).is_err());
        let original = document(TEMPLATE);
        let tree = XmlTree::parse(&original).unwrap();
        let s = Structure::validate(&tree, TEMPLATE_ACTIVITY_ROWS).unwrap();
        let mut cases = Vec::new();
        for replacement in ["", "<w:p><w:r><w:t>Note to S/O :</w:t></w:r></w:p>"] {
            cases.push(Edit {
                range: tree.nodes[s.note_heading].range.clone(),
                replacement: replacement.into(),
            });
        }
        cases.push(Edit {
            range: tree.nodes[s.signature_date].range.clone(),
            replacement: String::new(),
        });
        let weather = s.weather_values[0];
        let weather_row = tree.nodes[tree.nodes[tree.nodes[weather].parent.unwrap()]
            .parent
            .unwrap()]
        .parent
        .unwrap();
        let weather_label = tree.descendants(weather_row, "w:t")[0];
        cases.push(Edit {
            range: tree.nodes[weather_label].open_end..tree.nodes[weather_label].close_start,
            replacement: "wrong label".into(),
        });
        let date_text = tree
            .descendants(s.signature_date, "w:t")
            .into_iter()
            .find(|n| tree.text_node(*n).unwrap().contains("202"))
            .unwrap();
        cases.push(Edit {
            range: tree.nodes[date_text].open_end..tree.nodes[date_text].close_start,
            replacement: "invalid".into(),
        });
        let note_row = tree.nodes[s.note_cell].parent.unwrap();
        cases.push(Edit {
            range: tree.nodes[note_row].close_start..tree.nodes[note_row].close_start,
            replacement: original[tree.nodes[s.note_cell].range.clone()].to_owned(),
        });
        let signature_container = tree.nodes[s.signature_date].parent.unwrap();
        let signature = tree
            .children(signature_container, "w:p")
            .into_iter()
            .find(|p| tree.text(*p).unwrap().trim().starts_with("Signature:"))
            .unwrap();
        cases.push(Edit {
            range: tree.nodes[signature].range.clone(),
            replacement: String::new(),
        });
        for time in [s.start_time, s.end_time] {
            cases.push(Edit {
                range: tree.nodes[time].range.clone(),
                replacement: String::new(),
            });
        }
        let heading_cell = tree.children(s.activity_rows[0], "w:tc")[0];
        cases.push(Edit {
            range: tree.nodes[heading_cell].range.clone(),
            replacement: String::new(),
        });
        for edit in cases {
            let mutated = apply_edits(&original, vec![edit]).unwrap();
            let template = template_with_document(&mutated);
            assert!(render_from_template(&template, shift(), &[], &[], "", None).is_err());
        }
        let malformed = template_with_document("<w:document><w:body></w:document>");
        assert!(render_from_template(&malformed, shift(), &[], &[], "", None).is_err());
    }
}
