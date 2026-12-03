# FrontDesk packages

Download the artifact for your operating system and CPU from the **FrontDesk packages** GitHub Actions workflow. Every package has a matching SHA-256 file.

| Platform | Native installer | Portable package |
| --- | --- | --- |
| Linux x86-64 or ARM64 | `.deb` | `.tar.gz` |
| macOS Intel or Apple silicon | `.dmg` | `.zip` containing `FrontDesk.app` |
| Windows x86-64 | NSIS `-setup.exe` | `.zip` |

The Linux installer adds FrontDesk to the application menu. On macOS, drag `FrontDesk.app` from the disk image to Applications. On Windows, run the NSIS installer. Portable packages include the desktop app and `frontdesk-cli`; Linux and macOS use `./frontdesk-cli --help`, and Windows uses `frontdesk-cli.exe --help` in PowerShell. The macOS portable package contains the actual Tauri `.app` bundle.

The desktop app needs a supported graphical session. Linux needs WebKitGTK 4.1, GTK, and the desktop libraries required by Tauri. The `.deb` declares its runtime dependencies. PDF export and publishing need LibreOffice; set `FRONTDESK_SOFFICE` to an executable path to override discovery.

## Verify and update a package

Check the SHA-256 file before installing. From the folder containing the artifact and checksum file, run `sha256sum -c <artifact>.sha256` on Linux, `shasum -a 256 -c <artifact>.sha256` on macOS, or compare `(Get-FileHash -Algorithm SHA256 <artifact>).Hash` with the first value in `<artifact>.sha256` in PowerShell.

Close FrontDesk before replacing a portable package. Install the new version and confirm the desktop opens your existing shift. FrontDesk keeps its database and publication queue in the per-user application data folder. Preserve that folder during an upgrade. A database upgraded by a later version may also require a matching backup if you return to an earlier app version.

CI artifacts are unsigned and are not notarized. Signing and notarization must be configured before distributing installers as a public release.

## Build packages locally

Install the Rust toolchain pinned in `rust-toolchain.toml`, Node.js 22, npm, and Python 3.12 or newer. On Linux, install the Tauri development libraries, including WebKitGTK 4.1, GTK, librsvg, and the Ayatana app indicator library. PDF validation also needs LibreOffice Writer and Poppler's `pdftotext`. Windows packaging needs the MSVC build tools. macOS packaging needs Xcode command line tools.

Install the frontend dependencies once:

```sh
cd crates/frontdesk-desktop/frontend
npm ci
cd ../../..
```

Run the packager from the repository root on a supported native target:

```sh
python3 scripts/package-frontdesk.py --check-pdf
```

On Windows, use `python scripts/package-frontdesk.py --check-pdf`. The script builds the Tauri installer for the host platform (`.deb`, `.dmg`, or NSIS), builds the Rust CLI, and creates a portable archive. It verifies the archive's version and file manifest, runs the extracted CLI through Word generation, and checks the generated document. `--check-pdf` also verifies PDF export, publication, and the Word archive using LibreOffice. The PDF text check uses Swift and PDFKit on macOS or Poppler's `pdftotext` on Linux and Windows.

The archives, native installers, and checksum files go to `target/dist`. Use `--output-dir` to choose another directory. The packaging command accepts `--target` only when it matches the current native Rust toolchain; run the workflow's target matrix to build all supported CPU architectures.

The package workflow uploads test artifacts to GitHub Actions. The Go `tm` release workflow continues to publish its command-line releases from `v*` tags.
