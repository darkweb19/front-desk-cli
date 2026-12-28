use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::{channel, transport};

pub(crate) enum Mismatch {
    Io(io::Error),
    Size,
    Checksum,
}

/// Compare a downloaded file with its expected size and SHA-256.
pub(crate) fn check_file(path: &Path, size: u64, digest: &str) -> Result<(), Mismatch> {
    let mut file = File::open(path).map_err(Mismatch::Io)?;
    if file.metadata().map_err(Mismatch::Io)?.len() != size {
        return Err(Mismatch::Size);
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(Mismatch::Io)?;
    if format!("{:x}", hash.finalize()) != digest {
        return Err(Mismatch::Checksum);
    }
    Ok(())
}

fn verify(path: &Path, size: u64, digest: &str) -> Result<(), String> {
    check_file(path, size, digest).map_err(|mismatch| match mismatch {
        Mismatch::Io(error) => format!("Could not verify the installer: {error}"),
        Mismatch::Size => "The installer download was incomplete. Try again.".into(),
        Mismatch::Checksum => "Installer verification failed. Check for an update again.".into(),
    })
}

pub(super) fn stage(
    cache: &Path,
    revision: &str,
    name: &str,
    asset: &channel::Asset,
) -> Result<PathBuf, String> {
    let directory = cache.join("updates").join(revision);
    std::fs::create_dir_all(&directory)
        .map_err(|e| format!("Could not create the update folder: {e}"))?;
    let installer = directory.join(name);
    let digest = asset.checksum()?;
    if installer.exists() && verify(&installer, asset.size, digest).is_ok() {
        mark_download(&installer)?;
        return Ok(installer);
    }
    let temp = NamedTempFile::new_in(&directory)
        .map_err(|e| format!("Could not stage the installer: {e}"))?;
    let file = temp
        .reopen()
        .map_err(|e| format!("Could not write the installer: {e}"))?;
    transport::download(&channel::asset_url(revision, name), asset.size, file)?;
    verify(temp.path(), asset.size, digest)?;
    mark_download(temp.path())?;
    temp.persist(&installer)
        .map_err(|e| format!("Could not save verified installer: {e}"))?;
    Ok(installer)
}

// Carry download provenance through the atomic rename so OS installer checks still apply.
#[cfg(windows)]
fn mark_download(path: &Path) -> Result<(), String> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n")
        .map_err(|e| format!("Could not mark the installer as an Internet download: {e}"))
}

#[cfg(target_os = "macos")]
fn mark_download(path: &Path) -> Result<(), String> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let status = std::process::Command::new("/usr/bin/xattr")
        .args([
            "-w",
            "com.apple.quarantine",
            &format!("0081;{timestamp:x};FrontDesk;"),
        ])
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Could not mark the installer for Gatekeeper verification.".into());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn mark_download(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub(super) fn open(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    // ShellExecute honors the NSIS installer's requested execution level and UAC.
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            verb: *const u16,
            file: *const u16,
            args: *const u16,
            cwd: *const u16,
            show: i32,
        ) -> isize;
    }
    let null = std::ptr::null();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe { ShellExecuteW(0, null, file.as_ptr(), null, null, 1) };
    if result <= 32 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn open(path: &Path) -> io::Result<()> {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut opener = Command::new("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let mut opener = {
        // GIO hands the file to its registered desktop application and returns.
        let mut gio = Command::new("/usr/bin/gio");
        gio.arg("open");
        gio
    };
    let status = opener
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(io::Error::other("The package opener returned an error."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_rejects_truncated_and_modified_packages() {
        let temp = NamedTempFile::new().unwrap();
        let digest = format!("{:x}", Sha256::digest(b"new"));
        std::fs::write(temp.path(), b"new").unwrap();
        assert!(verify(temp.path(), 3, &digest).is_ok());
        assert!(verify(temp.path(), 4, &digest).is_err());
        std::fs::write(temp.path(), b"old").unwrap();
        assert!(verify(temp.path(), 3, &digest).is_err());
    }
}
