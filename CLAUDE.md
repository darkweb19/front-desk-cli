# front-desk-cli

## Project overview

`tm` is a small Go CLI in the standalone `legacy/tm` module. It records timestamped front-desk shift activities and generates a Word shift report from the shared DOCX template.

## Folder structure and key files

- `legacy/tm/cmd/tm/`: executable entry point, CLI argument handling and application orchestration.
- `legacy/tm/internal/entries/`: persisted activity model and JSON storage.
- `legacy/tm/internal/report/`: DOCX archive and XML report generation.
- `legacy/tm/internal/template/Templates.docx`: shared runtime report template, also embedded by Rust.
- `legacy/tm/internal/updater/`: CLI update support.
- `install.sh` and `install.ps1`: installation scripts.
- `*_test.go`: unit and integration-style tests.

## Component patterns

- Keep `main` limited to argument handling and orchestration.
- Keep persistence logic in `internal/entries` with explicit error returns.
- Keep DOCX generation and XML mutation in `internal/report`.
- Preserve persisted JSON field names `Time` and `Message`.
- Store entries in the OS user configuration directory at `tm/tasks.json`.
- Use `America/Toronto` for activity timestamps and report dates.

## Build and deployment

- Run formatting and verification commands from `legacy/tm`: `gofmt -w (Get-ChildItem -Recurse -Filter *.go).FullName`, `go test ./...`, `go vet ./...`, and `go build ./...`.
- Install locally with `install.sh` on Unix-like systems or `install.ps1` on Windows.
- Reports are written to the current working directory as `YYYYMMDD2.docx`.

## Project rules

- Preserve the workflows `tm "activity description"`, `tm --generate`, and `tm --delete [HH:MM]`.
- `tm --delete HH:MM` removes the most recently added matching Toronto-time entry; `tm --delete` removes the last added entry.
- Clear saved activities only after report generation succeeds.
- Use only the Go standard library unless the existing `github.com/beevik/etree` dependency is needed for DOCX XML handling.
- Do not change `go.mod` or `go.sum` without explicit approval.
- Validate entry counts and the fragile template table/XML structure before mutation.
- Preserve all DOCX archive entries except the intentionally updated `word/document.xml`.
- Close file handles before replacing files on Windows and clean temporary files after failures.
- Never let tests access the developer's real task file.
- Do not commit reports, binaries, caches, temporary DOCX files, or secrets.
- Preserve unrelated worktree changes.
