# tm — Shift Report CLI

Record front-desk activities as they happen, then turn them into a Word report at the end of your shift.

## Installation

The installers download the latest published release and check its SHA-256 checksum. You don't need Go installed.

### Windows

Open PowerShell and run:

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/darkweb19/front-desk-cli/main/install.ps1 -OutFile "$env:TEMP\install-tm.ps1"
& "$env:TEMP\install-tm.ps1"
```

This installs `tm.exe` in `%LOCALAPPDATA%\Programs\tm` and adds it to your user PATH. Windows releases currently support x64.

Open a new terminal and check that it works:

```powershell
tm --version
tm --help
```

### macOS and Linux

Run this in your terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/darkweb19/front-desk-cli/main/install.sh -o /tmp/install-tm.sh
sh /tmp/install-tm.sh
```

The installer supports Intel/AMD 64-bit and ARM64 machines. It puts `tm` in `~/.local/bin`.

If your terminal can't find `tm`, add that folder to your PATH:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Add the same line to your shell's startup file to keep it available in future sessions. Then check the installation:

```sh
tm --version
tm --help
```

### Updating

To install the latest published version:

```sh
tm --upgrade
```

Installers and upgrades use GitHub releases. Changes on `main` become available through these commands once a new release is published.

## During your shift

### Record an activity

```sh
tm "Completed lobby patrol"
```

Each activity is saved with a timestamp. You can close the terminal and come back later; your entries stay saved.

### Check your entries

```sh
tm --list
```

Times are shown in 24-hour format using the Toronto timezone.

### Fix or add an earlier entry

```sh
tm --edit 14:30 "Corrected activity description"
```

If an entry exists at that Toronto time, this updates the last matching entry without changing its timestamp. If there is no match, it adds an entry at that time on the current Toronto date, in clock-time order.

### Delete an entry

Delete the last matching entry at a particular time:

```sh
tm --delete 14:30
```

Or remove the last entry in your saved list:

```sh
tm --delete
```

`tm --undo` does the same thing as `tm --delete` without a time.

### Leave a handover note

```sh
tm --note "Your handover message"
```

Each call adds another note. When you generate the report, the notes appear beneath the handover heading on page two, without timestamps.

Notes are separate from activities. `--list`, `--edit`, `--delete`, `--undo`, and `--clear` only affect activities.

## At the end of your shift

Run this from the folder where you want to save the report:

```sh
tm --generate
```

The report uses the embedded Word template and is named `YYYYMMDD2.docx`. The header date and the date beneath the signature on page two use the current Toronto date. The signature date uses `YYYY-MM-DD`.

At generation time, `tm` requests Toronto’s latest observed conditions from Environment and Climate Change Canada (ECCC). The report header shows the condition and temperature in °C. If the lookup fails, takes longer than three seconds, or returns an observation older than three hours, the report still saves and shows `Weather unavailable`. [ECCC Data Services End-use Licence](https://eccc-msc.github.io/open-data/licence/readme_en/)

The template has room for up to 24 recorded activities. Their times and descriptions use 13-point text.

After the report is saved successfully, activities and notes are cleared for the next shift. If generation fails, they stay saved. Generating again on the same Toronto date replaces the report with that filename.

If you need to discard all saved activities yourself:

```sh
tm --clear
```

This leaves handover notes in place.

## Where your data lives

Activities are stored in `tasks.json` and handover notes in `notes.json`, inside the `tm` folder in your OS user configuration directory:

| OS | Default folder |
| --- | --- |
| Windows | `%APPDATA%\tm` |
| macOS | `~/Library/Application Support/tm` |
| Linux | `~/.config/tm`, or `$XDG_CONFIG_HOME/tm` when set |

You don't need a database or an account to record activities or generate reports.

## Working on the code

For FrontDesk desktop and Rust CLI development, native installers, and portable packages, see [FrontDesk development](docs/frontdesk-development.md) and [the distribution guide](docs/frontdesk-distribution.md).

Clone the repo with Go installed:

```sh
git clone https://github.com/darkweb19/front-desk-cli.git
cd front-desk-cli
```

Build on Windows:

```powershell
go build -o tm.exe .
```

Or on macOS and Linux:

```sh
go build -o tm .
```

The executable contains the Word template, so it can generate a report from any working directory. Keep `Templates.docx` in the source repo and rebuild the executable when the template changes.

Before committing Go changes, format the files and run the checks. In PowerShell:

```powershell
gofmt -w (Get-ChildItem -Recurse -Filter *.go).FullName
go test ./...
go vet ./...
go build ./...
```

Tests use temporary directories. Running the CLI yourself, including through `go run .`, uses your normal saved shift data.

### Publishing a release

Push the verified changes, create a new unused tag starting with `v`, then push that tag. The release workflow builds the supported binaries and publishes them with `SHA256SUMS`.

Wait for the workflow to finish before installing or upgrading to that release.

All activity descriptions, times, and handover messages shown here are examples.
