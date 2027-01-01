# FrontDesk — Shift Log

FrontDesk is a desktop app for keeping a shift log, writing handover notes, and preparing reports. It saves your work on your computer. This repo also includes `tm`, the older command-line tool.

![FrontDesk Activity Log with time to the left of the description, the applied guard preset, and five sample entries](docs/images/frontdesk-activity-log.png)

## Download and install FrontDesk

Get the installer for your computer from the [latest FrontDesk release](https://github.com/darkweb19/front-desk-cli/releases/latest). GitHub marks the newest build that passed all checks as **Latest**.

Published builds have a `desktop-main-<commit>` tag and a numbered title, such as `FrontDesk v0.2.16`, on the [releases page](https://github.com/darkweb19/front-desk-cli/releases). The number in the title goes up with each published build. Package filenames use the version set in the source. To use FrontDesk without installing it, download and extract the portable archive from the matching [package build](https://github.com/darkweb19/front-desk-cli/actions/workflows/frontdesk-packages.yml).

| Operating system | Architecture | Actions artifact | Native installer | Portable archive |
| --- | --- | --- | --- | --- |
| Linux | x86-64 | `frontdesk-x86_64-unknown-linux-gnu` | `frontdesk-x86_64-unknown-linux-gnu.deb` | `frontdesk-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux | ARM64 | `frontdesk-aarch64-unknown-linux-gnu` | `frontdesk-aarch64-unknown-linux-gnu.deb` | `frontdesk-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| macOS | Intel | `frontdesk-x86_64-apple-darwin` | `frontdesk-x86_64-apple-darwin.dmg` | `frontdesk-<version>-x86_64-apple-darwin.zip` |
| macOS | Apple silicon | `frontdesk-aarch64-apple-darwin` | `frontdesk-aarch64-apple-darwin.dmg` | `frontdesk-<version>-aarch64-apple-darwin.zip` |
| Windows | x86-64 | `frontdesk-x86_64-pc-windows-msvc` | `frontdesk-x86_64-pc-windows-msvc-setup.exe` | `frontdesk-<version>-x86_64-pc-windows-msvc.zip` |

Each installer and portable archive has its own `.sha256` file. Portable archives include the package version in their names.

Run the checksum command from the folder containing the downloaded package and checksum file.

```sh
# Linux x86-64
sha256sum -c frontdesk-x86_64-unknown-linux-gnu.deb.sha256

# macOS Apple silicon
shasum -a 256 -c frontdesk-aarch64-apple-darwin.dmg.sha256
```

For other architectures, replace the filename with the matching installer from the table. On Windows x86-64, compare the hash with the first value in the matching checksum file.

```powershell
$package = ".\frontdesk-x86_64-pc-windows-msvc-setup.exe"
$expected = (Get-Content -LiteralPath "$package.sha256").Split()[0]
$actual = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actual -ne $expected) { throw "SHA-256 mismatch" }
```

Install and launch FrontDesk using the steps for your operating system.

- **Debian-based Linux x86-64.** Run `sudo apt install ./frontdesk-x86_64-unknown-linux-gnu.deb`. The app is added to the application menu.
- **macOS Apple silicon.** Open `frontdesk-aarch64-apple-darwin.dmg` and drag `FrontDesk.app` into Applications, then open it from there.
- **Windows x86-64.** Run `.\frontdesk-x86_64-pc-windows-msvc-setup.exe` in PowerShell, then open FrontDesk from Start.

Use the matching filenames from the table for Linux ARM64 and macOS Intel. The installers are unsigned.

Apple hasn’t notarized FrontDesk, so macOS may block it the first time you open it. If that happens, go to **System Settings → Privacy & Security** and click **Open Anyway**. You can also run this in Terminal after moving the app to Applications.

```sh
xattr -dr com.apple.quarantine /Applications/FrontDesk.app
```

See the [distribution guide](docs/frontdesk-distribution.md) for upgrades and instructions to build an installer locally.

Portable packages contain the desktop app and the `frontdesk-cli` Rust command-line tool. Linux uses a `.tar.gz`. macOS and Windows use `.zip`. The macOS archive includes the actual `FrontDesk.app` bundle. Run `./frontdesk-cli --help` on Linux and macOS or `.\frontdesk-cli.exe --help` in PowerShell on Windows.

PDF preview and export are built into FrontDesk. Publishing reports needs LibreOffice Writer. The Windows and Linux installers and the macOS app handle it as follows:

- **Windows setup:** if LibreOffice is missing, setup asks whether to download and install it with winget. Windows may ask for administrator approval. If you say No, FrontDesk still installs and setup won’t ask again. If the install fails, setup offers to open the LibreOffice download page.
- **Linux `.deb`:** `sudo apt install ./<file>.deb` installs LibreOffice Writer by default. Add `--no-install-recommends` to skip it.
- **macOS:** the first time you open FrontDesk without LibreOffice, choose **Install LibreOffice**. It downloads about 300 MB, checks the download, and adds LibreOffice to Applications without replacing a copy you already have. You can keep logging, but leave FrontDesk open until it finishes. If you choose **Not now**, the same button is in **Reports → Publish**.
- **Windows and Linux portable packages:** install [LibreOffice](https://www.libreoffice.org/download/) yourself.

## Update an installed copy

Open **About FrontDesk → Check for updates**. FrontDesk compares its installed build revision with the published build at GitHub Latest, so it can find updates that share a version number. Save or clear your drafts, choose **Download and open installer**, and follow your operating system’s prompts. Reopen FrontDesk from the application menu after installation. Your shift records stay in the application-data folder.

If your installed updater checks the tip of `main`, download the current installer manually from GitHub Latest once to switch to the new update channel. Portable users can run the native installer to switch to an installed copy, or replace their portable package from the matching Actions run. [FrontDesk releases](https://github.com/darkweb19/front-desk-cli/releases)

## Back up your shift records

Before uninstalling FrontDesk, open **Backup → Export backup** and save the file somewhere you can find again. It includes your activities, handover notes, unfinished drafts, templates, guard profiles and presets, shift details, imported report text, and publication queue. Keep any Word and PDF reports you’ve already saved or published separately.

After reinstalling, open **Backup → Choose backup to restore**, select the file, and click **Restore backup**. Restore requires an empty FrontDesk installation, so it can’t overwrite work you’ve already saved. Reports that History imported by itself don’t count while their files are still there, because they can be imported again. Reports you imported yourself do count. A backup that contains publication jobs must be restored on the same kind of operating system, such as Windows to Windows. Keep the backup somewhere private.

From the command line, use `frontdesk-cli --export-backup FrontDesk.frontdesk-backup` or `frontdesk-cli --restore-backup FrontDesk.frontdesk-backup`.

## Use the desktop app

The first full desktop launch opens the Activity Log for today's date in the America/Toronto timezone, with shift code `2`. Use **Change shift** to open another report date and a one-digit shift code from `0` to `9`. A manually selected shift persists across later restarts and midnight. Choose **Today** in the same dialog to resume following the current Toronto date. A saved or edited activity remains bound to the shift shown when you started the action.

FrontDesk saves unfinished text as a draft for the shift you typed it in. The draft is there when you reopen the app or return to that shift. Drafts stay out of the timeline and reports until you save them.

When the window is narrow, hover over a sidebar icon to see its name and keyboard shortcut. Press Tab and choose **Skip to workspace** to move past the navigation. In a short window, use **Add activity** and **Timeline** to switch between capture and saved records.

In the Activity Log and quick capture, enter an optional time on the left and describe the activity on the right. Leave the time blank to record it now, or enter a Toronto time such as `15:25` and press **Tab** to move to the description. For an activity after midnight, enter the date and time with an offset, such as `2026-08-16T00:15:00-04:00`. Press **Enter** to save.

Use **Find an activity** to filter the selected shift by time or description. Scroll within the Activity timeline to see more entries while keeping its heading and search field in place. Tab to the timeline to scroll using the keyboard. Use these shortcuts to capture entries and switch views.

- **Ctrl+K** or **Command+K** focuses the activity entry.
- **Ctrl+Enter** or **Command+Enter** saves from the Activity Log or quick-capture window.
- **Shift+Enter** adds a new line in the activity field.
- **Alt+1–5** opens Activity Log, Handover, Templates, Reports, and History, in that order.
- **Ctrl+Plus** and **Ctrl+Minus**, or **Command+Plus** and **Command+Minus**, change the text size.

FrontDesk follows your system’s light or dark appearance. Use the button at the bottom of the sidebar to switch.

Start quick capture from the portable package folder.

```sh
# Linux
./frontdesk-desktop --quick-capture

# macOS, from the folder containing FrontDesk.app
./FrontDesk.app/Contents/MacOS/frontdesk-desktop --quick-capture
```

In PowerShell on Windows, run `.\frontdesk-desktop.exe --quick-capture` from the extracted folder. For an installed macOS app, use `open -a FrontDesk --args --quick-capture`. Choose **Open full log** in the capture window to expand to the complete workspace.

The Handover page keeps separate notes for the selected shift. Templates store reusable activity text that you can fill into a new activity. History opens on the current week, Monday to Sunday, and lists its shifts by day. Each day up to today lists its regular shifts: 1, 2, and 3 from Monday to Friday, and 4 and 5 on Saturday and Sunday. A shift with nothing stored shows **No report yet** today and **No report found** on earlier days, or **Report can't be read** when its file cannot be opened. The week's shift total counts only shifts with records. Use the week buttons or **Choose week** to open another week. History searches activity and note text by date range, shift code, and publication status across all weeks. Selecting a result shows the shift's records and publication jobs. The record of a shift also shows its guard, relieved and relieving guards, shift time, weather, and site address. Guards that were never set for a shift show "Not set". Use the **…** button beside a result to export or publish that shift's report.

You don't have to import reports written in Word. Opening a week finds and imports the reports of its empty shifts, published or not, and shows their activities and notes in the same format. A report imported while it was still being written is read again when you return to History or switch back to FrontDesk, for seven days after the shift's date. Your Word files are never changed, and anything typed in FrontDesk wins over a report. FrontDesk looks in the shift's saved Word folder, in Desktop, Documents, and Downloads, and in the Word folder of every guard preset.

To add an older Word or PDF report that History hasn't found, choose **Find local report** and enter its filename, such as `202608152.docx`. FrontDesk searches Desktop, Documents, and Downloads, or a folder you choose. It imports the text and leaves the original file in place. If FrontDesk finds no report for a shift you select, the pane offers **Look again** and **Find it manually**. A PDF needs selectable text, so run OCR on scanned files first. Imported text is searchable, but it can't be used to generate a report. A PDF is shown as plain text instead of separate activities.

Choose **Preview report** in the Activity log or open **Reports** to see the PDF for the selected shift. It includes saved activities, handover notes, and Toronto weather. Scroll through the pages or use the page arrows to jump between them. **Fit page** and **Fit width** adjust the view. **Read text** opens the report summary. Choose **Export options** to open the **Export** tab, pick an existing folder, and save the report. **Export PDF** saves the same file shown in the preview.

Copy a table from a webpage or paste a Markdown table with its `| --- | --- |` separator row into an activity or handover note, then save it. The report shows a bordered table, including bold text and line breaks inside cells. The table stays editable in Word.

Save drafts before previewing so they appear in the report. Reopening **Reports** reuses the prepared PDF when the saved activities, handover notes, and guard details are unchanged. Use **Refresh preview** to rebuild it while Reports is open. Reports with more than 24 activities continue onto more pages. If the weather service is unavailable, the report uses “Weather unavailable.”

### Guard profiles and presets

Open **Guard profiles** in the sidebar. Search by guard or preset name, then select a handoff to review it. You can combine terms such as `Casey weekend`. Check the date and shift code before choosing **Save for this shift**.

| Find a preset | Review the selected shift |
| --- | --- |
| ![Guard profiles grouped by on-duty guard with a Weekend preset applied](docs/images/guard-directory.png) | ![Shift review showing the on-duty guard, previous guard, next guard, and shift start and end times](docs/images/guard-review.png) |

To set up a guard for the first time, choose **New guard profile**, enter the on-duty name and select **Save profile and continue**. Enter the previous and next guards and the shift start and end times. You can also name the preset and choose a personal Word folder. **Save preset** opens the review. **Save for this shift** applies the names and times to the report. Use **Add preset** beside a profile to save another handoff.

| Shift field | Where it appears in the report |
| --- | --- |
| On-duty guard | Security Guard header, first and last duty descriptions, and signature |
| Previous guard | Relieved, the opening meeting and the first update |
| Next guard | Relieved by, the closing handoff and the **Note to S/O** heading |
| Shift start | Shift Start time, the opening meeting 10 minutes before it and the first update 15 minutes after it |
| Shift end | Shift End time, the closing handoff and the closing entry 30 minutes before it |

Enter both times in 24-hour `HH:MM` format. An end time earlier than the start is the next morning, so a night shift is `23:00` to `07:00`. Presets and shifts saved before FrontDesk stored these times use 07:00 and 15:00. Edit each evening or night preset once to set its hours, then apply it again to any saved shift that needs them.

For a one-time correction, select **On duty** in the header or **Reports → Guard details**, edit the names or times and save the shift. **Handover** shows the recipient as you write. Until you save guard details for a shift, reports use the full names and the 07:00 to 15:00 hours from the template header.

**Applied** means the shift matches the preset. **Saved snapshot** means the shift has its own names, times or folder that differ from the preset. Editing or removing a preset leaves saved shifts intact. You can choose a different folder in **Export**.

### Publish reports

Publishing looks for the synced Dropbox folder `Family Room/Security Reports/Daily Reports`. If `Family Room` exists, FrontDesk creates the two folders inside it when they are missing. For a December 2026 report it creates or reuses `2026 Shift Reports/SHIFT REPORT - DECEMBER 2026`. If discovery cannot find it, choose the Daily Reports folder in **Publish → Destinations**. You can also change the Word archive folder there.

To publish the selected shift, choose **Current report → Generate & publish**. To publish saved Word reports, choose files in **Bulk Word** or drag them there, then choose **Publish**. Each PDF is routed by its report filename, and Word originals stay in place. Each file's row shows **Ready**, **Publishing**, **Published** or **Needs attention**. Statuses change when the whole batch finishes, not one by one. Files that need attention move to the top with the reason and a **Retry** button. The arrow on a finished row shows its file locations and job number. **Clear published** removes the published rows. Choosing a failed or published file again makes it ready to publish again. The **Jobs** tab lists all publication jobs. Publishing uses LibreOffice Writer. If FrontDesk can't find it, set `FRONTDESK_SOFFICE` to the full path of the LibreOffice executable.

Word files use `YYYYMMDD<code>.docx`. A report for August 15, 2026, shift 2 is `202608152.docx`. PDF files use the same basename with a `.pdf` extension. Exports keep the selected shift and saved activities and notes. Word and PDF exports refuse to replace existing files. Publication places PDFs in year and month folders and archives a Word copy under `YYYYMM`, preserving existing files.

## Rust command-line tool

Native installers install the desktop app. Portable archives also include `frontdesk-cli`. Run the CLI with Cargo from a source checkout.

```sh
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
cargo run --locked -p frontdesk-cli -- --add-at 18:30 "Checked the service entrance"
cargo run --locked -p frontdesk-cli -- --note "Leave the spare keys at the desk"
cargo run --locked -p frontdesk-cli -- --list
cargo run --locked -p frontdesk-cli -- --report-preview
cargo run --locked -p frontdesk-cli -- --generate /path/to/existing-reports
cargo run --locked -p frontdesk-cli -- --generate-pdf /path/to/existing-reports
cargo run --locked -p frontdesk-cli -- --history "service entrance" --code 2
```

`--generate` creates a Word report and `--generate-pdf` creates a PDF. Both use the current folder if you leave out the path.

The desktop app and Rust CLI share the same local SQLite database and selected shift. Use `--follow-today` to follow the current Toronto date again. Activity times accept `HH:MM` on the report date or an RFC 3339 timestamp with an explicit offset for overnight entries and repeated daylight-saving times. Run `frontdesk-cli --help` for editing, templates, history, report, publication, and backup commands. Guard profiles are set up in the desktop app, and CLI reports use the guard details saved for the shift.

The Rust CLI can preview and import data from the legacy Go app's configuration directory. Replace the path with the folder containing `tasks.json`, `notes.json`, or both.

```sh
cargo run --locked -p frontdesk-cli -- --shift 2026-08-15 2
cargo run --locked -p frontdesk-cli -- --preview-import /path/to/tm
cargo run --locked -p frontdesk-cli -- --import /path/to/tm
```

Preview checks the source before import. Import leaves the original JSON files on disk and records the source path so repeating an import does not duplicate entries.

FrontDesk stores its SQLite database and publication queue in the OS user's FrontDesk application-data folder. For isolated testing, set `FRONTDESK_DATA_DIR` to an absolute directory. The desktop app and Rust CLI use the database there when they inherit the same setting. Legacy `tm` records stay in their JSON files until imported.

## Legacy `tm` Go CLI and GitHub Releases

The `tm` CLI is the older Go application. The Go binaries use `v*` release tags, and the installers verify each release checksum. Installation requires no Go toolchain. See the [legacy `tm` v1.0.4 release](https://github.com/darkweb19/front-desk-cli/releases/tag/v1.0.4).

On Windows x64, install from PowerShell.

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/darkweb19/front-desk-cli/main/install.ps1 -OutFile "$env:TEMP\install-tm.ps1"
& "$env:TEMP\install-tm.ps1"
```

On macOS or Linux, use the following commands on Intel/AMD x64 or ARM64.

```sh
curl -fsSL https://raw.githubusercontent.com/darkweb19/front-desk-cli/main/install.sh -o /tmp/install-tm.sh
sh /tmp/install-tm.sh
```

The Unix installer puts `tm` in `~/.local/bin`. Add that directory to `PATH` if needed. Open a new terminal, then check `tm --version` and `tm --help`. Update with `tm --upgrade`.

During a shift, `tm "Completed lobby patrol"` records an activity, `tm --list` shows entries, `tm --note "Leave the spare keys at the desk"` adds a separate handover note, and `tm --edit 14:30 "Corrected activity"` edits or adds an entry at a Toronto clock time. Use `tm --delete 14:30` to remove the last matching activity, `tm --undo` to remove the latest one, and `tm --clear` to clear activities while leaving notes in place.

Run `tm --generate` from the folder where you want the Word report. It uses the embedded template, writes `YYYYMMDD2.docx` for the current Toronto date, and clears saved activities and notes only after successful generation. A `tm` report supports up to 24 activities. The report requests Toronto observations from Environment and Climate Change Canada. If the lookup fails, times out, or is too old, it uses “Weather unavailable.” The data is covered by the [ECCC Data Services End-use Licence](https://eccc-msc.github.io/open-data/licence/readme_en/).

Legacy `tm` data remains in its OS configuration directory: `%APPDATA%\tm` on Windows, `~/Library/Application Support/tm` on macOS, and `~/.config/tm` or `$XDG_CONFIG_HOME/tm` on Linux. The Go CLI stores activities and handover notes in its own `tasks.json` and `notes.json` files. FrontDesk stores records in SQLite.

## Development

Automatic FrontDesk builds watch the Rust and desktop app sources, dependency and toolchain files, the shared Word report template, and packaging or CI changes. README and other documentation changes, unrelated files, and Go-only changes skip FrontDesk packaging. A failed build leaves GitHub Latest on the last verified desktop build.

| Folder | Contents |
| --- | --- |
| `crates/frontdesk-core` | Shift records, storage, reports, publishing, history, and backups |
| `crates/frontdesk-cli` | Rust command-line tool |
| `crates/frontdesk-desktop` | Tauri desktop app, with the React interface in `frontend/` |
| `legacy/tm` | Older `tm` Go command-line tool, a standalone module |
| `scripts` | Packaging, release, and report-check scripts |
| `docs` | Development and distribution guides, and design decisions |

See the [FrontDesk development guide](docs/frontdesk-development.md) for toolchains, build and verification commands, data isolation, and migration workflow. The [distribution guide](docs/frontdesk-distribution.md) covers native and portable package details.
