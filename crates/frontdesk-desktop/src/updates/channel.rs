use serde::Deserialize;

const REPOSITORY: &str = "darkweb19/front-desk-cli";
pub(super) const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

pub(super) fn main_ref_url() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/git/ref/heads/main")
}

pub(super) fn release_url(revision: &str) -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases/tags/desktop-main-{revision}")
}

pub(super) fn asset_url(revision: &str, name: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/desktop-main-{revision}/{name}")
}

fn lowercase_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Deserialize)]
struct GitRef {
    #[serde(rename = "ref")]
    name: String,
    object: GitObject,
}

#[derive(Deserialize)]
struct GitObject {
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

pub(super) fn main_revision(json: &[u8]) -> Result<String, String> {
    let reference: GitRef = serde_json::from_slice(json)
        .map_err(|_| "GitHub returned an unreadable main reference.")?;
    if reference.name != "refs/heads/main"
        || reference.object.kind != "commit"
        || !lowercase_hex(&reference.object.sha, 40)
    {
        return Err("GitHub returned an invalid main revision.".into());
    }
    Ok(reference.object.sha)
}

pub(super) fn installer_name() -> Result<&'static str, String> {
    use std::env::consts::{ARCH, OS};
    match (OS, ARCH) {
        ("windows", "x86_64") => Ok("frontdesk-x86_64-pc-windows-msvc-setup.exe"),
        ("macos", "x86_64") => Ok("frontdesk-x86_64-apple-darwin.dmg"),
        ("macos", "aarch64") => Ok("frontdesk-aarch64-apple-darwin.dmg"),
        ("linux", "x86_64") => Ok("frontdesk-x86_64-unknown-linux-gnu.deb"),
        ("linux", "aarch64") => Ok("frontdesk-aarch64-unknown-linux-gnu.deb"),
        _ => Err(format!(
            "There is no FrontDesk installer for {OS} on {ARCH}."
        )),
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
pub(super) struct Asset {
    name: String,
    state: String,
    pub size: u64,
    digest: Option<String>,
}

impl Asset {
    pub(super) fn checksum(&self) -> Result<&str, String> {
        self.digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| lowercase_hex(s, 64))
            .ok_or_else(|| "GitHub has no valid SHA-256 digest for this installer.".into())
    }
}

pub(super) fn installer(json: &[u8], revision: &str, name: &str) -> Result<Asset, String> {
    let release: Release =
        serde_json::from_slice(json).map_err(|_| "GitHub returned unreadable release metadata.")?;
    if release.draft || release.tag_name != format!("desktop-main-{revision}") {
        return Err("The published installer does not match the requested main revision.".into());
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name && a.state == "uploaded")
        .ok_or_else(|| "This release has no installer for your platform.".to_string())?;
    if !(1..=MAX_INSTALLER_BYTES).contains(&asset.size) {
        return Err("The published installer has an unexpected size.".into());
    }
    asset.checksum()?;
    Ok(asset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_expected_branch_and_a_full_commit_are_accepted() {
        let revision = "a".repeat(40);
        let mut reference =
            json!({"ref":"refs/heads/main","object":{"type":"commit","sha":revision}});
        assert_eq!(
            main_revision(reference.to_string().as_bytes()).unwrap(),
            revision
        );
        reference["object"]["sha"] = json!("../tag");
        assert!(main_revision(reference.to_string().as_bytes()).is_err());
        reference["object"]["sha"] = json!(revision);
        reference["ref"] = json!("refs/heads/other");
        assert!(main_revision(reference.to_string().as_bytes()).is_err());
    }

    #[test]
    fn package_must_belong_to_the_selected_commit_and_have_a_digest() {
        let revision = "b".repeat(40);
        let hash = "0".repeat(64);
        let mut release = json!({"tag_name":format!("desktop-main-{revision}"),"draft":false,
            "assets":[{"name":"setup","state":"uploaded","size":199,"digest":format!("sha256:{hash}")}]});
        let parse =
            |data: &serde_json::Value| installer(data.to_string().as_bytes(), &revision, "setup");
        assert_eq!(parse(&release).unwrap().checksum().unwrap(), hash);
        assert!(installer(release.to_string().as_bytes(), &revision, "other").is_err());
        release["tag_name"] = json!("v0.1.0");
        assert!(parse(&release).is_err());
        release["tag_name"] = json!(format!("desktop-main-{revision}"));
        release["assets"][0]["digest"] = json!(null);
        assert!(parse(&release).is_err());
    }
}
