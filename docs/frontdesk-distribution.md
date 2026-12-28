# FrontDesk packages

For stable packages, use the [FrontDesk download link](https://github.com/darkweb19/front-desk-cli#download-and-install-frontdesk).

The **FrontDesk packages** workflow publishes a GitHub release tagged `desktop-main-<full-commit-sha>` for each eligible `main` build that passes verification. Each new FrontDesk release gets a higher number in its title, such as `FrontDesk v0.2.4`. The package filenames and native package version use the version set in the source. Download the installer and its matching `.sha256` file from that release. The workflow also retains native installers and portable packages as GitHub Actions artifacts for its runs.

About looks up the release title for the installed build's exact commit, rather than assuming that the current GitHub Latest release is installed. This lookup runs in the background when About opens. When GitHub is unavailable or the build has no matching published commit release, About shows the source package version and, when known, the build revision. A versioned release and its commit release can contain the same packages; About uses their shared build's commit release title.

| Platform | Native installer | Portable package |
| --- | --- | --- |
| Linux x86-64 or ARM64 | `frontdesk-<target-triple>.deb` | `.tar.gz` |
| macOS Intel or Apple silicon | `frontdesk-<target-triple>.dmg` | `.zip` containing `FrontDesk.app` |
| Windows x86-64 | `frontdesk-<target-triple>-setup.exe` | `.zip` |

The Linux installer adds FrontDesk to the application menu. On macOS, drag `FrontDesk.app` from the disk image to Applications. On Windows, run the NSIS installer. Portable packages include the desktop app and `frontdesk-cli`; Linux and macOS use `./frontdesk-cli --help`, and Windows uses `frontdesk-cli.exe --help` in PowerShell. The macOS portable package contains the actual Tauri `.app` bundle.

The desktop app needs a supported graphical session. Linux needs WebKitGTK 4.1, GTK, and the desktop libraries required by Tauri. The `.deb` declares its runtime dependencies. PDF preview and export use the built-in renderer. Publishing uses LibreOffice Writer. The Windows setup offers to install it with winget, and the `.deb` recommends `libreoffice-writer`, so apt installs it unless `--no-install-recommends` is used. On macOS, the app offers to install it on first open, for both the disk image and portable packages. Windows and Linux portable packages need it installed separately. Declining or failing the Windows offer never fails the FrontDesk install. Set `FRONTDESK_SOFFICE` to an executable path to override discovery for publication.

## Verify and update a package

Check the SHA-256 file before installing. From the folder containing the artifact and checksum file, run `sha256sum -c <artifact>.sha256` on Linux, `shasum -a 256 -c <artifact>.sha256` on macOS, or compare `(Get-FileHash -Algorithm SHA256 <artifact>).Hash` with the first value in `<artifact>.sha256` in PowerShell.

Use **About → Check for updates** to look for the desktop commit build marked Latest on GitHub. **Download and open installer** verifies the download's SHA-256 and length before opening it. If the operating system cannot open the installer, FrontDesk shows its cached path. The check uses the operating system's `curl` over HTTPS; Linux needs `/usr/bin/curl`. Earlier versions that check the tip of `main` can install the release marked Latest manually. A locally built app with an unknown revision can switch to the published build. On Debian, if the installer has the same package version as the installed app, reinstall it with `sudo apt install --reinstall /absolute/path/to/the.deb`.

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

On Windows, use `python scripts/package-frontdesk.py --check-pdf`. The script builds the Tauri installer for the host platform (`.deb`, `.dmg`, or NSIS), builds the Rust CLI, and creates a portable archive. It verifies the archive's version and file manifest, runs the extracted CLI through Word generation, and checks the generated document. `--check-pdf` also verifies built-in PDF export, LibreOffice publication, and the Word archive. The PDF text check uses Swift and PDFKit on macOS or Poppler's `pdftotext` on Linux and Windows.

The archives, native installers, and checksum files go to `target/dist`. Use `--output-dir` to choose another directory. The packaging command accepts `--target` only when it matches the current native Rust toolchain; run the workflow's target matrix to build all supported CPU architectures. Local builds report their revision as `unknown` by default. To embed a revision, set `FRONTDESK_BUILD_REVISION` to the full lowercase SHA of the checked-out commit; the packager requires a clean checkout and verifies the embedded value using `frontdesk-desktop --build-revision`.

## CI publication and recovery

FrontDesk source, dependency and toolchain changes, the embedded Word report template, and changes to the packaging script trigger the native package matrix. Verification also runs for Rust workspace tests and its own workflow file. Changes to the release script run only the short **FrontDesk release scripts** tests. Docs, workflow, and other unrelated changes do not build or publish a release. A manual run can still build any selected branch for its Actions artifacts.

A qualifying push to `main` publishes after all five package checks and the matching **FrontDesk Rust** run pass. The **FrontDesk publish** workflow starts when either run passes and publishes once both have, however long the other takes. Re-running a failed check also starts it. The publication job verifies the installer and legacy file checksums, uploads them to a draft, and verifies the remote file sizes and SHA-256 digests. It resumes matching drafts and preserves published assets. The release description lists the changes since the previous build from the commit subjects, with `feat`, `fix`, and `perf` commits first, and names the installer for each computer. Publication compares the candidate commit with the current desktop release before promoting it. If an older build finishes later, it gets its own release and the newer build keeps Latest.

GitHub Actions retries a failed `main` package build or Rust check up to three times if the only jobs that failed were Mac jobs that GitHub never assigned a runner. If capacity is still unavailable, use **Re-run failed jobs** when runners are available again. The release then publishes without another step.

GitHub Latest includes the original `tm` binaries and their checksum file for older clients. The compatibility source defaults to `v1.0.4` and can be set with the `FRONTDESK_LEGACY_TM_TAG` Actions variable. Go releases keep their own `v*` tags. An older `tm --upgrade` compares its version to the desktop commit tag and can reinstall the same binary. Use the Go version's direct tag to install a specific legacy release.

## Publish a versioned release

Dispatch `frontdesk-packages.yml` on `main` with `publish_release` enabled and optional `release_notes`. Without notes, the release lists the changes since the last `frontdesk-v*` release. After the package and Rust checks pass, the workflow publishes the commit build and the installers and portable archives under `frontdesk-v<version>`. The commit tag is eligible for GitHub Latest. The optional `legacy_tm_tag` input selects another published Go version for compatibility.
