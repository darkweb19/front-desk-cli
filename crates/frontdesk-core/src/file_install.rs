use std::fs::{self, File};
use std::io;
use std::path::Path;

/// Install a complete, previously validated artifact under a new filename.
///
/// The destination directory must already exist. The filesystem must support
/// hard links. An existing destination yields `ErrorKind::AlreadyExists`.
pub fn install_new_file(source: &Path, destination: &Path) -> io::Result<()> {
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut source = File::open(source)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".frontdesk-")
        .tempfile_in(parent)?;
    io::copy(&mut source, staged.as_file_mut())?;
    staged.as_file().sync_all()?;

    // Close the writable handle first. Linking the completed file creates the
    // final name in one step. TempPath removes the staging name on return.
    let staged = staged.into_temp_path();
    fs::hard_link(&staged, destination)
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    #[test]
    fn installs_complete_bytes_and_removes_the_staging_name() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.pdf");
        let destination = directory.path().join("destination.pdf");
        let content = vec![42; 1024 * 1024];
        fs::write(&source, &content).unwrap();

        install_new_file(&source, &destination).unwrap();

        assert_eq!(fs::read(&destination).unwrap(), content);
        assert_eq!(fs::read(&source).unwrap(), content);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn existing_destination_is_preserved() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.pdf");
        let destination = directory.path().join("destination.pdf");
        fs::write(&source, "new document").unwrap();
        fs::write(&destination, "existing document").unwrap();

        let error = install_new_file(&source, &destination).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            "existing document"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn simultaneous_installs_only_publish_one_document() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.pdf");
        let second = directory.path().join("second.pdf");
        let destination = directory.path().join("destination.pdf");
        fs::write(&first, "first document").unwrap();
        fs::write(&second, "second document").unwrap();

        let ready = Barrier::new(2);
        let install = |source: &Path| {
            ready.wait();
            install_new_file(source, &destination)
        };
        let outcomes = std::thread::scope(|scope| {
            let first = scope.spawn(|| install(&first));
            let second = scope.spawn(|| install(&second));
            (first.join().unwrap(), second.join().unwrap())
        });

        let (expected, failure) = match outcomes {
            (Ok(()), Err(error)) => ("first document", error),
            (Err(error), Ok(())) => ("second document", error),
            unexpected => panic!("expected one install and one conflict: {unexpected:?}"),
        };
        assert_eq!(failure.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&destination).unwrap(), expected);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    }
}
