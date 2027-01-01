# FrontDesk development

Use the existing checkout with `rustup`, Node.js 22, and npm installed. The pinned toolchain in `rust-toolchain.toml` supplies Rust, rustfmt, and Clippy. On Debian or Ubuntu, install Tauri's WebKitGTK 4.1, GTK, librsvg, Ayatana app indicator, and build dependencies. Starting the window also requires a graphical desktop session.

Install and build the frontend before compiling the Rust workspace. Tauri runs its configured frontend hooks from `crates/frontdesk-desktop/frontend`.

```sh
cd crates/frontdesk-desktop/frontend
npm ci
npm test
npm run build
cd ../../..
```

The frontend tests use Node’s built-in test runner with TypeScript support (Node 22.6 or later). They check guard and preset matching without launching Tauri.

Run the Rust checks from the repository root.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace
```

## Capture a sample activity

Set `FRONTDESK_DATA_DIR` to a fresh absolute directory reserved for this test. Both frontends read the same database. The SQLite prototype uses a separate data location from the Go CLI.

```sh
cargo run --locked -p frontdesk-cli -- "Inspected the service entrance"
cargo run --locked -p frontdesk-cli -- --list
cd crates/frontdesk-desktop/frontend
npm run tauri -- dev
```

Check that the CLI activity appears in the desktop timeline. Enter `15:25` in the time field on the left and press **Tab**. Type a second activity in the description on the right. Use **Shift+Enter** to add a line, then **Enter** to save. Confirm the timeline shows one new entry at `15:25` with both lines. Check that the CLI lists both activities after restarting the desktop. Use Refresh to show new activities added by the CLI while the desktop is already open. FrontDesk follows today's Toronto date with shift code 2 by default. A manually selected report date and shift code stay selected across restarts and midnight.

## Manage a shift

Use the desktop Shift Log, Handover, and Templates views to add, edit, and delete records. Select the report date and one-digit shift code for an overnight shift or to revisit an earlier one. Use **Today** to follow the Toronto date again. Start a smaller capture window with:

```sh
cd crates/frontdesk-desktop/frontend
npm run tauri -- dev -- --quick-capture
```

In quick capture, narrow the window to 360 pixels. Check that the time and description stay side by side and **Add activity** remains visible below them. Leave the time blank, enter a description and save. Open the full log to verify the entry.

The CLI offers the same durable shift selection, activity, handover, and template storage. For example:

```sh
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
cargo run --locked -p frontdesk-cli -- --add-at 18:30 "Inspected the service entrance"
cargo run --locked -p frontdesk-cli -- --add-at 2026-08-16T00:15:00-04:00 "Completed overnight round"
cargo run --locked -p frontdesk-cli -- --note "Leave the spare keys at the desk"
cargo run --locked -p frontdesk-cli -- --list
```

Enter `HH:MM` for a Toronto clock time on the report date. Use an RFC 3339 timestamp with an explicit offset for an activity on the next calendar day or for a clock time that occurs twice when daylight saving ends. A nonexistent local time during the spring change is rejected. In the desktop, leave the time blank when editing an activity to keep its original timestamp. Run `frontdesk-cli --help` for the CLI editing and template commands.

## Import legacy Go data

Use the directory containing the Go CLI's `tasks.json`, `notes.json`, or both. On Windows the default is `%APPDATA%\tm`. On macOS use `~/Library/Application Support/tm`. On Linux use `$XDG_CONFIG_HOME/tm` or `~/.config/tm` when that variable is unset. Select the target shift, preview the counts, and then import:

```sh
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
cargo run --locked -p frontdesk-cli -- --preview-import /path/to/tm
cargo run --locked -p frontdesk-cli -- --import /path/to/tm
```

A successful import of a nonempty directory snapshot is recorded against its canonical source path. A repeat from that path leaves saved entries alone. FrontDesk reads the original files and retains their contents on disk. An invalid entry blocks the entire import. Leave the old CLI closed during migration so its files stay consistent. Phase 1 SQLite databases are upgraded automatically when opened.

## Set guard profiles for a shift

Use sample names and a temporary, absolute `FRONTDESK_DATA_DIR`. A profile owns reusable presets. Each saved shift keeps its own copy of the three names, the shift start and end times, and the export folder. `ReportSnapshot` resolves those values once. The desktop and CLI both call `preview_text`, and the document renderer shares the opening, closing and handoff wording with the text preview. The closing handoff follows the last logged activity. `FixedTimes` in `report.rs` works out the times of the fixed entries from the shift hours. They keep the template’s gaps, so a 07:00 to 15:00 shift prints 06:50, 07:15, 14:30 and 15:00.

1. In **Guard profiles**, create a profile, save a preset and cancel the shift review. The preset should remain available and the header should be unchanged. Create another profile without a preset and verify **Add preset** is available beside its name.
2. Search by parts of the profile and preset names in either order. Try a missing name, choose **Clear search**, then press **Escape**. Focus should return to **Guard profiles**.
3. Choose a preset and select **Save for this shift**. Check the date, shift code, on-duty name and **Preset applied** status. Confirm **Handover** names the next guard. Add a note and check the recipient and the shift hours in **Read text**, Word and PDF. Repeat with an overnight preset such as 23:00 to 07:00, and check that a time such as `3pm` is refused.
4. Open **On duty** in the header, change the next guard and save. Check that the previous preview is replaced before exporting. The note text should remain unchanged and its heading should identify the new recipient.
5. In **Manage presets**, edit the reusable handoff. Verify **Saved snapshot** in the directory and confirm the earlier shift still has its saved names and folder. Apply the revised preset to another shift and switch back to check isolation.
6. Start removing a preset and choose **Keep preset**. Focus should return to the remove button. Repeat in dark mode and in a short window at a larger text size.

The directory and shift review share the native dialog and theme tokens in `guard-details.css`. Controls use a 44 px minimum height. At a dialog width of 440 px the previous and next guard fields sit side by side, as do the start and end times. On smaller screens they stack. Keep the search field and shift actions reachable when testing long names and folders.

Run `cargo test --locked -p frontdesk-core --test guard_reports` to verify the exported documents after a preset change and database reopen.

## Generate and publish a report

In the desktop Shift Log, open the report date and shift code, then select **Reports**. The Reports window previews the saved activities and handover notes for that shift. Export Word or PDF to an existing folder. Select **Refresh** to include changes saved after you opened the report.

In the **Publish** tab, enter the daily reports root and archive folder in **Destinations**. Use **Current report → Generate & publish** for the selected shift or **Bulk Word** to pick or drag in existing `.docx` files. Each bulk file has its own status row, and a file that needs attention shows its reason and a **Retry** button. Review saved jobs in the **Jobs** tab and use **Retry** after correcting a failed job's error. The desktop and CLI share the same job history.

After changing the **Bulk Word** screen, publish enough files to fill the list. Confirm that the totals and buttons stay visible, only the list scrolls, and files that need attention come first. Drag a `.docx` file and another file type from the file manager. Confirm that the Word file is added and the other is reported as skipped.

The Rust CLI provides the same operations. Select the shift, preview its saved data, then export to an existing directory.

```sh
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
cargo run --locked -p frontdesk-cli -- --report-preview
cargo run --locked -p frontdesk-cli -- --generate /path/to/exports
cargo run --locked -p frontdesk-cli -- --generate-pdf /path/to/exports
```

Word export uses the tracked template, which has 24 blank activity rows. For each activity past the 24th, FrontDesk adds a row in memory and the report continues onto more pages. See [ADR-0001](adr/0001-reports-with-more-than-24-activities.md). Generation retains the saved shift. The preview includes saved activities, handover notes and the current Toronto observation when available. FrontDesk renders the populated template in-process for PDF preview and export. Publication uses LibreOffice. Set `FRONTDESK_SOFFICE` to the executable path to override discovery for publication.

To check a long report, add 60 sample activities to a temporary profile and export the PDF.

```sh
export FRONTDESK_DATA_DIR="$(mktemp -d)"
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
for minute in $(seq -w 0 59); do
  cargo run --locked -p frontdesk-cli -- --add-at "14:$minute" "Sample activity $minute"
done
cargo run --locked -p frontdesk-cli -- --generate-pdf "$FRONTDESK_DATA_DIR"
```

Open the PDF. All 60 activities should appear, followed by one closing handoff and signature, with no blank last page. Then remove the temporary directory and unset `FRONTDESK_DATA_DIR`.

Use an existing daily reports root and an archive path. The publisher creates the year and month folders under the reports root. It publishes validated PDFs and archives Word copies without replacing existing files.

```sh
cargo run --locked -p frontdesk-cli -- --generate-and-publish /path/to/daily /path/to/archive
cargo run --locked -p frontdesk-cli -- --publish-word /path/to/202608153.docx /path/to/daily /path/to/archive
cargo run --locked -p frontdesk-cli -- --publish-batch /path/to/daily /path/to/archive /path/to/202612032.docx /path/to/202701012.docx
```

Each command prints a job ID before converting. A manually selected original stays in place. The database keeps the job state and private render artifacts so a retry can resume from the recorded stage. Resolve the reported filesystem or conversion error, then resume the job by ID.

```sh
cargo run --locked -p frontdesk-cli -- --publication-jobs
cargo run --locked -p frontdesk-cli -- --retry-publication 1
```

A published job with a pending archive retries only the archive. An existing destination blocks duplicate publication. Bulk publication stages Word inputs in the local queue and uses bounded parallel workers with separate LibreOffice profiles. Each file has an independent result and retry state.

## Search shift history

Open **History** from the Shift Log header. Enter text from an activity or handover note, or narrow results by date range, shift code, and publication status. Date endpoints are inclusive. Select a result to read its chronological activities, handover notes, and publication jobs. History keeps the active shift selected in the main window.

The details card at the top of the pane shows Guard, Relieved, Relieved by, Shift time, Weather, and Address. A shift logged in FrontDesk and an imported report show the same card. Each value comes from these sources:

- Guards and shift times come only from the details saved for that shift, never from the template's default names or hours. A value that was never set shows **Not set**.
- Weather comes from the published Word copy of the shift, then from the observation saved when a report was made while the shift was current, then shows **Not recorded**. An unpublished shift whose reports were all made later, or before FrontDesk saved the weather, shows **Not recorded**.
- The address comes from the Word template or the imported report.

History opens on the current week, from Monday through Sunday in the America/Toronto calendar, and lists that week's shifts grouped by day, newest day first. The buttons above the list open this week, last week, 2 weeks ago, or 3 weeks ago. The arrows beside them move one week at a time and continue past those four weeks while older shifts exist. **Choose week** opens a calendar that lists the weeks of a month with the number of shifts in each; choose a row to open that week. Opening a week imports the reports of its empty shifts and selects its newest shift with records, so they show without a click. History never opens an empty shift by itself. In a narrow window, where one pane shows at a time, the list appears first and no shift is selected. Returning to History reloads the open week and reads recent imported reports again. So does switching back to the FrontDesk window while History is open, at most once every 30 seconds. **Search & filters** searches all weeks and shows paged results in place of the week list. **Clear search** returns to the open week.

The core decides which shifts a date always has: 1, 2, and 3 from Monday to Friday, and 4 and 5 on Saturday and Sunday. Each day of the open week up to today lists them, whether or not anything is stored. A shift with nothing stored shows **No report yet** today and **No report found** on earlier days, or **Report can't be read** when its file cannot be opened. A shift with any other number shows when it has records. Days after today get no empty rows, though records dated ahead still show. The week's shift total, the calendar, and search count only shifts with stored records.

Shifts dated in a future week can be opened with the later arrow or in the calendar. A future week without shifts cannot be opened.

The CLI can search and open the same stored history. It has no week option; use `--history` with `--from` and `--through` to search a range.

```sh
cargo run --locked -p frontdesk-cli -- --history "service entrance" --from 2026-08-01 --through 2026-08-31 --code 2
cargo run --locked -p frontdesk-cli -- --history --publication published
cargo run --locked -p frontdesk-cli -- --history-shift 2026-08-15 2
```

**Pending** includes jobs whose PDF has yet to be installed. **Published** includes reports waiting for their Word archive. Job details show which stage each report reached. A shift with jobs in both groups appears under both filters. **No jobs** shows saved shifts without any publication jobs. History reads the local database. The monthly tracker will also check the destination folders.

### Bring an existing Word or PDF into History

For a report that History did not find by itself, such as one kept in another folder, open **History → Find local report** and enter a filename such as `202612093.docx` or `202612093.pdf`. Enter `202612093` to check for both formats. FrontDesk searches subfolders of the operating system’s Desktop, Documents, and Downloads folders. Select **Choose folder** to search another location, such as a local archive.

Choose the correct path when multiple copies match. **Import selected report** reads the chosen file, assigns the text to the date and shift code in its filename, then opens the week of that shift in History and selects the shift. History search includes imported filenames and text. Identical extracted text from the same report filename is imported once. Changed text can appear as a separate imported report. FrontDesk backups include the imported text.

PDFs need an embedded text layer. For scanned files, run OCR in your PDF application before importing. Imports are limited to 16 MiB per file and 20 documents per shift. Use **Reports → Publish → Bulk Word** when you want to publish existing Word files.

### Import a shift's report automatically

Opening a week in History imports the report of each of its listed shifts that has no saved activities, notes, or imported reports, published or not. Selecting such a shift does the same for it alone. No dialog or filename is needed. The lookup order is:

1. Files recorded by the shift's publication jobs, newest job first: the publication queue's Word copy, then the archived Word file, then the published PDF.
2. Only if none of those can be read, a search for `YYYYMMDDN.docx` or `YYYYMMDDN.pdf` in the shift's saved Word folder, then Desktop, Documents, and Downloads, then the Word folder of every guard preset, with their subfolders. A Word file is preferred over a PDF, and the most recently modified copy is used.

One walk of these folders serves all the shifts of the week. It stops at 32 folders, 12 levels of subfolders, 50,000 entries, and 100 copies of one report, and marks a search cut short as partial.

A report is often imported while it is still being written. For seven days after a shift's date, opening its week reads the newest import of the shift again, as long as the shift has no saved activities or notes:

- New text in the same file replaces the stored text, including for a report you imported yourself. Spacing alone does not count.
- A file that cannot be read leaves the stored text as it is. Word can leave a file empty or missing for a moment while saving.
- If the file is gone and FrontDesk imported it by itself, or an earlier version imported it without noting its file, FrontDesk looks for a file of the same name in the places above. Different text is added as a newer import, and the earlier one is kept.
- If the file is gone and you imported it yourself, its text stays.

Anything typed in FrontDesk wins over a report: a shift with saved activities or notes is never looked up or read again. Source files are never changed.

The report text is split into timed activities and handover notes, plus guard, relieved, relieved by, shift times, weather, and address. The split is shown in the same format as a shift logged in FrontDesk. The original text stays under **Original text of** the file name. PDF reports are shown as plain text, because their line breaks do not show where an activity starts. So are Word reports that do not follow the shift report layout.

The split records are derived from the stored text each time and are read-only. They never become activities or notes of the shift, and they never preview, export, or publish a report. Lookup, reading, and splitting stay in `frontdesk-core`.

If a selected shift's report is not found, or its file cannot be read, the pane says so and offers **Look again** and **Find it manually**. The second opens the Find local report dialog. A selected shift's search that found nothing is not repeated until the app restarts or **Look again** is chosen. Only shifts listed in History are looked up. Importing the same file again when only its spacing differs counts as already imported.

Each import remembers the file it was read from and whether FrontDesk imported it by itself. A restore replaces the reports FrontDesk imported by itself while their files are still there. Any other imported report counts as a record, so the installation is not empty. Backups keep the file paths, and a restore on another kind of operating system drops them.

The CLI's `--history-shift` prints an imported report's activities and notes when the shift has none of its own. The CLI does not look for or import files.

Check this by hand with an isolated data folder. Use a sample made from the template, not a real report, and name it for shift 1 of a weekday in the past week, such as `YYYYMMDD1.docx`. The app also searches your own Desktop, Documents, and Downloads, so reports there are imported into the temporary database too.

```sh
export FRONTDESK_DATA_DIR="$(mktemp -d)"
export WORD_DIR="$(mktemp -d)"
cp /path/to/sample-report.docx "$WORD_DIR/YYYYMMDD1.docx"
echo "$WORD_DIR"
```

Open the desktop app with the same `FRONTDESK_DATA_DIR`. In **Guard profiles**, create a sample profile and save a preset whose Word folder is the one just printed. Open **History** and check these cases:

1. The week of that date lists shifts 1, 2, and 3 for each weekday through today, shifts 4 and 5 for each weekend day through today, and nothing for later days.
2. The sample's row shows its counts without being clicked. Select it and check its activities, notes, and **Original text of** section.
3. Change an activity in the sample in Word and save it. Open another section and return to History. The new text should show, still as one imported report.

Then check the CLI.

```sh
cargo run --locked -p frontdesk-cli -- --history-shift YYYY-MM-DD 1
```

The CLI should print the imported activities and notes. Then remove both temporary folders and unset the variables.

```sh
rm -rf "$FRONTDESK_DATA_DIR" "$WORD_DIR"
unset FRONTDESK_DATA_DIR WORD_DIR
```

### Check browsing History by week

Use an isolated data folder and create shifts with the CLI. Two shifts fall in the week that crosses the new year, and one shift falls in the following week. Replace `YYYY-MM-DD` with a date in the week after the current one.

```sh
export FRONTDESK_DATA_DIR="$(mktemp -d)"
cargo run --locked -p frontdesk-cli -- --shift 2025-12-31 2
cargo run --locked -p frontdesk-cli -- --add-at 09:00 "Sample round"
cargo run --locked -p frontdesk-cli -- --shift 2026-01-02 2
cargo run --locked -p frontdesk-cli -- --add-at 09:00 "Sample round"
cargo run --locked -p frontdesk-cli -- --shift YYYY-MM-DD 2
cargo run --locked -p frontdesk-cli -- --add-at 09:00 "Sample round"
```

Open the desktop app with the same `FRONTDESK_DATA_DIR`. Open **History** and check that it opens on the current week. Then check these cases:

1. Choose the week of 2025-12-29 with **Choose week**. Each day should list its regular shifts, newest day first, and the two shifts with records should stand under 2026-01-02 and 2025-12-31. The 2026-01-02 shift should be selected.
2. Choose the week of 2025-12-22, which has no records. It should list only empty regular shifts, count no shifts, and select none.
3. Open the week in which the third shift falls with the later arrow or **Choose week**. It should show that shift and select it. Then check that the week after it, which has no shifts, cannot be opened.
4. Open the calendar for the month of the 2025-12-31 shift. Its row for the week of 2025-12-29 should show two shifts.
5. Select **Search & filters**, search for "Sample round", and check that results from more than one week appear. Select **Clear search** and check that the open week returns.
6. Open another section of the desktop app and return to History. The open week should reload.
7. Narrow the window to a narrow width. The list should show first, and no shift should be selected.
8. Open a week with the keyboard and check that focus stays on the control you used.

Then remove the temporary folder and unset the variable.

```sh
rm -rf "$FRONTDESK_DATA_DIR"
unset FRONTDESK_DATA_DIR
```

## Build the legacy Go CLI

The older `tm` command is maintained in the standalone `legacy/tm` Go module. Its entry point is under `cmd/tm`, with persistence, report, weather, updater, and shared template packages under `internal`. The Word template at `legacy/tm/internal/template/Templates.docx` is the single source embedded by both the Go CLI and the Rust app.

Run the Go checks from the module directory:

```sh
cd legacy/tm
gofmt -w $(rg --files -g '*.go')
go test ./...
go vet ./...
go build ./...
```

For manual generation, set `XDG_CONFIG_HOME` to an isolated temporary directory and run `tm` from a separate temporary output directory. The CLI keeps its existing JSON files in the selected user configuration directory.

## Check the Word template

Install LibreOffice and Poppler's `pdfinfo`. Use `pdftotext` to verify text when testing a populated report. The probe copies the input into a disposable workspace and uses a separate LibreOffice profile.

```sh
python3 scripts/check-report-render.py
python3 scripts/check-report-render.py --input /path/to/sample.docx \
  --expect-text "Inspected the service entrance" \
  --expect-text "Leave the spare keys at the desk"
```

Use `--soffice` to supply the executable if it is outside PATH. The blank template and an isolated Go-generated sample both rendered as two Letter pages in the Linux cloud environment. Both sample strings appeared in the populated PDF. That check covers output structure and content. Exact visual parity and Windows and macOS rendering remain Phase 1 exit checks.

## Publishing filesystem proof

The Rust tests exercise legacy folder creation, a missing configured root, and simultaneous attempts to install the same destination name. The installer stages a complete file on the destination volume and persists it without replacing an existing name. Test real destination filesystems before deployment. The publication queue validates PDFs and snapshots the Word original before conversion. Its archive copy can use a different volume.

To build native installers and verified portable packages, see the [distribution guide](frontdesk-distribution.md).
