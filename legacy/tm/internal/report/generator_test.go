package report

import (
	"archive/zip"
	"bytes"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/beevik/etree"

	"tm/internal/entries"
)

func TestGenerateUpdatesExpectedCellsAndPreservesArchive(t *testing.T) {
	template := readProjectTemplate(t)
	outputPath := filepath.Join(t.TempDir(), "report.docx")
	items := []entries.Entry{
		{
			Time:    time.Date(2026, time.January, 1, 3, 5, 0, 0, time.UTC),
			Message: "A < B & C > D",
		},
	}
	now := time.Date(2026, time.January, 1, 4, 30, 0, 0, time.UTC)
	weather := "Rain / -1.2 °C (ECCC)"

	if err := Generate(outputPath, template, items, now, weather, "First <note> & message", "Second note"); err != nil {
		t.Fatalf("Generate() error = %v", err)
	}

	generated, err := os.ReadFile(outputPath)
	if err != nil {
		t.Fatalf("ReadFile() error = %v", err)
	}
	_, _, document, err := readTemplate(generated)
	if err != nil {
		t.Fatalf("read generated report: %v", err)
	}
	tables := document.FindElements("//w:tbl")
	headerRows := tables[headerTableIndex].FindElements("./w:tr")
	headerCells := headerRows[headerDateRowIndex].FindElements("./w:tc")
	if got := elementText(headerCells[headerDateCellIndex]); got != "Date: 31 December, 2025." {
		t.Fatalf("report date = %q", got)
	}
	weatherCell := headerRows[headerWeatherRowIndex].FindElements("./w:tc")[headerWeatherCellIndex]
	if got := elementText(weatherCell); got != "Weather Condition: "+weather {
		t.Fatalf("report weather = %q", got)
	}
	activityRows := tables[activityTableIndex].FindElements("./w:tr")
	fixedCells := activityRows[fixedActivityRow].FindElements("./w:tc")
	if got := elementText(fixedCells[0]); got != fixedActivityTime {
		t.Fatalf("fixed activity time = %q", got)
	}
	if got := elementText(fixedCells[1]); got != fixedActivityMessage {
		t.Fatalf("fixed activity message = %q", got)
	}
	entryCells := activityRows[firstEntryRow].FindElements("./w:tc")
	if got := elementText(entryCells[0]); got != "22:05" {
		t.Fatalf("entry time = %q, want Toronto time 22:05", got)
	}
	if got := elementText(entryCells[1]); got != items[0].Message {
		t.Fatalf("entry message = %q", got)
	}
	for _, cell := range entryCells[:2] {
		for _, run := range cell.FindElements(".//w:r") {
			for _, name := range []string{"w:sz", "w:szCs"} {
				size := run.FindElement("./w:rPr/" + name)
				if size == nil || size.SelectAttrValue("w:val", "") != "26" {
					t.Fatalf("activity %s must specify 13 pt", name)
				}
			}
		}
	}
	noteCell, dateParagraph, err := validateNoteSection(document)
	if err != nil {
		t.Fatal(err)
	}
	paragraphs := noteCell.FindElements("./w:p")
	if len(paragraphs) != 3 || elementText(paragraphs[1]) != "First <note> & message" || elementText(paragraphs[2]) != "Second note" {
		t.Fatalf("unexpected note paragraphs: %s", elementText(noteCell))
	}
	_, _, original, err := readTemplate(template)
	if err != nil {
		t.Fatal(err)
	}
	_, originalWeatherValues, _, err := validateTemplate(original)
	if err != nil {
		t.Fatal(err)
	}
	_, generatedWeatherValues, _, err := validateTemplate(document)
	if err != nil {
		t.Fatal(err)
	}
	// Restoring the original values should leave the weather cell identical.
	for i, originalValue := range originalWeatherValues {
		generatedWeatherValues[i].SetText(originalValue.Text())
	}
	originalHeaderRows := original.FindElements("//w:tbl")[headerTableIndex].FindElements("./w:tr")
	if !bytes.Equal(marshalElement(t, originalHeaderRows[headerWeatherRowIndex]), marshalElement(t, headerRows[headerWeatherRowIndex])) {
		t.Fatal("unexpected weather row or formatting changes")
	}
	originalCell, originalDate, err := validateNoteSection(original)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(marshalElement(t, originalCell.FindElement("./w:p")), marshalElement(t, paragraphs[0])) {
		t.Fatal("note heading changed")
	}
	if got, want := elementText(dateParagraph), strings.Replace(elementText(originalDate), "2026-08-03", "2025-12-31", 1); got != want {
		t.Fatalf("signature date = %q, want %q", got, want)
	}
	// Removing the intentionally inserted paragraphs and updating the original
	// date should leave an identical signature block, including formatting.
	noteCell.RemoveChild(paragraphs[1])
	noteCell.RemoveChild(paragraphs[2])
	setSignatureDate(originalDate, "2025-12-31")
	if !bytes.Equal(marshalElement(t, originalCell.Parent().Parent().Parent()), marshalElement(t, noteCell.Parent().Parent().Parent())) {
		t.Fatal("unexpected signature block or formatting changes")
	}

	assertUnchangedArchiveEntries(t, template, generated)
}

func marshalElement(t *testing.T, element *etree.Element) []byte {
	t.Helper()
	document := etree.NewDocument()
	document.SetRoot(element.Copy())
	data, err := document.WriteToBytes()
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestGenerateRejectsBrokenTemplateBeforeReplacingReport(t *testing.T) {
	for _, mutation := range []string{"missing heading", "missing date", "invalid date", "missing signature", "duplicate heading", "missing weather cell", "wrong weather label"} {
		t.Run(mutation, func(t *testing.T) {
			archive, file, document, err := readTemplate(readProjectTemplate(t))
			if err != nil {
				t.Fatal(err)
			}
			cell, date, err := validateNoteSection(document)
			if err != nil {
				t.Fatal(err)
			}
			switch mutation {
			case "missing heading":
				cell.RemoveChild(cell.FindElement("./w:p"))
			case "missing date":
				date.Parent().RemoveChild(date)
			case "invalid date":
				setSignatureDate(date, "invalid")
			case "missing signature":
				for _, paragraph := range date.Parent().FindElements("./w:p") {
					if strings.HasPrefix(elementText(paragraph), "Signature:") {
						paragraph.Parent().RemoveChild(paragraph)
					}
				}
			case "duplicate heading":
				cell.Parent().AddChild(cell.Copy())
			case "missing weather cell", "wrong weather label":
				weatherRow := document.FindElements("//w:tbl")[headerTableIndex].FindElements("./w:tr")[headerWeatherRowIndex]
				weatherCell := weatherRow.FindElements("./w:tc")[headerWeatherCellIndex]
				if mutation == "missing weather cell" {
					weatherRow.RemoveChild(weatherCell)
				} else {
					weatherCell.FindElement("./w:p/w:r/w:t").SetText("Other label: ")
				}
			}
			xmlData, err := document.WriteToBytes()
			if err != nil {
				t.Fatal(err)
			}
			modifiedPath := filepath.Join(t.TempDir(), "template.docx")
			if err := writeReport(modifiedPath, archive, file, xmlData); err != nil {
				t.Fatal(err)
			}
			modified, err := os.ReadFile(modifiedPath)
			if err != nil {
				t.Fatal(err)
			}
			outputDir := t.TempDir()
			outputPath := filepath.Join(outputDir, "report.docx")
			if err := os.WriteFile(outputPath, []byte("previous report"), 0o600); err != nil {
				t.Fatal(err)
			}
			if err := Generate(outputPath, modified, nil, time.Now(), "Weather unavailable", "Test note"); err == nil {
				t.Fatal("expected structure error")
			}
			remaining, err := os.ReadFile(outputPath)
			if err != nil || string(remaining) != "previous report" {
				t.Fatalf("existing report changed: %q, %v", remaining, err)
			}
			files, err := os.ReadDir(outputDir)
			if err != nil || len(files) != 1 {
				t.Fatalf("unexpected artifacts: %v, %v", files, err)
			}
		})
	}
}

func TestGenerateRejectsTooManyEntriesWithoutReplacingReport(t *testing.T) {
	outputPath := filepath.Join(t.TempDir(), "report.docx")
	previous := []byte("existing report")
	if err := os.WriteFile(outputPath, previous, 0o644); err != nil {
		t.Fatalf("WriteFile() error = %v", err)
	}

	items := make([]entries.Entry, maxEntries+1)
	err := Generate(outputPath, readProjectTemplate(t), items, time.Now(), "Weather unavailable")
	if err == nil {
		t.Fatal("Generate() error = nil, want capacity error")
	}
	got, readErr := os.ReadFile(outputPath)
	if readErr != nil {
		t.Fatalf("ReadFile() error = %v", readErr)
	}
	if !bytes.Equal(got, previous) {
		t.Fatalf("existing report changed after validation failure")
	}
}

func TestGenerateRejectsMalformedTemplateWithoutCreatingReport(t *testing.T) {
	outputDir := t.TempDir()
	outputPath := filepath.Join(outputDir, "report.docx")
	if err := Generate(outputPath, []byte("not a DOCX"), nil, time.Now(), "Weather unavailable"); err == nil {
		t.Fatal("Generate() error = nil, want invalid template error")
	}
	if _, err := os.Stat(outputPath); !os.IsNotExist(err) {
		t.Fatalf("report exists after invalid template: %v", err)
	}
	matches, err := filepath.Glob(filepath.Join(outputDir, "*.tmp"))
	if err != nil {
		t.Fatalf("Glob() error = %v", err)
	}
	if len(matches) != 0 {
		t.Fatalf("temporary reports left behind: %v", matches)
	}
}

func TestGenerateReplacesExistingReportWithoutTemporaryArtifacts(t *testing.T) {
	outputDir := t.TempDir()
	outputPath := filepath.Join(outputDir, "report.docx")
	template := readProjectTemplate(t)
	firstEntries := []entries.Entry{{Time: time.Now(), Message: "first report"}}
	if err := Generate(outputPath, template, firstEntries, time.Now(), "Weather unavailable"); err != nil {
		t.Fatalf("first Generate() error = %v", err)
	}

	secondEntries := []entries.Entry{{Time: time.Now(), Message: "replacement report"}}
	if err := Generate(outputPath, template, secondEntries, time.Now(), "Weather unavailable"); err != nil {
		t.Fatalf("second Generate() error = %v", err)
	}
	generated, err := os.ReadFile(outputPath)
	if err != nil {
		t.Fatalf("ReadFile() error = %v", err)
	}
	_, _, document, err := readTemplate(generated)
	if err != nil {
		t.Fatalf("read replacement report: %v", err)
	}
	rows := document.FindElements("//w:tbl")[activityTableIndex].FindElements("./w:tr")
	if got := elementText(rows[firstEntryRow].FindElements("./w:tc")[1]); got != "replacement report" {
		t.Fatalf("replacement message = %q", got)
	}

	files, err := os.ReadDir(outputDir)
	if err != nil {
		t.Fatalf("ReadDir() error = %v", err)
	}
	if len(files) != 1 || files[0].Name() != "report.docx" {
		t.Fatalf("output directory contains unexpected artifacts: %v", files)
	}
}

func readProjectTemplate(t *testing.T) []byte {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("..", "template", "Templates.docx"))
	if err != nil {
		t.Fatalf("read template: %v", err)
	}
	return data
}

func assertUnchangedArchiveEntries(t *testing.T, before, after []byte) {
	t.Helper()
	beforeFiles := archiveContents(t, before)
	afterFiles := archiveContents(t, after)
	if len(beforeFiles) != len(afterFiles) {
		t.Fatalf("archive entry count changed: %d -> %d", len(beforeFiles), len(afterFiles))
	}
	for name, beforeData := range beforeFiles {
		if name == "word/document.xml" {
			continue
		}
		afterData, ok := afterFiles[name]
		if !ok {
			t.Fatalf("archive entry %q missing", name)
		}
		if !bytes.Equal(beforeData, afterData) {
			t.Fatalf("archive entry %q changed", name)
		}
	}
}

func archiveContents(t *testing.T, data []byte) map[string][]byte {
	t.Helper()
	reader, err := zip.NewReader(bytes.NewReader(data), int64(len(data)))
	if err != nil {
		t.Fatalf("open DOCX: %v", err)
	}
	files := make(map[string][]byte, len(reader.File))
	for _, file := range reader.File {
		stream, err := file.Open()
		if err != nil {
			t.Fatalf("open %s: %v", file.Name, err)
		}
		contents, err := io.ReadAll(stream)
		stream.Close()
		if err != nil {
			t.Fatalf("read %s: %v", file.Name, err)
		}
		if _, exists := files[file.Name]; exists {
			t.Fatalf("duplicate archive entry %q", file.Name)
		}
		files[file.Name] = contents
	}
	return files
}
