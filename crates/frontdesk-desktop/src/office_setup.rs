//! One-click LibreOffice setup for macOS, where the drag-and-drop package has no
//! installer step. Windows and Linux offer LibreOffice from their installers.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use frontdesk_core::pdf::LibreOffice;
use serde::Serialize;
use tauri::ipc::Channel;
use tempfile::TempDir;

use crate::runtime::blocking;
use crate::updates::package::{Mismatch, check_file};
use crate::updates::transport::https_curl;

const APP: &str = "LibreOffice.app";

struct Release {
    /// The main site drops a release once newer ones are out. The archive then has it.
    urls: [&'static str; 2],
    size: u64,
    sha256: &'static str,
}

// The release CI verifies in frontdesk-packages.yml; update both together.
const X86_64: Release = Release {
    urls: [
        "https://download.documentfoundation.org/libreoffice/stable/26.8.3/mac/x86_64/LibreOffice_26.8.3_MacOS_x86-64.dmg",
        "https://downloadarchive.documentfoundation.org/libreoffice/old/26.8.3.1/mac/x86_64/LibreOffice_26.8.3.1_MacOS_x86-64.dmg",
    ],
    size: 309_964_250,
    sha256: "b9d0061af6f447c2aa3a866a11a77d66e56fe1b7cbd7020442ade7a92a3a6f6b",
};
const AARCH64: Release = Release {
    urls: [
        "https://download.documentfoundation.org/libreoffice/stable/26.8.3/mac/aarch64/LibreOffice_26.8.3_MacOS_aarch64.dmg",
        "https://downloadarchive.documentfoundation.org/libreoffice/old/26.8.3.1/mac/aarch64/LibreOffice_26.8.3.1_MacOS_aarch64.dmg",
    ],
    size: 300_731_117,
    sha256: "66524a2350123ab7dfd48c76be86f3e8e371fb2e2acb606cd0e734e9aa455454",
};

fn release() -> Option<&'static Release> {
    match std::env::consts::ARCH {
        _ if !cfg!(target_os = "macos") => None,
        "x86_64" => Some(&X86_64),
        "aarch64" => Some(&AARCH64),
        _ => None,
    }
}

/// The release to install, unless there is nothing for FrontDesk to set up. An
/// invalid `FRONTDESK_SOFFICE` is the user's override to fix, not a reason to
/// install another copy.
fn offer(ready: bool) -> Option<&'static Release> {
    release().filter(|_| !ready && std::env::var_os("FRONTDESK_SOFFICE").is_none())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OfficeSetup {
    ready: bool,
    offered: bool,
    download_size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub(crate) enum Progress {
    Downloading { done: u64, total: u64 },
    Verifying,
    Installing,
}

#[tauri::command]
pub(crate) async fn get_office_setup() -> Result<OfficeSetup, String> {
    blocking(|| {
        let ready = LibreOffice::discover().is_ok();
        Ok(OfficeSetup {
            ready,
            offered: offer(ready).is_some(),
            download_size: release().map(|release| release.size),
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn install_office(on_progress: Channel<Progress>) -> Result<(), String> {
    blocking(move || {
        let _running = Running::claim()?;
        if LibreOffice::discover().is_ok() {
            return Ok(());
        }
        let release = offer(false).ok_or("In-app LibreOffice setup is not available here.")?;
        let mut destinations = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            destinations.push(Path::new(&home).join("Applications"));
        }
        let installer = Installer {
            curl: "/usr/bin/curl".into(),
            hdiutil: "/usr/bin/hdiutil".into(),
            ditto: "/usr/bin/ditto".into(),
            codesign: "/usr/bin/codesign".into(),
            urls: release.urls.map(String::from).into(),
            size: release.size,
            sha256: release.sha256.into(),
            work_root: std::env::temp_dir(),
            destinations,
        };
        installer.install(&mut |progress| {
            // A reloaded window stops listening; the install still completes.
            let _ = on_progress.send(progress);
        })?;
        LibreOffice::discover().map(drop).map_err(|error| {
            format!("LibreOffice was installed but FrontDesk cannot use it: {error}")
        })
    })
    .await
}

static INSTALLING: AtomicBool = AtomicBool::new(false);

struct Running;

impl Running {
    fn claim() -> Result<Self, String> {
        if INSTALLING.swap(true, Ordering::SeqCst) {
            return Err("LibreOffice is already being installed. Wait for it to finish.".into());
        }
        Ok(Self)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// Everything an install touches, so tests can substitute all of it.
struct Installer {
    curl: PathBuf,
    hdiutil: PathBuf,
    ditto: PathBuf,
    codesign: PathBuf,
    /// Sources of the same file, in the order to try them.
    urls: Vec<String>,
    size: u64,
    sha256: String,
    work_root: PathBuf,
    /// Application folders in order of preference.
    destinations: Vec<PathBuf>,
}

impl Installer {
    fn install(&self, progress: &mut dyn FnMut(Progress)) -> Result<(), String> {
        // Fail before a long download when there is nowhere to put the app.
        self.staging()?;
        let work = tempfile::Builder::new()
            .prefix("frontdesk-libreoffice-")
            .tempdir_in(&self.work_root)
            .map_err(|error| format!("Could not create a temporary folder: {error}"))?;
        let image = work.path().join("LibreOffice.dmg");
        self.fetch(&image, progress)?;

        progress(Progress::Installing);
        let mount = work.path().join("mount");
        fs::create_dir(&mount)
            .map_err(|error| format!("Could not create a temporary folder: {error}"))?;
        // Declared after `work`, so the image detaches before the folder is removed.
        let _mounted = Mounted {
            hdiutil: &self.hdiutil,
            point: &mount,
        };
        if !succeeds(
            Command::new(&self.hdiutil)
                .args([
                    "attach",
                    "-readonly",
                    "-nobrowse",
                    "-noautoopen",
                    "-mountpoint",
                ])
                .arg(&mount)
                .arg(&image),
        ) {
            return Err("Could not open the LibreOffice disk image. Try again.".into());
        }

        let (staging, destination) = self.staging()?;
        let staged = staging.path().join(APP);
        if !succeeds(Command::new(&self.ditto).arg(mount.join(APP)).arg(&staged)) {
            return Err(
                "Could not copy LibreOffice. Check free disk space, then try again.".into(),
            );
        }
        if !succeeds(
            Command::new(&self.codesign)
                .args(["--verify", "--deep", "--strict"])
                .arg(&staged),
        ) || !staged.join("Contents/MacOS/soffice").is_file()
        {
            return Err("The copied LibreOffice app failed verification. Try again.".into());
        }

        let installed = destination.join(APP);
        if fs::symlink_metadata(&installed).is_ok() {
            return Err(
                "LibreOffice appeared in Applications during setup. It was left as is.".into(),
            );
        }
        fs::rename(&staged, &installed)
            .map_err(|error| format!("Could not move LibreOffice into Applications: {error}"))
    }

    /// A private folder on the same volume as the first usable destination. A
    /// folder that already holds a LibreOffice app is never written to.
    fn staging(&self) -> Result<(TempDir, &Path), String> {
        self.destinations
            .iter()
            .filter(|folder| fs::symlink_metadata(folder.join(APP)).is_err())
            .find_map(|folder| {
                fs::create_dir_all(folder).ok()?;
                let staging = tempfile::Builder::new()
                    .prefix(".frontdesk-libreoffice-")
                    .tempdir_in(folder)
                    .ok()?;
                Some((staging, folder.as_path()))
            })
            .ok_or_else(|| {
                "FrontDesk cannot add LibreOffice to Applications. If a LibreOffice app is \
                 already there, open it once to finish its setup or move it to the Trash, \
                 then try again."
                    .into()
            })
    }

    /// Download and verify the image, moving to the next source if one fails.
    fn fetch(&self, image: &Path, progress: &mut dyn FnMut(Progress)) -> Result<(), String> {
        let mut outcome = Err("There is no LibreOffice download to install.".into());
        for url in &self.urls {
            outcome = self
                .download(url, image, progress)
                .and_then(|()| self.verify(image, progress));
            if outcome.is_ok() {
                break;
            }
            log::warn!("Could not use the LibreOffice download from {url}");
        }
        outcome
    }

    fn verify(&self, image: &Path, progress: &mut dyn FnMut(Progress)) -> Result<(), String> {
        progress(Progress::Verifying);
        check_file(image, self.size, &self.sha256).map_err(|mismatch| match mismatch {
            Mismatch::Io(error) => format!("Could not verify the LibreOffice download: {error}"),
            Mismatch::Size => "The LibreOffice download was incomplete. Try again.".into(),
            Mismatch::Checksum => {
                "The LibreOffice download failed verification. Nothing was installed.".into()
            }
        })
    }

    fn download(
        &self,
        url: &str,
        image: &Path,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), String> {
        let failed = || {
            "The LibreOffice download failed. Check your connection and free disk space, \
             then try again."
                .to_owned()
        };
        let file = File::create(image).map_err(|_| failed())?;
        let total = self.size;
        progress(Progress::Downloading { done: 0, total });
        // Give up after a minute below 1 KB/s; the overall cap allows slow links.
        let mut child = https_curl(&self.curl)
            .args(["--fail", "--speed-limit", "1024", "--speed-time", "60"])
            .args(["--max-time", "14400", "--max-filesize"])
            .arg(total.to_string())
            .args(["--url", url])
            .stdout(Stdio::from(file))
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| failed())?;
        let mut reported = 0;
        loop {
            let status = child.try_wait().map_err(|_| failed())?;
            let done = fs::metadata(image).map_or(reported, |metadata| metadata.len().min(total));
            if done != reported {
                reported = done;
                progress(Progress::Downloading { done, total });
            }
            match status {
                Some(status) if status.success() => return Ok(()),
                Some(_) => return Err(failed()),
                None => thread::sleep(Duration::from_millis(250)),
            }
        }
    }
}

struct Mounted<'a> {
    hdiutil: &'a Path,
    point: &'a Path,
}

impl Drop for Mounted<'_> {
    fn drop(&mut self) {
        let detach = |force: &[&str]| {
            succeeds(
                Command::new(self.hdiutil)
                    .arg("detach")
                    .arg(self.point)
                    .args(force),
            )
        };
        if !detach(&[]) && !detach(&["-force"]) {
            log::warn!("Could not detach the LibreOffice disk image.");
        }
    }
}

fn succeeds(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use sha2::{Digest, Sha256};

    use super::*;

    const PAYLOAD: &str = "disk image";

    /// Fake system tools in a temporary directory; nothing is downloaded.
    struct Fixture {
        root: TempDir,
        installer: Installer,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let log = root.path().join("calls.log");
            let tool = |name: &str, body: &str| {
                let path = root.path().join(name);
                let script = format!(
                    "#!/bin/sh\necho \"{name} $1\" >> '{}'\n{body}\n",
                    log.display()
                );
                fs::write(&path, script).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
                path
            };
            let work_root = root.path().join("work");
            fs::create_dir(&work_root).unwrap();
            let installer = Installer {
                curl: tool("curl", &format!("printf '{PAYLOAD}'")),
                hdiutil: tool("hdiutil", ""),
                ditto: tool(
                    "ditto",
                    "mkdir -p \"$2/Contents/MacOS\" && : > \"$2/Contents/MacOS/soffice\"",
                ),
                codesign: tool("codesign", ""),
                urls: vec![
                    "https://example.invalid/main.dmg".into(),
                    "https://example.invalid/archive.dmg".into(),
                ],
                size: PAYLOAD.len() as u64,
                sha256: format!("{:x}", Sha256::digest(PAYLOAD)),
                work_root,
                destinations: vec![
                    root.path().join("Applications"),
                    root.path().join("home/Applications"),
                ],
            };
            Self { root, installer }
        }

        fn fail(&self, tool: &str) {
            let path = self.root.path().join(tool);
            let script = fs::read_to_string(&path).unwrap();
            fs::write(path, format!("{script}exit 1\n")).unwrap();
        }

        /// Change only what the first source answers. The address is curl's last argument.
        fn first_source(&self, answer: &str) {
            let path = self.root.path().join("curl");
            let script = fs::read_to_string(&path).unwrap();
            let first = &self.installer.urls[0];
            let branch =
                format!("for url; do :; done\n[ \"$url\" = '{first}' ] && {{ {answer}; exit; }}\n");
            fs::write(
                path,
                script.replacen("printf", &format!("{branch}printf"), 1),
            )
            .unwrap();
        }

        fn install(&self) -> Result<(), String> {
            self.installer.install(&mut |_| {})
        }

        fn calls(&self) -> String {
            fs::read_to_string(self.root.path().join("calls.log")).unwrap_or_default()
        }

        fn entries(folder: &Path) -> Vec<String> {
            fs::read_dir(folder).map_or_else(
                |_| Vec::new(),
                |entries| {
                    entries
                        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                        .collect()
                },
            )
        }

        fn assert_nothing_left(&self) {
            assert!(Self::entries(&self.installer.work_root).is_empty());
            for folder in &self.installer.destinations {
                assert!(Self::entries(folder).is_empty());
            }
        }
    }

    #[test]
    fn installs_the_app_reports_progress_and_cleans_up() {
        let fixture = Fixture::new();
        let mut progress = Vec::new();
        fixture
            .installer
            .install(&mut |step| progress.push(step))
            .unwrap();
        let folder = &fixture.installer.destinations[0];
        assert_eq!(Fixture::entries(folder), [APP]);
        assert!(folder.join(APP).join("Contents/MacOS/soffice").is_file());
        assert!(Fixture::entries(&fixture.installer.work_root).is_empty());
        assert!(fixture.calls().contains("hdiutil detach"));
        let total = PAYLOAD.len() as u64;
        assert_eq!(
            progress,
            [
                Progress::Downloading { done: 0, total },
                Progress::Downloading { done: total, total },
                Progress::Verifying,
                Progress::Installing,
            ]
        );
    }

    #[test]
    fn a_wrong_hash_installs_nothing_and_never_opens_the_image() {
        let mut fixture = Fixture::new();
        fixture.installer.sha256 = "0".repeat(64);
        assert!(fixture.install().unwrap_err().contains("verification"));
        fixture.assert_nothing_left();
        assert!(!fixture.calls().contains("hdiutil"));
    }

    #[test]
    fn a_failed_download_installs_nothing() {
        let fixture = Fixture::new();
        fixture.fail("curl");
        let error = fixture.install().unwrap_err();
        assert!(error.contains("download failed") && !error.contains("GitHub"));
        fixture.assert_nothing_left();
    }

    #[test]
    fn uses_the_next_source_when_the_first_fails_or_sends_another_file() {
        for answer in ["false", "printf 'other file'", "printf 'an error page'"] {
            let fixture = Fixture::new();
            fixture.first_source(answer);
            fixture.install().unwrap();
            let folder = &fixture.installer.destinations[0];
            assert_eq!(Fixture::entries(folder), [APP], "{answer}");
            assert_eq!(fixture.calls().matches("curl ").count(), 2, "{answer}");
            assert!(Fixture::entries(&fixture.installer.work_root).is_empty());
        }
    }

    #[test]
    fn a_working_first_source_is_the_only_one_used() {
        let fixture = Fixture::new();
        fixture.install().unwrap();
        assert_eq!(fixture.calls().matches("curl ").count(), 1);
    }

    #[test]
    fn failures_after_download_leave_nothing_behind_and_detach() {
        for tool in ["hdiutil", "ditto", "codesign"] {
            let fixture = Fixture::new();
            fixture.fail(tool);
            assert!(fixture.install().is_err(), "{tool}");
            fixture.assert_nothing_left();
            assert!(fixture.calls().contains("hdiutil detach"), "{tool}");
        }
    }

    #[test]
    fn an_existing_app_is_left_untouched() {
        let fixture = Fixture::new();
        for folder in &fixture.installer.destinations {
            fs::create_dir_all(folder.join(APP)).unwrap();
            fs::write(folder.join(APP).join("keep"), "mine").unwrap();
        }
        assert!(fixture.install().is_err());
        assert!(fixture.calls().is_empty(), "nothing should be downloaded");
        for folder in &fixture.installer.destinations {
            assert_eq!(Fixture::entries(folder), [APP]);
            assert_eq!(fs::read(folder.join(APP).join("keep")).unwrap(), b"mine");
        }
    }

    #[test]
    fn falls_back_when_the_first_folder_is_unusable() {
        let mut fixture = Fixture::new();
        // A path below a file cannot be written by any user, including root.
        let file = fixture.root.path().join("file");
        fs::write(&file, "").unwrap();
        fixture.installer.destinations[0] = file.join("Applications");
        fixture.install().unwrap();
        assert_eq!(Fixture::entries(&fixture.installer.destinations[1]), [APP]);
    }

    #[test]
    fn only_one_install_runs_at_a_time() {
        let first = Running::claim().unwrap();
        assert!(Running::claim().is_err());
        drop(first);
        assert!(Running::claim().is_ok());
    }
}
