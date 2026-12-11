use std::fmt::Write;

use quick_xml::escape::partial_escape;

// Fits the description and handover cells of the canonical report template.
const GRID_WIDTH_TWIPS: usize = 9000;
const MAX_WORD_COLUMNS: usize = 63;
const CELL_FONT_SIZE: u8 = 18;

pub(super) fn render(message: &str, paragraph_properties: &str, font_size: u8) -> Option<String> {
    let lines: Vec<_> = message.lines().collect();
    let mut output = String::new();
    let mut text_start = 0;
    let mut index = 0;

    while index < lines.len() {
        let Some((header, alignments, heading_lines)) = table_start(&lines[index..]) else {
            index += 1;
            continue;
        };
        if text_start < index {
            append_paragraph(
                &mut output,
                lines[text_start..index].iter().copied(),
                paragraph_properties,
                font_size,
            );
        }

        let width = GRID_WIDTH_TWIPS / header.len();
        output.push_str(concat!(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/>",
            "<w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>"
        ));
        for edge in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            write!(
                output,
                "<w:{edge} w:val=\"single\" w:sz=\"4\" w:color=\"BBC8CD\"/>"
            )
            .unwrap();
        }
        output.push_str("</w:tblBorders><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>");
        for _ in &header {
            write!(output, "<w:gridCol w:w=\"{width}\"/>").unwrap();
        }
        output.push_str("</w:tblGrid>");
        append_row(&mut output, &header, &alignments, width, true);

        index += heading_lines;
        while let Some(row) = lines.get(index).and_then(|line| split_row(line)) {
            if row.len() != header.len() {
                break;
            }
            append_row(&mut output, &row, &alignments, width, false);
            index += 1;
        }
        // Word requires an enclosing cell to end with a paragraph.
        output.push_str(concat!(
            "</w:tbl><w:p><w:pPr>",
            "<w:spacing w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>",
            "</w:pPr></w:p>"
        ));
        text_start = index;
    }

    if output.is_empty() {
        return None;
    }
    if text_start < lines.len() {
        append_paragraph(
            &mut output,
            lines[text_start..].iter().copied(),
            paragraph_properties,
            font_size,
        );
    }
    Some(output)
}

fn table_start(lines: &[&str]) -> Option<(Vec<String>, Vec<&'static str>, usize)> {
    let line = lines.first()?.trim();
    if let Some(separator) = lines.get(1)
        && let Some((header, alignments)) = table_heading(line, separator)
    {
        return Some((header, alignments, 2));
    }

    // The former single-line entry field removed the newline between these rows.
    if !line.starts_with('|') || !line.ends_with('|') {
        return None;
    }
    let boundary = line.rfind("||")? + 1;
    let (header, separator) = line.split_at(boundary);
    let (header, alignments) = table_heading(header, separator)?;
    Some((header, alignments, 1))
}

fn table_heading(header: &str, separator: &str) -> Option<(Vec<String>, Vec<&'static str>)> {
    let alignments: Vec<_> = split_row(separator)?
        .iter()
        .map(|cell| alignment(cell))
        .collect::<Option<_>>()?;
    let header = split_row(header)?;
    (header.len() == alignments.len() && header.len() <= MAX_WORD_COLUMNS)
        .then_some((header, alignments))
}

fn alignment(cell: &str) -> Option<&'static str> {
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    let dashes = cell.strip_prefix(':').unwrap_or(cell);
    let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
    if dashes.is_empty() || !dashes.bytes().all(|c| c == b'-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => "center",
        (false, true) => "right",
        _ => "left",
    })
}

fn split_row(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    let mut has_pipe = line.starts_with('|');
    let mut chars = line.strip_prefix('|').unwrap_or(line).chars().peekable();
    let mut cells = Vec::new();
    let mut cell = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cell.push('|');
            }
            '|' => {
                has_pipe = true;
                cells.push(cell.trim().to_owned());
                if chars.peek().is_none() {
                    return Some(cells);
                }
                cell.clear();
            }
            _ => cell.push(c),
        }
    }
    if !has_pipe || line == "|" {
        return None;
    }
    cells.push(cell.trim().to_owned());
    Some(cells)
}

fn append_row(
    output: &mut String,
    row: &[String],
    alignments: &[&str],
    width: usize,
    header: bool,
) {
    output.push_str("<w:tr>");
    if header {
        output.push_str("<w:trPr><w:tblHeader/></w:trPr>");
    }
    for (cell, alignment) in row.iter().zip(alignments) {
        write!(
            output,
            "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>"
        )
        .unwrap();
        if header {
            output.push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EFF2F3\"/>");
        }
        write!(
            output,
            concat!(
                "</w:tcPr><w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\"/>",
                "<w:jc w:val=\"{}\"/></w:pPr>"
            ),
            alignment
        )
        .unwrap();
        let content = cell.replace("<br />", "<br>").replace("<br/>", "<br>");
        let mut text = content.as_str();
        while let Some((prefix, strong, suffix)) =
            text.split_once("**").and_then(|(prefix, rest)| {
                rest.split_once("**")
                    .map(|(strong, suffix)| (prefix, strong, suffix))
            })
        {
            if !prefix.is_empty() {
                append_run(output, prefix.split("<br>"), CELL_FONT_SIZE, header);
            }
            append_run(output, strong.split("<br>"), CELL_FONT_SIZE, true);
            text = suffix;
        }
        if !text.is_empty() {
            append_run(output, text.split("<br>"), CELL_FONT_SIZE, header);
        }
        output.push_str("</w:p></w:tc>");
    }
    output.push_str("</w:tr>");
}

pub(super) fn append_paragraph<'a>(
    output: &mut String,
    lines: impl Iterator<Item = &'a str>,
    paragraph_properties: &str,
    font_size: u8,
) {
    output.push_str("<w:p>");
    output.push_str(paragraph_properties);
    append_run(output, lines, font_size, false);
    output.push_str("</w:p>");
}

fn append_run<'a>(output: &mut String, lines: impl Iterator<Item = &'a str>, size: u8, bold: bool) {
    let bold = u8::from(bold);
    write!(
        output,
        concat!(
            "<w:r><w:rPr><w:b w:val=\"{0}\"/><w:bCs w:val=\"{0}\"/>",
            "<w:sz w:val=\"{1}\"/><w:szCs w:val=\"{1}\"/></w:rPr>"
        ),
        bold, size
    )
    .unwrap();
    for (index, line) in lines.enumerate() {
        if index > 0 {
            output.push_str("<w:br/>");
        }
        output.push_str("<w:t xml:space=\"preserve\">");
        output.push_str(&partial_escape(line));
        output.push_str("</w:t>");
    }
    output.push_str("</w:r>");
}
