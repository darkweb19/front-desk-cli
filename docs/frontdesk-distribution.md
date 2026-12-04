# FrontDesk packages

Follow the [FrontDesk download link in the README](https://github.com/darkweb19/front-desk-cli#download-and-install-frontdesk) and choose the package for your operating system and CPU. Every package has a matching SHA-256 file.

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

FrontDesk release packages are unsigned. macOS packages are unnotarized, so Gatekeeper may warn when launching the app.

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

## Publish a release

Run the [FrontDesk packages workflow](https://github.com/darkweb19/front-desk-cli/actions/workflows/frontdesk-packages.yml) on `main` with `publish_release` enabled. Use the optional `release_notes` input to describe the changes. After all five targets pass, the publish job verifies each installer and portable archive against its SHA-256 file, then publishes all files in a `frontdesk-v<version>` release for the built commit.

The publish job leaves the **Latest** designation on the Go `tm` release. Its installers and updater use that endpoint, and its workflow publishes from `v*` tags.
