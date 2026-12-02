# FrontDesk portable packages

Download the artifact for your operating system and CPU from the **FrontDesk packages** GitHub Actions workflow. Each artifact contains an archive and its matching SHA-256 file. FrontDesk runs from the extracted folder.

| Platform | Archive | Desktop launcher |
| --- | --- | --- |
| Linux x86-64 or ARM64 | `.tar.gz` | `./frontdesk-desktop` |
| macOS Intel or Apple silicon | `.zip` | `FrontDesk.app` |
| Windows x86-64 | `.zip` | `frontdesk-desktop.exe` |

The CLI sits next to the desktop launcher. Use `./frontdesk-cli --help` on Linux or macOS and `.\frontdesk-cli.exe --help` in PowerShell. Linux needs a supported graphical session and the system Fontconfig and XKB libraries. PDF export and publishing need LibreOffice. Set `FRONTDESK_SOFFICE` to an executable path to override discovery.

## Check and replace a package

Run a checksum check from the folder containing the archive and checksum file. On Linux use `sha256sum -c <archive>.sha256`. On macOS use `shasum -a 256 -c <archive>.sha256`. In PowerShell, compare `(Get-FileHash -Algorithm SHA256 <archive>).Hash` with the first value in `<archive>.sha256`.

Close FrontDesk before replacing it. Extract the new package in a separate folder and confirm that the CLI reports the new version and the desktop opens your stored shift. FrontDesk keeps its database and publication queue in the per-user application data folder. Preserve that folder during an upgrade. The CLI and desktop in each package share a version and database. A database upgraded by a later version may also require a matching backup if you return to an earlier app version.

## Build a native package

Install Rust through `rustup` and use Python 3.12 or newer. Run the packaging script from the source checkout on a supported target.

```sh
python3 scripts/package-frontdesk.py
```

On Windows, use `python scripts/package-frontdesk.py`. The script builds the locked release profile and verifies the archive by running both extracted binaries and generating a Word report from an isolated data folder. Add `--check-pdf` to verify PDF export, publishing, and Word archiving with LibreOffice. The PDF text check uses Swift and PDFKit on macOS, or Poppler's `pdftotext` on Linux and Windows. The archive and checksum are written to `target/dist` by default. Use `--output-dir` for a different location.

The workflow exercises PDF export and publication from the packaged CLI on every target. Interactive desktop checks on macOS and Windows, signing, and notarization remain for the public release. This workflow produces test artifacts in Actions. The Go CLI release workflow still handles its `v*` tags.

The desktop About window includes the [Slint attribution widget](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/misc/aboutslint/).
