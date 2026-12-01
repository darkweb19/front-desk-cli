use std::process::Command;

#[test]
fn separate_invocations_record_and_list_the_same_activity() {
    let directory = tempfile::tempdir().unwrap();
    let cli = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_frontdesk-cli"));
        command.env("FRONTDESK_DATA_DIR", directory.path());
        command
    };

    let saved = cli()
        .args(["--", "Checked the service entrance"])
        .output()
        .unwrap();
    assert!(saved.status.success(), "{saved:?}");
    let listed = cli().arg("--list").output().unwrap();
    assert!(listed.status.success(), "{listed:?}");
    assert_eq!(saved.stdout, listed.stdout);
    assert!(
        String::from_utf8(listed.stdout)
            .unwrap()
            .contains("Checked the service entrance")
    );
}

#[test]
fn unknown_option_returns_an_error_without_creating_the_database() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_frontdesk-cli"))
        .env("FRONTDESK_DATA_DIR", directory.path())
        .arg("--typo")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("unknown option")
    );
    assert!(!directory.path().join("frontdesk.sqlite3").exists());
}
