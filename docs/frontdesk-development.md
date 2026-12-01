# FrontDesk Phase 1 development

Use the existing checkout with `rustup` installed. The pinned toolchain in `rust-toolchain.toml` supplies Rust, rustfmt, and Clippy. On Debian or Ubuntu, the desktop build expects the XKB and Fontconfig development packages. Starting the window also requires a graphical desktop session.

From the repository root:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace
```

## Capture a sample activity

Set `FRONTDESK_DATA_DIR` to an absolute directory reserved for this test, or use the default local application data directory. Both frontends read the same database. The SQLite prototype uses a separate data location from the Go CLI.

```sh
cargo run --locked -p frontdesk-cli -- "Inspected the service entrance"
cargo run --locked -p frontdesk-cli -- --list
cargo run --locked -p frontdesk-desktop
```

Check that the CLI activity appears in the desktop timeline. Enter a second activity and press Enter. Check that the CLI lists both activities after restarting the desktop. Use Refresh to show new activities added by the CLI while the desktop is already open. The pilot tracks activities for today's Toronto date and shift code 2.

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

The Rust tests exercise legacy folder creation, a missing configured root, and simultaneous attempts to install the same destination name. The proof installs a fully written file using a same-directory hard link. The destination filesystem must support that operation. Test real destination filesystems before deployment. Persistent queue recovery, cross-volume archiving, and PDF validation in the Rust application are Phase 3 work.

See the [implementation roadmap](frontdesk-roadmap.md) for the other platform checks and scope of each phase.
