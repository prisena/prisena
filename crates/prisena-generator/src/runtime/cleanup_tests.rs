use super::*;

#[test]
fn recursive_cleanup_stays_on_held_directory_after_its_name_is_replaced() {
    let parent = tempfile::tempdir().unwrap();
    let authorization = OutputDirectoryAuthorization::new(parent.path().into()).unwrap();
    let staging = StagingDirectory::create(authorization, "published").unwrap();
    fs::create_dir(staging.path.join("nested")).unwrap();
    fs::write(staging.path.join("nested/owned"), b"temporary").unwrap();
    let foreign = parent.path().join("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("precious"), b"do not delete").unwrap();
    let moved = parent.path().join("original-staging-moved");
    let outcome = staging.cleanup_after_validation(|| {
        fs::rename(&staging.path, &moved).unwrap();
        fs::rename(&foreign, &staging.path).unwrap();
    });
    assert!(outcome.is_err(), "replacement must remain explicit");
    assert_eq!(
        fs::read(staging.path.join("precious")).unwrap(),
        b"do not delete"
    );
    assert_eq!(
        fs::read_dir(&moved).unwrap().count(),
        0,
        "only the held owned directory was cleaned"
    );
}

#[test]
fn failure_after_mkdir_removes_the_still_empty_owned_directory() {
    let parent = tempfile::tempdir().unwrap();
    let authorization = OutputDirectoryAuthorization::new(parent.path().into()).unwrap();
    let outcome = StagingDirectory::create_with_open(authorization, "published", |_, _| {
        Err(GenerationError::new(
            "directoryUnavailable",
            "simulated descriptor exhaustion",
        ))
    });
    assert!(matches!(outcome, Err(error) if error.code == "directoryUnavailable"));
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn failure_after_mkdir_reports_cleanup_failure_for_a_replaced_directory() {
    let parent = tempfile::tempdir().unwrap();
    let authorization = OutputDirectoryAuthorization::new(parent.path().into()).unwrap();
    let outcome = StagingDirectory::create_with_open(authorization, "published", |handle, name| {
        rustix::fs::renameat(handle, name, handle, "moved").unwrap();
        rustix::fs::mkdirat(handle, name, Mode::from_raw_mode(0o700)).unwrap();
        Err(GenerationError::new(
            "directoryUnavailable",
            "simulated post-creation failure",
        ))
    });
    assert!(matches!(outcome, Err(error) if error.code == "cleanupFailed"));
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 2);
}

#[test]
fn cleanup_unlinks_nested_symlinks_without_following_them() {
    use std::os::unix::fs::symlink;
    let parent = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    fs::write(external.path().join("precious"), b"keep").unwrap();
    let staging = StagingDirectory::create(
        OutputDirectoryAuthorization::new(parent.path().into()).unwrap(),
        "published",
    )
    .unwrap();
    symlink(external.path(), staging.path.join("linked")).unwrap();
    staging.cleanup().unwrap();
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    assert_eq!(fs::read(external.path().join("precious")).unwrap(), b"keep");
}
