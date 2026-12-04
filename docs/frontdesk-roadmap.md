# FrontDesk implementation roadmap

The Tauri desktop application and the native Rust CLI share a local core. The existing Go `tm` remains available during the transition. The core stores its data in SQLite, and LibreOffice remains a separately installed converter. The publish destination is an ordinary directory. Development continues on the cumulative `frontdesk/**` branches, with each phase building on the previous one.

| Phase | Deliverables | Exit checks |
| --- | --- | --- |
| 1. Compatibility and feasibility | Legacy path rules, a native capture and timeline slice shared with the CLI, isolated Word-to-PDF verification, and a no-overwrite file installation proof. | Verify the canonical template on all three operating systems, record renderer and filesystem findings, and exercise desktop keyboard, accessibility and platform integrations. |
| 2. Shift management | Full activity and handover editing, backdating, chronological timeline, legacy JSON import, templates and quick capture. | Verify durable edits, concurrent CLI and desktop access, safe migration, shift boundaries and DST behavior. |
| 3. Generation and publishing | Word template population, preview, PDF export, file selection and drop, incoming folder monitoring, bounded conversion, durable queue and Generate and Publish. | Test each interrupted stage, conflicting reports, unavailable destinations and archive retries. Verify zero unintended overwrites and no lost originals in the recovery tests. |
| 4. History and productivity | Search and filters, monthly tracker, expected shifts, desktop reminders and notifications, local backups and restore. | Test reconciliation against destination folders and restore into a clean profile. |
| 5. Distribution | Native releases for Windows, macOS and Linux, packaging and upgrade workflow. | Verify packages and LibreOffice smoke tests on each supported target before retiring the Go tools. |

## Compatibility baseline

- Accept `.doc` and `.docx` case-insensitively. Ignore Word lock files. A stem contains eight ASCII date digits and one ASCII shift-code digit.
- Route a report such as `202608152.docx` to `<root>/2026 Shift Reports/SHIFT REPORT - AUGUST 2026/202608152.pdf`. The configured root must exist. Create its year and month folders when needed.
- Archive incoming originals under `<archive>/YYYYMM/` after successful publication. Use a unique suffix for collisions. Keep skipped and failed sources available. For files selected outside the incoming folder, the proposed default is to archive a copy.
- Use `legacy/tm/internal/template/Templates.docx` as the canonical Word template shared by the Go CLI and Rust app. The supplied blank Publisher template is byte-identical. Preserve template structure, the 24-activity limit, the Toronto date and existing handover formatting.
- Use a separate LibreOffice profile per conversion and retain the legacy two-minute deadline as the starting default. The Go Publisher performs a PDF header and trailer check. Plan to parse the generated PDF and verify a nonempty page tree before publishing.

## Phase 1 scope

The initial capture slice records a new activity durably and lists activities for today's Toronto date and shift code 2. Full shift lifecycle, migration, handover, report revision history and queue recovery land in later phases. The CLI and desktop use a separate FrontDesk data location during the prototype.

Record each platform result explicitly. Verify Tauri and WebView prerequisites, native keyboard and screen-reader interactions, light and dark appearance, tray and shortcut support, and Windows, macOS and Linux installations of LibreOffice. Run the no-overwrite test on the actual publication filesystem before relying on the operation there.


## Phase 2 implementation

1. Migrate existing SQLite data atomically, preserve entry IDs, and persist a chosen report date and shift code.
2. Add shift-scoped activity editing, backdating, handover notes, and reusable templates. Cover Toronto DST transitions and overnight timestamps.
3. Preview and import legacy Go data through the CLI. Insert activities, handover notes, and the import receipt in one transaction.
4. Exercise the native Shift Log, Handover, Templates, and compact quick-capture window against the same database used by the CLI.

The initial quick-capture entry point is the desktop command-line flag. Recovery of unsent drafts, platform-wide shortcuts, and native accessibility checks across the target operating systems remain follow-up work.


## Phase 3 implementation

1. Build and validate a Word report from a consistent snapshot of the selected shift. Keep the Go template layout, date and activity formatting, and handover order.
2. Add a CLI content preview and separate Word and PDF exports. Run LibreOffice with an isolated profile and validate the output before installation.
3. Publish a generated report or selected source through the durable queue. Verify duplicate detection, interrupted installation, and archive-only retry without touching the selected original.
4. Expose the same preview, exports, publication jobs, and retry workflow in the desktop Reports window.
5. Extend intake to file pickers, batches, and the incoming-directory watcher. Test those paths and the supported filesystems on each target operating system before relying on unattended publishing.


## Phase 4 implementation

1. Make saved shifts searchable from the desktop and CLI by activity or handover text, date range, shift code, and recorded publication status.
2. Add a monthly calendar that checks expected shifts against the report directory, with separate states for missing reports and inaccessible folders.
3. Open known report artifacts from history and add recurring reminders, notifications, and local backup and restore.

## Phase 5 implementation

1. Build native Rust CLI and desktop packages for Linux x86-64 and ARM64, macOS Intel and Apple silicon, and Windows x86-64. Verify extracted binaries and reports before uploading checksummed Actions artifacts.
2. Verify desktop operation and LibreOffice on the Windows and macOS packages, and prepare signing, notarization, and third-party notices for public distribution.
3. Validate data migration and recovery during upgrades before replacing the Go tools.

See the [distribution guide](frontdesk-distribution.md) for supported targets and package verification.
