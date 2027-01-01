# AGENTS.md

## Repository map

- `crates/frontdesk-core` is the shared Rust authority for shifts, timestamps, SQLite storage, drafts, guard profiles, legacy-data import, reports, publication, history, imported report text, and backups. The schema and its migrations live in `crates/frontdesk-core/src/schema.rs`.
- `crates/frontdesk-cli` is the Rust command-line frontend.
- `crates/frontdesk-desktop` is the Tauri 2 host. Rust IPC commands live in `crates/frontdesk-desktop/src/commands/`. The retained report session lives in `crates/frontdesk-desktop/src/reports_session.rs`. The updater lives in `crates/frontdesk-desktop/src/updates/`. The React and TypeScript UI lives in `crates/frontdesk-desktop/frontend/`.
- `legacy/tm` is the standalone Go module for the legacy `tm` CLI. Its JSON store and tag-based GitHub Releases are distinct from the Rust app and package workflow. The shared report template is `legacy/tm/internal/template/Templates.docx`.
- `scripts` holds the packager, the release publisher, their tests, and the report render check.
- `docs/frontdesk-development.md` covers setup and manual checks. `docs/frontdesk-distribution.md` covers packages and releases. `docs/adr/` records design decisions. Update the matching guide when behavior changes.

## FrontDesk behavior and data invariants

- Keep business rules and persistence in `frontdesk-core`. Treat the React UI as presentation and command transport. Do not access SQLite or duplicate report, import, publication, or history rules in TypeScript.
- Keep scrolling within the Activity timeline list. Leave its heading and capture controls outside the scroll area, and preserve keyboard access to the list and row actions.
- Keep each bulk Word report's status on its own row. Leave the totals and actions outside the scroll area, and never show results in a separate list.
- Every desktop activity, note, and template mutation carries the `ShiftKey` from the displayed view. Do not resolve the active shift again after an async UI boundary. A CLI selection change or date rollover must not move a pending edit or save to another shift.
- Unfinished desktop text is stored as a draft for its shift. Commit a saved entry and clear its draft in one transaction with `with_shift_draft`. Flush pending draft writes before changing shifts or closing the window. Drafts never appear in reports.
- A selected shift persists across restarts. `follow_today` clears that selection and uses the current America/Toronto date with default shift code 2. Keep date and code validation in the core.
- Preserve user data on failures. Never retry a mutation that has already committed just because its follow-up view refresh failed. Return a committed result with a warning so the UI clears its saved draft and asks for a reload.
- Report actions use the snapshot produced by the latest successful preview refresh. A refresh failure must make an older snapshot unavailable for export or publication. If saved activities, notes, or guard details changed since the preview, reject the action and require a refresh.
- PDF export writes the same bytes that the preview shows. Preview and PDF export use the built-in renderer. Only publication uses LibreOffice, and `FRONTDESK_SOFFICE` overrides its location.
- The Windows installer hook `crates/frontdesk-desktop/windows/hooks.nsh` and the `.deb` recommends entry offer to install LibreOffice for publication. Declining or failing that offer must never fail the FrontDesk install.
- On macOS the app offers the install itself through `crates/frontdesk-desktop/src/office_setup.rs`. It pins the same LibreOffice release and checksums as the "Install LibreOffice on macOS" step in `.github/workflows/frontdesk-packages.yml`; update both together. Never replace an existing `LibreOffice.app`.
- A saved shift keeps its own copy of the guard names, shift start and end times, and Word folder. Editing or removing a preset must not change saved shifts.
- Keep SQLite and file I/O, LibreOffice conversion, report export, and publication on Rust blocking workers. Do not block the webview event loop with these operations.
- Keep SQLite schema changes migratable. Raise `CURRENT_VERSION` in `schema.rs` and add a migration step from every earlier version. When you add a table, also add it to `TABLES` and to the empty-installation check in `backup.rs`. `selected_shift` and `shift_weather` are the exceptions: they mean nothing without other records, so a restore clears them instead. Imported reports that FrontDesk imported by itself and whose file is still there are the other exception, because opening History makes them and they can be imported again. Any other imported report means the installation is not empty.
- Restore a backup only into an empty installation. Never overwrite existing records or modify the backup file.
- Desktop and Rust CLI share the same per-user database and publication queue. `FRONTDESK_DATA_DIR`, when set, must be an absolute directory and is intended for isolated runs.
- Legacy Go JSON import is opt-in. Preview before importing, leave source files intact, and preserve the canonical-source idempotency check.
- Finding, importing, reading, and splitting a local Word or PDF report for a History shift stays in `frontdesk-core`. An import only adds searchable text and read-only split records to History, or brings that text up to date with its file. Leave every source file intact. Imported text and its split records never generate a report, preview, export, or publication, and never become activities or notes of the shift.
- FrontDesk imports without a click only for a shift with no saved activities, notes, or imported report, when its week is opened or the shift is selected. Saved activities and notes always win: never look up, read again, or change a report for a shift that has them, and check again inside the import transaction. Do not hold a write transaction while searching folders or reading files.
- Only the newest import of a shift without saved records, dated within the last seven days, is read again. New text in its own file replaces it, and a file that cannot be read leaves it alone. If the file is gone and the import was automatic, or no file was recorded, only a file of the same name may add a newer import. Never delete or overwrite an older import, and leave a report the user chose when its file is gone.
- History never presents the template's default guard names or hours as a shift's own, and never shows current weather for a shift that is not current. A shift's weather is saved only when a report is made while the shift is current, and failing to save it never fails the report.
- Keep History week rules in `frontdesk-core`. The core decides what a week is (Monday to Sunday, using the America/Toronto date), which weeks can be opened, which shifts every date has (1, 2, and 3 from Monday to Friday, 4 and 5 on Saturday and Sunday), and the shift counts. A week lists those shifts through today, with zero counts when nothing is stored. Counts and search include only stored records, and History never opens an empty shift by itself. The React UI only formats those results. Never split a week into pages. Opening a week must not move keyboard focus.
- Do not replace published files. Preserve publication job stages and retry behavior so recovery resumes from the recorded stage.
- Keep shift dates and user-entered clock times in `America/Toronto`. Require an explicit-offset RFC 3339 timestamp for overnight dates or ambiguous daylight-saving times. Reject nonexistent local times.
- Preserve the Word template contract. `Templates.docx` keeps 24 blank activity rows, and the Rust renderer adds a row in memory for each activity past the 24th. Row expansion must not change a report with 24 or fewer activities. The closing handoff follows the last activity row. The Go `tm` CLI keeps its 24-activity limit. Validate the template and generated documents before installation, retain existing files on errors, and clean temporary output after failures.
- Use current Toronto weather in generated reports. Keep preview and exported observations consistent and preserve offline export with the “Weather unavailable” fallback.
- Keep Tauri permissions local and minimal. The desktop uses native dialogs and the log plugin. Do not add shell, broad filesystem, or remote-access permissions without an explicit requirement.
- Keep production Windows builds on the GUI subsystem with no console window. Preserve captured `--help` and `--version` output for package checks.
- Do not log or fixture real personal, client, or site data. Keep user-facing errors actionable without logging activity, note, or template text.

## Rust and frontend toolchain

- Use the pinned Rust toolchain from `rust-toolchain.toml` (currently Rust 1.96.0 with rustfmt and Clippy), Node.js 22, and npm. The package script also requires Python 3.12 or newer.
- From `crates/frontdesk-desktop/frontend`, install and build the UI before the Rust checks.

  ```sh
  npm ci
  npm test
  npm run build
  ```

- `npm test` covers guard and preset matching and the bulk Word report list. CI does not run it, so run it locally after frontend changes.
- Do not commit `node_modules`, frontend build output, generated Tauri schemas, binaries, reports, or package archives. `target/dist` is the ignored destination for package artifacts created by `scripts/package-frontdesk.py`.
- From the repository root, format, lint, test, and build the Rust workspace after the frontend build.

  ```sh
  cargo fmt --all --check
  cargo clippy --locked --workspace --all-targets -- -D warnings
  cargo test --locked --workspace
  cargo build --locked --workspace
  ```

- After changing the package or release scripts, run their tests from the repository root.

  ```sh
  python3 -m unittest discover -s scripts -p 'test_*frontdesk*.py'
  ```

- To check the Word template in LibreOffice, run `python3 scripts/check-report-render.py`. It also needs Poppler.
- Tauri development and native package builds run the configured frontend hooks from `crates/frontdesk-desktop/frontend`.
- `frontdesk-rust.yml` verifies Rust and frontend builds on Linux, Windows, and the same Apple silicon runner image used for packaging. Check the run attempt and failed step before changing the workflow. A runner cancellation before job setup has no test result. `frontdesk-runner-retry.yml` retries a failed `main` push up to three times when the only failed jobs are Mac jobs that GitHub never assigned a runner.
- For a local package check, use a supported native target and `python3 scripts/package-frontdesk.py --check-pdf` from the repository root. The package script expects the target to match the host. PDF and publication checks require LibreOffice. Linux and Windows also use Poppler `pdftotext`, while macOS uses Swift/PDFKit. Linux packaging needs Tauri's GTK/WebKitGTK 4.1 and related development libraries. Windows packaging needs MSVC tools. macOS packaging needs Xcode command-line tools.

## FrontDesk releases

- Keep the Rust workspace, desktop crate, Tauri, and frontend versions and lockfiles in sync.
- Run `frontdesk-packages.yml` on the release commit from `main`. It builds on native runners for Linux x86-64 and ARM64, macOS Intel and Apple silicon, and Windows x86-64.
- Package-affecting pushes to `main` publish `desktop-main-<sha>` from `frontdesk-publish.yml` after Rust and package verification both pass, in either order. The release description is built from the commit subjects since the previous build, so write `feat`, `fix`, and `perf` subjects in words an app user would understand. Each release title gets the next `FrontDesk v<number>`, separate from the package version in the source. The newest verified main commit build is GitHub Latest and is the release the desktop updater checks. Keep the package push paths limited to files that change the app or its installers, and covered by the Rust push paths. Dispatch `frontdesk-packages.yml` by hand to test a change to that workflow.
- Enable `publish_release` on the workflow dispatch to publish a stable version. The job verifies the SHA-256 files from all five builds and attaches the installers and portable archives to a `frontdesk-v<version>` GitHub release for the built commit.
- Keep the original, checksum-verified `tm` files on each published commit release for legacy clients using the Latest endpoint. Configure their source with `FRONTDESK_LEGACY_TM_TAG` or the manual `legacy_tm_tag` override. Preserve separately versioned FrontDesk and Go tags.

## Local data and test isolation

- Rust unit and integration tests must use temporary directories. Tests must not read, replace, or clear the developer's normal FrontDesk or legacy `tm` data.
- For manual CLI and desktop testing, set `FRONTDESK_DATA_DIR` to a fresh absolute temporary directory before starting either frontend. They share the SQLite database when they use the same directory. Do not run destructive commands such as `--clear` against the default profile.
- Keep generated reports and test databases outside the repository. The packager writes package artifacts to the ignored `target/dist` directory. Keep other manual smoke-test output outside the checkout. Remove temporary directories after checks complete.

## Legacy Go CLI rules

Apply this section only when editing Go source, `go.mod`, `go.sum`, Go installers, or the legacy Go release workflow.

### Required compatibility

- Keep `tm "activity description"` appending an entry and `tm --generate` clearing saved activities and notes only after a successful report generation. `tm --clear` clears activities and keeps notes.
- Keep legacy activities in the OS user configuration directory at `tm/tasks.json` and handover notes at `tm/notes.json`. Preserve persisted JSON field names `Time` and `Message`.
- Keep legacy timestamps and report dates in `America/Toronto`. Write reports in the current working directory using `YYYYMMDD2.docx` unless a task explicitly changes it.
- Preserve the fixed content and formatting in `legacy/tm/internal/template/Templates.docx` when inserting activities. Notes remain separate from activities according to the existing CLI behavior.

### Go engineering rules

- Use the Go standard library unless the existing `github.com/beevik/etree` dependency is needed for DOCX XML handling. Do not add frameworks or third-party packages without explicit approval.
- Do not change `go.mod` or `go.sum` unless explicitly requested. Keep `main` focused on argument handling and orchestration. Separate persistence and DOCX generation.
- Keep CLI output concise and actionable. Never print or inspect secrets or `.env` contents.
- Preserve user data on failures. Do not clear `tasks.json` or `notes.json` until report generation succeeds. Clean temporary output after errors.
- Treat the shared template's table order, row indexes, and XML structure as a runtime contract. Validate entry counts and template structure before replacing output. Preserve every DOCX archive entry except the intentionally updated `word/document.xml`. Close handles before replacement on Windows.
- Avoid embedding personal, client, or site data in source code or fixtures.

### Go verification

Use the Go version in `legacy/tm/go.mod`. Run the Go checks from `legacy/tm` before committing Go changes.

```sh
gofmt -w .
go test ./...
go vet ./...
go build ./...
```

For report-generation changes, also use an isolated temporary user configuration directory and verify persistence, report contents and date, success-only clearing, and cleanup. Tests must never read, overwrite, or clear a developer's real task file.

## Git hygiene

- Preserve unrelated worktree changes and respect file ownership when other agents are editing the same checkout.
- Use small conventional commits. Do not commit generated reports, binaries, caches, temporary DOCX files, build output, or secrets.
