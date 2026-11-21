use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn password(value: &str) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(value.as_bytes().to_vec())
}
fn fixture() -> (tempfile::TempDir, PathBuf, VaultOwner) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().canonicalize().unwrap().join("vault");
    let vault = VaultOwner::open(&path).unwrap();
    (root, path, vault)
}
fn current_db(directory: &Path) -> PathBuf {
    let m: Manifest =
        serde_json::from_slice(&fs::read(directory.join("current.json")).unwrap()).unwrap();
    directory.join(format!("database-{}.sqlite3", m.database))
}
fn files(directory: &Path, prefix: &str) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
        .collect()
}

#[test]
fn restart_locks_master_and_existing_job_copies_survive_soft_lock() {
    let (_root, path, mut vault) = fixture();
    assert_eq!(vault.status().state, VaultState::Uninitialized);
    vault
        .initialize(Some(password("synthetic master password")))
        .unwrap();
    vault
        .insert("binding.one", b"synthetic credential")
        .unwrap();
    let handed_to_job = vault.read("binding.one").unwrap().unwrap();
    vault.lock().unwrap();
    assert_eq!(vault.read("binding.one"), Err(VaultError::Locked));
    assert_eq!(handed_to_job.as_slice(), b"synthetic credential");
    drop(vault);
    let mut reopened = VaultOwner::open(&path).unwrap();
    assert_eq!(reopened.status().state, VaultState::Locked);
    reopened
        .unlock(password("synthetic master password"))
        .unwrap();
    assert_eq!(
        reopened.read("binding.one").unwrap().unwrap().as_slice(),
        b"synthetic credential"
    );
    let bytes = fs::read(current_db(&path)).unwrap();
    assert!(!bytes.starts_with(b"SQLite format 3"));
    assert!(
        !bytes
            .windows(b"synthetic credential".len())
            .any(|w| w == b"synthetic credential")
    );
}

#[test]
fn public_default_key_reopens_without_a_separate_key_file() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    vault
        .insert("binding.default", b"weak protection synthetic value")
        .unwrap();
    assert_eq!(vault.lock(), Err(VaultError::UnsupportedMode));
    drop(vault);
    let reopened = VaultOwner::open(&path).unwrap();
    assert_eq!(reopened.status().mode, Some(ProtectionMode::DefaultKey));
    assert_eq!(reopened.status().state, VaultState::Unlocked);
    assert!(reopened.read("binding.default").unwrap().is_some());
    // The published source constant, with the file alone, really decrypts it.
    let attacker = Database::open(
        &current_db(&path),
        Zeroizing::new(DEFAULT_KEY.to_vec()),
        &reopened.manifest.clone().unwrap(),
    )
    .unwrap();
    assert!(attacker.read("binding.default").unwrap().is_some());
}

#[test]
fn wrong_password_and_corruption_never_rewrite_the_database() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("valid synthetic master")))
        .unwrap();
    vault.insert("binding.one", b"synthetic secret").unwrap();
    vault.lock().unwrap();
    let database = current_db(&path);
    let before = fs::read(&database).unwrap();
    assert_eq!(
        vault.unlock(password("wrong master")),
        Err(VaultError::UnlockFailed)
    );
    assert_eq!(fs::read(&database).unwrap(), before);
    let mut corrupt = before;
    corrupt[100] ^= 1;
    fs::write(&database, &corrupt).unwrap();
    assert_eq!(
        vault.unlock(password("valid synthetic master")),
        Err(VaultError::UnlockFailed)
    );
    assert_eq!(fs::read(&database).unwrap(), corrupt);
    assert_eq!(vault.initialize(None), Err(VaultError::AlreadyInitialized));
}

#[test]
fn change_password_and_both_modes_preserve_records_and_delete_weak_predecessor() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    vault
        .insert("binding.rotate", b"synthetic rotating value")
        .unwrap();
    let weak = current_db(&path);
    vault
        .enable_master_password(password("first synthetic password"))
        .unwrap();
    assert!(!weak.exists());
    assert!(!vault.status().cleanup_required);
    assert_eq!(
        vault.use_default_key(password("wrong password")),
        Err(VaultError::UnlockFailed)
    );
    vault
        .change_password(
            password("first synthetic password"),
            password("second synthetic password"),
        )
        .unwrap();
    vault.lock().unwrap();
    assert_eq!(
        vault.unlock(password("first synthetic password")),
        Err(VaultError::UnlockFailed)
    );
    vault.unlock(password("second synthetic password")).unwrap();
    assert!(vault.read("binding.rotate").unwrap().is_some());
    vault
        .use_default_key(password("second synthetic password"))
        .unwrap();
    assert_eq!(vault.status().mode, Some(ProtectionMode::DefaultKey));
    assert_eq!(files(&path, "database-").len(), 1);
    assert!(files(&path, "archive-").is_empty());
    drop(vault);
    assert!(
        VaultOwner::open(&path)
            .unwrap()
            .read("binding.rotate")
            .unwrap()
            .is_some()
    );
}

#[test]
fn forgot_password_reset_archives_original_and_creates_empty_vault() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("old forgotten synthetic password")))
        .unwrap();
    vault
        .insert("binding.old", b"old synthetic credential")
        .unwrap();
    vault.lock().unwrap();
    let original = fs::read(current_db(&path)).unwrap();
    let old_manifest = vault.manifest.clone().unwrap();
    vault
        .reset(Some(password("new synthetic password")))
        .unwrap();
    assert_eq!(vault.read("binding.old").unwrap(), None);
    let archives = files(&path, "archive-");
    assert_eq!(archives.len(), 1);
    assert_eq!(fs::read(&archives[0]).unwrap(), original);
    let archived = Database::open(
        &archives[0],
        password("old forgotten synthetic password"),
        &old_manifest,
    )
    .unwrap();
    assert!(archived.read("binding.old").unwrap().is_some());
}

#[test]
fn second_owner_is_rejected_without_touching_existing_data() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    assert!(matches!(VaultOwner::open(&path), Err(VaultError::Busy)));
    drop(vault);
    assert!(VaultOwner::open(&path).is_ok());
}

#[test]
fn malformed_or_missing_manifest_never_initializes_over_existing_data() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    let original = fs::read(current_db(&path)).unwrap();
    drop(vault);
    fs::write(path.join("current.json"), b"invalid").unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::InvalidSchema)
    ));
    fs::remove_file(path.join("current.json")).unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::InvalidSchema)
    ));
    assert_eq!(fs::read(&files(&path, "database-")[0]).unwrap(), original);
}

#[test]
fn input_errors_are_bounded_and_do_not_include_secret_values() {
    let (_root, _path, mut vault) = fixture();
    assert_eq!(
        vault.initialize(Some(password(""))),
        Err(VaultError::InvalidPassword)
    );
    assert_eq!(
        vault.initialize(Some(Zeroizing::new(DEFAULT_KEY.to_vec()))),
        Err(VaultError::InvalidPassword)
    );
    assert_eq!(
        vault.initialize(Some(password(&format!("x'{}'", "a".repeat(64))))),
        Err(VaultError::InvalidPassword)
    );
    vault
        .initialize(Some(password("safe synthetic password")))
        .unwrap();
    assert_eq!(
        vault.insert("../secret", b"private"),
        Err(VaultError::InvalidBinding)
    );
    assert_eq!(
        vault.insert("binding.one", &[]),
        Err(VaultError::InvalidPayload)
    );
    assert_eq!(
        vault.insert("binding.one", &vec![0; MAX_PAYLOAD_BYTES + 1]),
        Err(VaultError::InvalidPayload)
    );
    vault.insert("binding.one", b"initial").unwrap();
    assert_eq!(
        vault.insert("binding.one", b"replacement"),
        Err(VaultError::DuplicateBinding)
    );
    assert_eq!(
        vault.read("binding.one").unwrap().unwrap().as_slice(),
        b"initial"
    );
    assert!(vault.delete("binding.one").unwrap());
    assert!(!vault.delete("binding.one").unwrap());
}

#[test]
fn manifest_mode_is_authenticated_inside_the_database() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic master")))
        .unwrap();
    drop(vault);
    let manifest_file = path.join("current.json");
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(&manifest_file).unwrap()).unwrap();
    manifest.mode = ProtectionMode::DefaultKey;
    fs::write(manifest_file, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::UnlockFailed)
    ));
}

#[cfg(unix)]
#[test]
fn filesystem_rejects_symlinks_hardlinks_and_loose_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    let database = current_db(&path);
    let real = path.join("kept.sqlite3");
    drop(vault);
    fs::rename(&database, &real).unwrap();
    symlink(&real, &database).unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::InvalidPath)
    ));
    fs::remove_file(&database).unwrap();
    fs::hard_link(&real, &database).unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::InvalidPath)
    ));
    fs::remove_file(&database).unwrap();
    fs::rename(&real, &database).unwrap();
    fs::set_permissions(&database, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
        VaultOwner::open(&path),
        Err(VaultError::InvalidPath)
    ));
    fs::set_permissions(&database, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(VaultOwner::open(&path).is_ok());
}

#[test]
fn interrupted_weak_staging_is_visible_and_removed_after_authenticating_current() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic master")))
        .unwrap();
    vault
        .insert("binding.secret", b"synthetic recovery credential")
        .unwrap();
    let name = vault.directory.reserve_database().unwrap();
    let stage_path = vault.directory.database_path(&name).unwrap();
    let mut abandoned = Database::create(
        &stage_path,
        Zeroizing::new(DEFAULT_KEY.to_vec()),
        &standalone_manifest(&stage_path, ProtectionMode::DefaultKey),
    )
    .unwrap();
    vault
        .database
        .as_ref()
        .unwrap()
        .copy_into(&mut abandoned)
        .unwrap();
    drop(abandoned);
    drop(vault); // simulates termination after writing stage, before publishing
    let mut recovered = VaultOwner::open(&path).unwrap();
    assert!(recovered.status().cleanup_required);
    assert_eq!(
        recovered.status().mode,
        Some(ProtectionMode::MasterPassword)
    );
    assert_eq!(recovered.retry_cleanup(), Err(VaultError::Locked));
    recovered.unlock(password("synthetic master")).unwrap();
    assert!(!stage_path.exists());
    assert!(!recovered.status().cleanup_required);
    assert!(recovered.read("binding.secret").unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn interrupted_reset_archive_finishes_orphan_journal_on_retry() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    let old_name = vault.manifest.as_ref().unwrap().database.clone();
    vault.reset(None).unwrap();
    let journal = path.join(format!("database-{old_name}.sqlite3-journal"));
    fs::write(&journal, b"synthetic interrupted rollback journal").unwrap();
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(vault.status().cleanup_required);
    vault.retry_cleanup().unwrap();
    assert!(!journal.exists());
    assert!(
        path.join(format!("archive-{old_name}.sqlite3-journal"))
            .exists()
    );
    assert!(!vault.status().cleanup_required);
}

#[cfg(unix)]
#[test]
fn failed_stage_preserves_original_key_and_bytes() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic original master")))
        .unwrap();
    vault
        .insert("binding.one", b"synthetic protected credential")
        .unwrap();
    let original = fs::read(current_db(&path)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(
        vault
            .change_password(
                password("synthetic original master"),
                password("synthetic new master")
            )
            .is_err()
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(fs::read(current_db(&path)).unwrap(), original);
    vault.lock().unwrap();
    vault.unlock(password("synthetic original master")).unwrap();
    assert!(vault.read("binding.one").unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn replacing_an_open_database_invalidates_the_live_owner() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    vault.insert("binding.one", b"synthetic original").unwrap();
    let current = current_db(&path);
    let retained = path.join("replaced-original.sqlite3");
    fs::rename(&current, &retained).unwrap();
    fs::copy(&retained, &current).unwrap();
    fs::set_permissions(&current, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(vault.read("binding.one"), Err(VaultError::InvalidPath));
    assert_eq!(
        vault.insert("binding.two", b"synthetic stale"),
        Err(VaultError::InvalidPath)
    );
    fs::remove_file(&current).unwrap();
    fs::rename(&retained, &current).unwrap();
    assert!(vault.read("binding.one").unwrap().is_some());
}

pub(crate) fn standalone_manifest(path: &Path, mode: ProtectionMode) -> Manifest {
    let database = path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .trim_start_matches("database-")
        .trim_end_matches(".sqlite3")
        .to_owned();
    Manifest {
        version: 1,
        mode,
        database,
        previous: None,
        archive_unselected: false,
    }
}

#[test]
fn wrong_current_password_does_not_change_an_already_unlocked_vault() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic correct current password")))
        .unwrap();
    vault
        .insert("binding.keep", b"synthetic keep value")
        .unwrap();
    let original_db = fs::read(current_db(&path)).unwrap();
    let original_manifest = fs::read(path.join("current.json")).unwrap();
    assert_eq!(
        vault.change_password(
            password("synthetic wrong current"),
            password("synthetic proposed")
        ),
        Err(VaultError::UnlockFailed)
    );
    assert_eq!(
        vault.use_default_key(password("synthetic wrong current")),
        Err(VaultError::UnlockFailed)
    );
    assert_eq!(vault.status().state, VaultState::Unlocked);
    assert!(vault.read("binding.keep").unwrap().is_some());
    assert_eq!(fs::read(current_db(&path)).unwrap(), original_db);
    assert_eq!(
        fs::read(path.join("current.json")).unwrap(),
        original_manifest
    );
}

#[test]
fn live_manifest_edits_stop_reads_and_mutations_instead_of_overwriting_external_state() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    vault
        .insert("binding.keep", b"synthetic keep value")
        .unwrap();
    let original_manifest = fs::read(path.join("current.json")).unwrap();
    let mut changed = vault.manifest.clone().unwrap();
    changed.archive_unselected = true;
    let changed_bytes = serde_json::to_vec(&changed).unwrap();
    fs::write(path.join("current.json"), &changed_bytes).unwrap();
    assert_eq!(vault.read("binding.keep"), Err(VaultError::InvalidPath));
    assert_eq!(vault.reset(None), Err(VaultError::InvalidPath));
    assert_eq!(vault.status().state, VaultState::Locked);
    assert!(vault.status().cleanup_required);
    assert_eq!(fs::read(path.join("current.json")).unwrap(), changed_bytes);
    fs::write(path.join("current.json"), original_manifest).unwrap();
    assert!(vault.read("binding.keep").unwrap().is_some());
}

#[test]
fn tampered_cleanup_metadata_cannot_authorize_deleting_another_database() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic protected master")))
        .unwrap();
    let orphan_name = vault.directory.reserve_database().unwrap();
    let orphan = vault.directory.database_path(&orphan_name).unwrap();
    fs::write(
        &orphan,
        b"synthetic file that must survive metadata tampering",
    )
    .unwrap();
    let mut changed = vault.manifest.clone().unwrap();
    changed.previous = Some(Previous {
        database: orphan_name,
        archive: false,
    });
    drop(vault);
    fs::write(
        path.join("current.json"),
        serde_json::to_vec(&changed).unwrap(),
    )
    .unwrap();
    let mut reopened = VaultOwner::open(&path).unwrap();
    assert_eq!(
        reopened.unlock(password("synthetic protected master")),
        Err(VaultError::InvalidSchema)
    );
    assert_eq!(
        fs::read(orphan).unwrap(),
        b"synthetic file that must survive metadata tampering"
    );
}

#[test]
fn reset_of_locked_vault_archives_all_old_files_without_trusting_old_cleanup_metadata() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic forgotten master")))
        .unwrap();
    vault.insert("binding.old", b"synthetic old value").unwrap();
    let original = fs::read(current_db(&path)).unwrap();
    let orphan_name = vault.directory.reserve_database().unwrap();
    let orphan = vault.directory.database_path(&orphan_name).unwrap();
    fs::write(&orphan, b"synthetic incomplete transition").unwrap();
    let mut changed = vault.manifest.clone().unwrap();
    changed.previous = Some(Previous {
        database: orphan_name.clone(),
        archive: false,
    });
    drop(vault);
    fs::write(
        path.join("current.json"),
        serde_json::to_vec(&changed).unwrap(),
    )
    .unwrap();
    let mut reopened = VaultOwner::open(&path).unwrap();
    reopened.reset(None).unwrap();
    assert_eq!(reopened.read("binding.old").unwrap(), None);
    assert_eq!(
        fs::read(path.join(format!("archive-{orphan_name}.sqlite3"))).unwrap(),
        b"synthetic incomplete transition"
    );
    assert!(
        files(&path, "archive-")
            .iter()
            .any(|p| fs::read(p).unwrap() == original)
    );
}

#[test]
fn indeterminate_manifest_sync_freezes_owner_and_reload_recovers_published_key() {
    let (_root, path, mut vault) = fixture();
    vault
        .initialize(Some(password("synthetic original master")))
        .unwrap();
    vault
        .insert("binding.keep", b"synthetic durable value")
        .unwrap();
    vault.directory.fail_after_manifest_rename.set(true);
    assert_eq!(
        vault.change_password(
            password("synthetic original master"),
            password("synthetic new master")
        ),
        Err(VaultError::CommitIndeterminate)
    );
    assert_eq!(
        vault.read("binding.keep"),
        Err(VaultError::CommitIndeterminate)
    );
    assert_eq!(vault.reset(None), Err(VaultError::CommitIndeterminate));
    assert!(vault.status().cleanup_required);
    assert_eq!(files(&path, "database-").len(), 2);
    drop(vault);
    let mut reopened = VaultOwner::open(&path).unwrap();
    assert_eq!(
        reopened.unlock(password("synthetic original master")),
        Err(VaultError::UnlockFailed)
    );
    reopened.unlock(password("synthetic new master")).unwrap();
    assert!(reopened.read("binding.keep").unwrap().is_some());
    assert_eq!(files(&path, "database-").len(), 1);
}

#[test]
fn failed_cleanup_sync_remains_visible_even_after_old_file_unlink() {
    let (_root, path, mut vault) = fixture();
    vault.initialize(None).unwrap();
    vault
        .insert("binding.keep", b"synthetic protected value")
        .unwrap();
    vault.directory.fail_cleanup_sync.set(true);
    assert_eq!(
        vault.enable_master_password(password("synthetic strong master")),
        Err(VaultError::CleanupRequired)
    );
    assert_eq!(files(&path, "database-").len(), 1);
    assert_eq!(vault.status().mode, Some(ProtectionMode::MasterPassword));
    assert!(vault.status().cleanup_required);
    assert!(vault.read("binding.keep").unwrap().is_some());
    vault.retry_cleanup().unwrap();
    assert!(!vault.status().cleanup_required);
}

#[test]
fn initialization_rechecks_for_orphan_files_added_after_owner_open() {
    let (_root, path, mut vault) = fixture();
    let original = path.join("preexisting-backup.sqlite3");
    fs::write(&original, b"synthetic preexisting backup").unwrap();
    assert_eq!(vault.initialize(None), Err(VaultError::InvalidSchema));
    assert!(!path.join("current.json").exists());
    assert_eq!(fs::read(original).unwrap(), b"synthetic preexisting backup");
}
