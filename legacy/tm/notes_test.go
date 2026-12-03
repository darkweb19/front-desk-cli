package main

import (
	"archive/zip"
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/beevik/etree"
	"tm/internal/entries"
)

func TestNotesWorkflow(t *testing.T) {
	t.Run("with weather", func(t *testing.T) {
		testNotesWorkflow(t, func() (string, error) { return "Rain / -1.2 °C", nil }, "Rain / -1.2 °C (ECCC)")
	})
	t.Run("with weather unavailable", func(t *testing.T) {
		testNotesWorkflow(t, func() (string, error) { return "", errors.New("feed unavailable") }, "Weather unavailable")
	})
}

func testNotesWorkflow(t *testing.T, weather func() (string, error), expectedWeather string) {
	t.Helper()
	app := application{
		configDir: t.TempDir(), outputDir: t.TempDir(), template: templateData,
		now:     func() time.Time { return time.Date(2026, 1, 1, 4, 30, 0, 0, time.UTC) },
		stdout:  &bytes.Buffer{},
		weather: weather,
	}
	for _, args := range [][]string{{"Test activity"}, {"--note", "First <note> & handover"}, {"--note", "Second", "note\nNext line"}} {
		if err := app.run(args); err != nil {
			t.Fatal(err)
		}
	}
	notes, err := app.noteStore().Load()
	if err != nil || len(notes) != 2 || notes[0].Message != "First <note> & handover" || notes[1].Message != "Second note\nNext line" {
		t.Fatalf("persisted notes: %#v, %v", notes, err)
	}
	tasks := entries.Store{Path: filepath.Join(app.configDir, "tm", "tasks.json")}
	items, err := tasks.Load()
	if err != nil || len(items) != 1 || items[0].Message != "Test activity" {
		t.Fatalf("persisted activities: %#v, %v", items, err)
	}
	if err := app.run([]string{"--generate"}); err != nil {
		t.Fatal(err)
	}
	archive, err := zip.OpenReader(filepath.Join(app.outputDir, "202512312.docx"))
	if err != nil {
		t.Fatal(err)
	}
	defer archive.Close()
	foundDocument := false
	for _, file := range archive.File {
		stream, err := file.Open()
		if err != nil {
			t.Fatal(err)
		}
		data, err := io.ReadAll(stream)
		stream.Close()
		if err != nil {
			t.Fatal(err)
		}
		if file.Name != "word/document.xml" {
			continue
		}
		foundDocument = true
		document := etree.NewDocument()
		if err := document.ReadFromBytes(data); err != nil {
			t.Fatal(err)
		}
		var text strings.Builder
		for _, node := range document.FindElements("//w:t") {
			text.WriteString(node.Text())
		}
		for _, expected := range []string{"Test activity", "First <note> & handover", "Second note", "Next line", "Date: 31 December, 2025.", "2025-12-31", "Weather Condition: " + expectedWeather} {
			if !strings.Contains(text.String(), expected) {
				t.Errorf("report missing %q", expected)
			}
		}
	}
	if !foundDocument {
		t.Fatal("missing document.xml")
	}
	for _, store := range []entries.Store{tasks, app.noteStore()} {
		items, err := store.Load()
		if err != nil || len(items) != 0 {
			t.Fatalf("store not cleared: %#v, %v", items, err)
		}
	}
	files, err := os.ReadDir(app.outputDir)
	if err != nil || len(files) != 1 {
		t.Fatalf("unexpected output artifacts: %v, %v", files, err)
	}
}

func TestNotesSurviveGenerationFailure(t *testing.T) {
	for _, failure := range []string{"template", "output", "corrupt notes"} {
		t.Run(failure, func(t *testing.T) {
			app := application{configDir: t.TempDir(), outputDir: t.TempDir(), template: templateData, now: time.Now, stdout: &bytes.Buffer{}}
			if err := app.run([]string{"Test activity"}); err != nil {
				t.Fatal(err)
			}
			if err := app.run([]string{"--note", "Test handover"}); err != nil {
				t.Fatal(err)
			}
			switch failure {
			case "template":
				app.template = []byte("invalid")
			case "output":
				app.outputDir = filepath.Join(app.outputDir, "missing")
			case "corrupt notes":
				if err := os.WriteFile(app.noteStore().Path, []byte("invalid JSON"), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			paths := []string{app.noteStore().Path, filepath.Join(app.configDir, "tm", "tasks.json")}
			before := make([][]byte, len(paths))
			for i, path := range paths {
				var err error
				before[i], err = os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
			}
			if err := app.run([]string{"--generate"}); err == nil {
				t.Fatal("expected failure")
			}
			for i, path := range paths {
				after, err := os.ReadFile(path)
				if err != nil || !bytes.Equal(before[i], after) {
					t.Fatalf("saved data changed: %s, %v", path, err)
				}
			}
		})
	}
}

func TestNoteRejectsEmptyMessage(t *testing.T) {
	app := application{configDir: t.TempDir(), stdout: &bytes.Buffer{}}
	for _, args := range [][]string{{"--note"}, {"--note", " \n\t "}} {
		if err := app.run(args); err == nil {
			t.Fatal("expected empty note error")
		}
	}
	if _, err := os.Stat(app.noteStore().Path); !os.IsNotExist(err) {
		t.Fatalf("notes file created: %v", err)
	}
}
