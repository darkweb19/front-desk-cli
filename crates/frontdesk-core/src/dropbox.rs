//! Locate the locally synced Dropbox reports folder without assuming a username.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::BaseDirs;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DropboxDiscoveryError {
    #[error(
        "Could not find Family Room in a local Dropbox folder. Connect Dropbox or choose the Daily Reports folder manually."
    )]
    NotFound,
    #[error(
        "More than one Dropbox reports folder was found. Choose the Daily Reports folder manually: {0:?}"
    )]
    Ambiguous(Vec<PathBuf>),
    #[error("Could not access the local Dropbox reports folder: {0}")]
    Io(#[from] io::Error),
}

/// Find the locally synced Daily Reports folder. Its Security Reports and
/// Daily Reports children may be created under an existing Dropbox Family Room
/// folder. A missing or ambiguous shared folder is never manufactured or guessed.
pub fn discover_daily_reports_root() -> Result<PathBuf, DropboxDiscoveryError> {
    let mut candidates = Vec::new();
    let mut info_files = Vec::new();
    if let Some(base) = BaseDirs::new() {
        let home = base.home_dir();
        candidates.push(home.join("Dropbox"));
        info_files.push(home.join(".dropbox").join("info.json"));
        info_files.push(home.join("Library/Application Support/Dropbox/info.json"));
        // Newer macOS Dropbox installations may be under CloudStorage.
        let cloud = home.join("Library/CloudStorage");
        if let Ok(entries) = fs::read_dir(cloud) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("Dropbox") {
                    candidates.push(entry.path());
                }
            }
        }
    }
    for variable in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(dir) = std::env::var_os(variable) {
            info_files.push(PathBuf::from(dir).join("Dropbox").join("info.json"));
        }
    }
    for info_file in info_files {
        if let Ok(contents) = fs::read(&info_file) {
            candidates.extend(dropbox_roots_from_info(&contents));
        }
    }
    discover_from_candidates(&candidates)
}

fn dropbox_roots_from_info(contents: &[u8]) -> Vec<PathBuf> {
    let Ok(serde_json::Value::Object(accounts)) = serde_json::from_slice(contents) else {
        return Vec::new();
    };
    accounts
        .values()
        .filter_map(|account| account.get("path").and_then(serde_json::Value::as_str))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

fn discover_from_candidates(candidates: &[PathBuf]) -> Result<PathBuf, DropboxDiscoveryError> {
    let mut families = Vec::new();
    let mut parents = Vec::new();
    for root in candidates {
        if !root.is_dir() {
            continue;
        }
        let Some(family) = matching_child(root, "Family Room")? else {
            continue;
        };
        if !family.is_dir() {
            continue;
        }
        let family = fs::canonicalize(family)?;
        if families.contains(&family) {
            continue;
        }
        if let Some(security) = matching_child(&family, "Security Reports")? {
            if !security.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    format!("{} must be a directory", security.display()),
                )
                .into());
            }
            let security = fs::canonicalize(security)?;
            if !parents.contains(&security) {
                parents.push(security);
            }
        }
        families.push(family);
    }
    // An existing Security Reports folder is stronger evidence than a bare
    // Family Room in another account. Never create anything if ambiguous.
    let parent = if parents.len() > 1 {
        return Err(DropboxDiscoveryError::Ambiguous(parents));
    } else if let Some(parent) = parents.pop() {
        parent
    } else if families.len() > 1 {
        return Err(DropboxDiscoveryError::Ambiguous(families));
    } else if let Some(family) = families.pop() {
        let parent = family.join("Security Reports");
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        if !parent.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                format!("{} must be a directory", parent.display()),
            )
            .into());
        }
        parent
    } else {
        return Err(DropboxDiscoveryError::NotFound);
    };
    let daily =
        matching_child(&parent, "Daily Reports")?.unwrap_or_else(|| parent.join("Daily Reports"));
    match fs::create_dir(&daily) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    if !daily.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} must be a directory", daily.display()),
        )
        .into());
    }
    Ok(daily)
}

fn matching_child(parent: &Path, name: &str) -> Result<Option<PathBuf>, DropboxDiscoveryError> {
    let mut matches = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
        {
            matches.push(entry.path());
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.pop()),
        _ => Err(DropboxDiscoveryError::Ambiguous(matches)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_custom_account_roots_and_ignores_invalid_info() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("custom dropbox");
        let second = directory.path().join("other dropbox");
        let info = serde_json::json!({
            "personal": {"path": first},
            "business": {"path": second},
            "bad": {"path": "relative"}
        })
        .to_string();
        let roots = dropbox_roots_from_info(info.as_bytes());
        assert_eq!(roots.len(), 2);
        assert!(roots.contains(&first));
        assert!(roots.contains(&second));
        assert!(dropbox_roots_from_info(b"not json").is_empty());
    }

    #[test]
    fn creates_only_daily_reports_beneath_the_existing_shared_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("custom Dropbox");
        let parent = root.join("Family Room").join("security Reports");
        fs::create_dir_all(&parent).unwrap();
        let daily = discover_from_candidates(&[root.clone(), root]).unwrap();
        assert_eq!(
            daily,
            fs::canonicalize(parent).unwrap().join("Daily Reports")
        );
        assert!(daily.is_dir());
        assert_eq!(
            discover_from_candidates(&[tmp.path().join("missing")])
                .unwrap_err()
                .to_string(),
            DropboxDiscoveryError::NotFound.to_string()
        );
        assert!(!tmp.path().join("missing").exists());
    }

    #[test]
    fn creates_missing_security_reports_under_a_single_family_room() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("custom Dropbox");
        let family = root.join("Family Room");
        fs::create_dir_all(&family).unwrap();
        let daily = discover_from_candidates(&[root]).unwrap();
        assert_eq!(
            daily,
            fs::canonicalize(family)
                .unwrap()
                .join("Security Reports/Daily Reports")
        );
        assert!(daily.is_dir());
    }

    #[test]
    fn prefers_existing_security_reports_to_a_second_family_room() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("one");
        let second = tmp.path().join("two");
        fs::create_dir_all(first.join("Family Room/Security Reports")).unwrap();
        fs::create_dir_all(second.join("Family Room")).unwrap();
        let daily = discover_from_candidates(&[first.clone(), second.clone()]).unwrap();
        assert_eq!(
            daily,
            fs::canonicalize(first.join("Family Room/Security Reports"))
                .unwrap()
                .join("Daily Reports")
        );
        assert!(!second.join("Family Room/Security Reports").exists());
    }

    #[test]
    fn refuses_to_create_security_reports_in_ambiguous_family_rooms() {
        let tmp = tempfile::tempdir().unwrap();
        let roots: Vec<_> = ["one", "two"]
            .iter()
            .map(|name| tmp.path().join(name))
            .collect();
        for root in &roots {
            fs::create_dir_all(root.join("Family Room")).unwrap();
        }
        assert!(matches!(
            discover_from_candidates(&roots),
            Err(DropboxDiscoveryError::Ambiguous(_))
        ));
        for root in roots {
            assert!(!root.join("Family Room/Security Reports").exists());
        }
    }

    #[test]
    fn refuses_ambiguous_accounts_without_creating_a_destination() {
        let tmp = tempfile::tempdir().unwrap();
        let roots: Vec<_> = ["one", "two"]
            .iter()
            .map(|name| tmp.path().join(name))
            .collect();
        for root in &roots {
            fs::create_dir_all(root.join("Family Room/Security Reports")).unwrap();
        }
        assert!(matches!(
            discover_from_candidates(&roots),
            Err(DropboxDiscoveryError::Ambiguous(_))
        ));
        for root in roots {
            assert!(
                !root
                    .join("Family Room/Security Reports/Daily Reports")
                    .exists()
            );
        }
    }
}
