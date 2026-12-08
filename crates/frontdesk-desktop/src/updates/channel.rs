use serde::Deserialize;

const REPOSITORY: &str = "darkweb19/front-desk-cli";
pub(super) const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

pub(super) fn latest_release_url() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases/latest")
}

pub(super) fn installed_release_url(revision: &str) -> Option<String> {
    if !lowercase_hex(revision, 40) {
        return None;
    }
    Some(format!(
        "https://api.github.com/repos/{REPOSITORY}/releases/tags/desktop-main-{revision}"
    ))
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
    target_commitish: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct ReleaseIdentity {
    tag_name: String,
    target_commitish: String,
    draft: bool,
    prerelease: bool,
    name: String,
}

/// A release title is assigned after packaging, so resolve it for the
/// installed commit rather than using the potentially newer Latest release.
pub(super) fn installed_release_title(json: &[u8], revision: &str) -> Option<String> {
    if !lowercase_hex(revision, 40) {
        return None;
    }
    let release: ReleaseIdentity = serde_json::from_slice(json).ok()?;
    if release.tag_name != format!("desktop-main-{revision}")
        || release.target_commitish != revision
        || release.draft
        || release.prerelease
        || !is_release_title(&release.name)
    {
        return None;
    }
    Some(release.name)
}

fn is_release_title(title: &str) -> bool {
    if title.len() > 80 {
        return false;
    }
    let Some(version) = title.strip_prefix("FrontDesk ") else {
        return false;
    };
    let version = version.strip_prefix('v').unwrap_or(version);
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

#[derive(Clone, Deserialize)]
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

pub(super) struct LatestRelease {
    pub(super) revision: String,
    assets: Vec<Asset>,
}

/// GitHub `/releases/latest` can still point at an older FrontDesk stable or
/// legacy `tm` release during the channel migration. Return `None` for those
/// tags so the caller can show a gentle no-update message.
pub(super) fn latest_release(json: &[u8]) -> Result<Option<LatestRelease>, String> {
    let release: Release =
        serde_json::from_slice(json).map_err(|_| "GitHub returned unreadable release metadata.")?;
    let Some(revision) = release.tag_name.strip_prefix("desktop-main-") else {
        return Ok(None);
    };
    if !lowercase_hex(revision, 40) {
        return Err("GitHub returned an invalid FrontDesk main release tag.".into());
    }
    if release.draft || release.prerelease || release.target_commitish != revision {
        return Err(
            "GitHub returned a FrontDesk release with an unexpected target or status.".into(),
        );
    }
    Ok(Some(LatestRelease {
        revision: revision.to_owned(),
        assets: release.assets,
    }))
}

pub(super) fn installer(release: &LatestRelease, name: &str) -> Result<Option<Asset>, String> {
    let mut matches = release.assets.iter().filter(|asset| asset.name == name);
    let Some(asset) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err("GitHub returned duplicate installers for this platform.".into());
    }
    if asset.state != "uploaded" {
        return Ok(None);
    }
    if !(1..=MAX_INSTALLER_BYTES).contains(&asset.size) {
        return Err("The published installer has an unexpected size.".into());
    }
    asset.checksum()?;
    Ok(Some(asset.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(revision: &str, assets: serde_json::Value) -> serde_json::Value {
        json!({
            "tag_name": format!("desktop-main-{revision}"),
            "target_commitish": revision,
            "draft": false,
            "prerelease": false,
            "assets": assets,
        })
    }

    #[test]
    fn only_stable_full_sha_frontdesk_latest_releases_are_accepted() {
        assert_eq!(
            latest_release_url(),
            "https://api.github.com/repos/darkweb19/front-desk-cli/releases/latest"
        );
        let revision = "a".repeat(40);
        let latest = release(&revision, json!([]));
        let parsed = latest_release(latest.to_string().as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(parsed.revision, revision);

        for legacy_tag in ["frontdesk-v0.1.0", "v1.2.3"] {
            let legacy = json!({
                "tag_name": legacy_tag,
                "target_commitish": "main",
                "draft": false,
                "prerelease": false,
                "assets": []
            });
            assert!(
                latest_release(legacy.to_string().as_bytes())
                    .unwrap()
                    .is_none()
            );
        }

        let invalid_tag = json!({
            "tag_name": "desktop-main-not-a-full-sha",
            "target_commitish": "main",
            "draft": false,
            "prerelease": false,
            "assets": []
        });
        assert!(latest_release(invalid_tag.to_string().as_bytes()).is_err());
    }

    #[test]
    fn frontdesk_latest_release_must_be_stable_and_target_its_tag_commit() {
        let revision = "b".repeat(40);
        let mut latest = release(&revision, json!([]));
        latest["target_commitish"] = json!("main");
        assert!(latest_release(latest.to_string().as_bytes()).is_err());
        latest = release(&revision, json!([]));
        latest["prerelease"] = json!(true);
        assert!(latest_release(latest.to_string().as_bytes()).is_err());
        latest = release(&revision, json!([]));
        latest["draft"] = json!(true);
        assert!(latest_release(latest.to_string().as_bytes()).is_err());
    }

    #[test]
    fn installed_title_belongs_to_the_exact_published_commit() {
        let revision = "a".repeat(40);
        let mut installed = release(&revision, json!([]));
        installed["name"] = json!("FrontDesk v0.2.3");
        assert_eq!(
            installed_release_url(&revision).unwrap(),
            format!(
                "https://api.github.com/repos/darkweb19/front-desk-cli/releases/tags/desktop-main-{revision}"
            )
        );
        assert_eq!(
            installed_release_title(installed.to_string().as_bytes(), &revision).as_deref(),
            Some("FrontDesk v0.2.3")
        );

        // Another release can be Latest, but its title must never identify
        // this older binary. A failed check simply preserves the fallback.
        let other_revision = "b".repeat(40);
        assert!(
            installed_release_title(installed.to_string().as_bytes(), &other_revision).is_none()
        );
        assert!(installed_release_url("not-a-full-commit").is_none());
        assert!(installed_release_url(&"A".repeat(40)).is_none());

        for (field, value) in [
            ("target_commitish", json!(other_revision)),
            ("draft", json!(true)),
            ("prerelease", json!(true)),
            ("name", json!("FrontDesk v0.2.3\nUnexpected")),
            ("name", json!(null)),
        ] {
            let mut invalid = installed.clone();
            invalid[field] = value;
            assert!(installed_release_title(invalid.to_string().as_bytes(), &revision).is_none());
        }
        assert!(installed_release_title(b"not json", &revision).is_none());
    }

    #[test]
    fn installer_must_match_latest_platform_and_have_a_digest() {
        let revision = "b".repeat(40);
        let hash = "0".repeat(64);
        let asset =
            json!({"name":"setup","state":"uploaded","size":199,"digest":format!("sha256:{hash}")});
        let latest = latest_release(release(&revision, json!([asset])).to_string().as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(
            installer(&latest, "setup")
                .unwrap()
                .unwrap()
                .checksum()
                .unwrap(),
            hash
        );
        assert!(installer(&latest, "other").unwrap().is_none());

        let incomplete = json!({"name":"setup","state":"new_upload","size":199,"digest":format!("sha256:{hash}")});
        let latest = latest_release(
            release(&revision, json!([incomplete]))
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .unwrap();
        assert!(installer(&latest, "setup").unwrap().is_none());

        let missing_digest = json!({"name":"setup","state":"uploaded","size":199,"digest":null});
        let latest = latest_release(
            release(&revision, json!([missing_digest]))
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .unwrap();
        assert!(installer(&latest, "setup").is_err());

        let duplicate = json!([asset.clone(), asset]);
        let latest = latest_release(release(&revision, duplicate).to_string().as_bytes())
            .unwrap()
            .unwrap();
        assert!(installer(&latest, "setup").is_err());

        let oversized = json!({"name":"setup","state":"uploaded","size":MAX_INSTALLER_BYTES + 1,"digest":format!("sha256:{hash}")});
        let latest = latest_release(
            release(&revision, json!([oversized]))
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .unwrap();
        assert!(installer(&latest, "setup").is_err());
    }
}
