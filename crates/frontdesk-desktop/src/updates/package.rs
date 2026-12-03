use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::{channel, transport};

fn verify(path: &Path, size: u64, digest: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| format!("Could not read the installer: {e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() != size {
        return Err("The installer download was incomplete. Try again.".into());
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|e| format!("Could not verify the installer: {e}"))?;
    if format!("{:x}", hash.finalize()) != digest {
        return Err("Installer verification failed. Check for an update again.".into());
    }
    Ok(())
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
        return Ok(installer);
    }
    let temp = NamedTempFile::new_in(&directory)
        .map_err(|e| format!("Could not stage the installer: {e}"))?;
    let file = temp
        .reopen()
        .map_err(|e| format!("Could not write the installer: {e}"))?;
    transport::download(&channel::asset_url(revision, name), asset.size, file)?;
    verify(temp.path(), asset.size, digest)?;
    temp.persist(&installer)
        .map_err(|e| format!("Could not save verified installer: {e}"))?;
    Ok(installer)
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
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    };
    let status = Command::new(opener)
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
