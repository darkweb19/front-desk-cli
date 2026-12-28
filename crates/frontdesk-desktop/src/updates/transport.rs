// Use the OS curl so HTTPS follows the machine's proxy and trust settings.
use std::ffi::OsStr;
use std::fs::File;
use std::process::{Command, Stdio};

fn curl(timeout: &str) -> Result<Command, String> {
    #[cfg(windows)]
    let binary = {
        let system_root =
            std::env::var_os("SystemRoot").ok_or("Windows system folder is unavailable.")?;
        std::path::PathBuf::from(system_root)
            .join("System32")
            .join("curl.exe")
    };
    #[cfg(not(windows))]
    let binary = "/usr/bin/curl";
    let mut command = https_curl(binary);
    command.args(["--max-time", timeout]);
    Ok(command)
}

/// The HTTPS-only curl flags every download shares. Callers add time limits.
pub(crate) fn https_curl(binary: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(binary);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
        .args([
            "--disable",
            "--globoff",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--user-agent",
            concat!("FrontDesk/", env!("CARGO_PKG_VERSION")),
        ])
        .stdin(Stdio::null());
    command
}

fn transfer_error() -> String {
    "Could not reach GitHub. Check your connection and that the system curl is available.".into()
}

pub(super) fn metadata(url: &str) -> Result<Option<Vec<u8>>, String> {
    metadata_with_timeout(url, "30")
}

pub(super) fn installed_release_metadata(url: &str) -> Result<Option<Vec<u8>>, String> {
    metadata_with_timeout(url, "8")
}

fn metadata_with_timeout(url: &str, timeout: &str) -> Result<Option<Vec<u8>>, String> {
    let output = curl(timeout)?
        .args([
            "--header",
            "Accept: application/vnd.github+json",
            "--max-filesize",
            "1048576",
            "--write-out",
            "\n%{http_code}",
            "--url",
            url,
        ])
        .output()
        .map_err(|_| transfer_error())?;
    if !output.status.success() {
        return Err(transfer_error());
    }
    let split = output
        .stdout
        .iter()
        .rposition(|byte| *byte == b'\n')
        .ok_or("GitHub returned an incomplete HTTP response.")?;
    match &output.stdout[split + 1..] {
        b"200" => Ok(Some(output.stdout[..split].to_vec())),
        b"404" => Ok(None),
        b"403" | b"429" => Err("GitHub limited the update request. Try again later.".into()),
        _ => Err("GitHub could not serve the update request. Try again later.".into()),
    }
}

pub(super) fn download(url: &str, expected_size: u64, file: File) -> Result<(), String> {
    let status = curl("300")?
        .arg("--fail")
        .arg("--max-filesize")
        .arg(expected_size.to_string())
        .args(["--url", url])
        .stdout(Stdio::from(file))
        .stderr(Stdio::null())
        .status()
        .map_err(|_| transfer_error())?;
    if !status.success() {
        return Err("Installer download failed. Check your connection and available disk space, then try again.".into());
    }
    Ok(())
}
