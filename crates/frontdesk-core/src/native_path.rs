//! Paths stored in the database. They are local to the machine, so their native
//! path units are kept losslessly.

use std::path::{Path, PathBuf};

#[cfg(unix)]
pub(crate) fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

/// `None` unless `data` holds an absolute path.
#[cfg(unix)]
pub(crate) fn decode_path(data: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_vec(data));
    path.is_absolute().then_some(path)
}

#[cfg(windows)]
pub(crate) fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// `None` unless `data` holds an absolute path.
#[cfg(windows)]
pub(crate) fn decode_path(data: Vec<u8>) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let units = data.chunks_exact(2);
    if !units.remainder().is_empty() {
        return None;
    }
    let units: Vec<_> = units
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
    path.is_absolute().then_some(path)
}
