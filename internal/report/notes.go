package report

import (
	"fmt"
	"strings"
	"time"

	"github.com/beevik/etree"
)

// Validate the nested note box and its surrounding signature block before
// changing any content. Do not depend on the guard's name in the heading.
func validateNoteSection(document *etree.Document) (*etree.Element, *etree.Element, error) {
	var noteCell *etree.Element
	for _, cell := range document.FindElements("//w:tc") {
		paragraph := cell.FindElement("./w:p")
		if paragraph != nil && strings.HasPrefix(strings.TrimSpace(elementText(paragraph)), "Note to ") {
			if noteCell != nil {
				return nil, nil, fmt.Errorf("multiple note sections found in template")
			}
			noteCell = cell
		}
	}
	if noteCell == nil {
		return nil, nil, fmt.Errorf("note section not found in template")
	}
	row := noteCell.Parent()
	if row == nil || row.Tag != "tr" || row.Parent() == nil || row.Parent().Tag != "tbl" {
		return nil, nil, fmt.Errorf("invalid note table structure")
	}
	container := row.Parent().Parent()
	if container == nil || container.Tag != "tc" {
		return nil, nil, fmt.Errorf("note table is not inside the signature block")
	}
	var dateParagraph *etree.Element
	hasSignature := false
	for _, paragraph := range container.FindElements("./w:p") {
		text := strings.TrimSpace(elementText(paragraph))
		if strings.HasPrefix(text, "Signature:") {
			hasSignature = true
		}
		if strings.HasPrefix(text, "Date:") {
			if dateParagraph != nil {
				return nil, nil, fmt.Errorf("multiple signature dates found in template")
			}
			if _, err := time.Parse("2006-01-02", strings.TrimSpace(strings.TrimPrefix(text, "Date:"))); err != nil {
				return nil, nil, fmt.Errorf("invalid signature date in template: %w", err)
			}
			dateParagraph = paragraph
		}
	}
	if !hasSignature || dateParagraph == nil {
		return nil, nil, fmt.Errorf("signature or date missing beneath note section")
	}
	return noteCell, dateParagraph, nil
}

// Keep the label, spacing, and run properties; replace only the date text,
// which Word may have split across several runs.
func setSignatureDate(paragraph *etree.Element, date string) {
	text := elementText(paragraph)
	start := strings.Index(text, "Date:") + len("Date:")
	start += len(text[start:]) - len(strings.TrimLeft(text[start:], " \t\r\n"))
	offset := 0
	written := false
	for _, node := range paragraph.FindElements(".//w:t") {
		original := node.Text()
		end := offset + len(original)
		if end > start {
			prefix := ""
			if offset < start {
				prefix = original[:start-offset]
			}
			if !written {
				prefix += date
				written = true
			}
			node.SetText(prefix)
		}
		offset = end
	}
}
