# FrontDesk packages

For stable packages, use the [FrontDesk download link](https://github.com/darkweb19/front-desk-cli#download-and-install-frontdesk).

For each successfully verified commit on `main`, the **FrontDesk packages** workflow publishes a GitHub prerelease named `desktop-main-<full-commit-sha>`. Download the installer and its matching `.sha256` file from that prerelease. The workflow also retains native installers and portable packages as GitHub Actions artifacts for its runs.

| Platform | Native installer | Portable package |
| --- | --- | --- |
| Linux x86-64 or ARM64 | `frontdesk-<target-triple>.deb` | `.tar.gz` |
| macOS Intel or Apple silicon | `frontdesk-<target-triple>.dmg` | `.zip` containing `FrontDesk.app` |
| Windows x86-64 | `frontdesk-<target-triple>-setup.exe` | `.zip` |

The Linux installer adds FrontDesk to the application menu. On macOS, drag `FrontDesk.app` from the disk image to Applications. On Windows, run the NSIS installer. Portable packages include the desktop app and `frontdesk-cli`; Linux and macOS use `./frontdesk-cli --help`, and Windows uses `frontdesk-cli.exe --help` in PowerShell. The macOS portable package contains the actual Tauri `.app` bundle.

The desktop app needs a supported graphical session. Linux needs WebKitGTK 4.1, GTK, and the desktop libraries required by Tauri. The `.deb` declares its runtime dependencies. PDF export and publishing need LibreOffice; set `FRONTDESK_SOFFICE` to an executable path to override discovery.

## Verify and update a package

Check the SHA-256 file before installing. From the folder containing the artifact and checksum file, run `sha256sum -c <artifact>.sha256` on Linux, `shasum -a 256 -c <artifact>.sha256` on macOS, or compare `(Get-FileHash -Algorithm SHA256 <artifact>).Hash` with the first value in `<artifact>.sha256` in PowerShell.

In versions that include the update feature, use **About → Check for updates**. FrontDesk checks the current `main` commit and offers its installer only when that exact commit's prerelease is ready; it does not fall back to an older build. **Download and open installer** verifies the download's SHA-256 and length before opening it. If the operating system cannot open the installer, FrontDesk shows its cached path. The check uses the operating system's `curl` over HTTPS; Linux needs `/usr/bin/curl`. An older installation without this feature must first be upgraded manually. A locally built app with an unknown revision can switch to the `main` build. On Debian, if the installer has the same package version as the installed app, reinstall it with `sudo apt install --reinstall /absolute/path/to/the.deb`.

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

The archives, native installers, and checksum files go to `target/dist`. Use `--output-dir` to choose another directory. The packaging command accepts `--target` only when it matches the current native Rust toolchain; run the workflow's target matrix to build all supported CPU architectures. Local builds report their revision as `unknown` by default. To embed a revision, set `FRONTDESK_BUILD_REVISION` to the full lowercase SHA of the checked-out commit; the packager requires a clean checkout and verifies the embedded value using `frontdesk-desktop --build-revision`.

## CI publication and recovery

Every `main` push builds all five native targets. Publication waits for all package smoke checks and a successful **FrontDesk Rust** push run for the same commit. CI embeds that exact commit SHA during the build. A failed, cancelled, or still-running verification does not produce a published prerelease. Branch and manual package runs upload Actions artifacts. Commit prereleases are published on pushes to `main`.

The publication job validates each local installer against its checksum, creates the commit tag and a draft prerelease, uploads the five installers and their five checksum files, and compares GitHub's recorded SHA-256 digest and size for every uploaded file before publishing. It uses only the built-in GitHub Actions token. It never replaces an existing asset: a rerun can resume a draft only when existing assets match, or verify an already published release when every asset matches. If a rerun finds a different digest, unexpected asset, or tag pointing to a different commit, it fails for investigation rather than changing the release.

These commit releases are marked as prereleases and explicitly excluded from the latest stable release. The separate Go `tm` release workflow continues to publish command-line releases from `v*` tags, and its `latest` installers continue to use the latest stable release.

## Publish a stable release

Dispatch `frontdesk-packages.yml` on `main` with `publish_release` enabled and optional `release_notes`. After all five package jobs pass, the workflow verifies their checksums and publishes the installers and portable archives under `frontdesk-v<version>`. To mark FrontDesk as GitHub’s **Latest** release, set `legacy_tm_tag` to a published Go `tm` stable release such as `v1.0.4`. The job verifies and adds those Go binaries and their `SHA256SUMS` so legacy download links continue to work.
