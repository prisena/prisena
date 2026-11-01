//! Coordinator-only component check against the already owned HD-8 fixture.
//! It is ignored by default and is not native vault/UI or application acceptance.
//! No fixture setup, credential path or bytes enter diagnostics or a WebView.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use super::super::supervisor::process::{
    DriverJoinOutcome, DriverTaskQualification, HdfsProcessDriver,
};
use super::*;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "coordinator only: start HD-8 browse fixture outside the sandbox; set PRISENA_HDFS_HD1_FIXTURE=1"]
fn hdfs_hd1_owned_fixture_check() {
    let host_runtime = super::super::supervisor::process::HdfsHostRuntime::new().unwrap();
    host_runtime
        .block_on(async {
            assert_eq!(
                std::env::var("PRISENA_HDFS_HD1_FIXTURE").ok().as_deref(),
                Some("1"),
                "explicit owned-fixture opt-in required"
            );
            let client = match std::env::var("PRISENA_HDFS_HD1_CLIENT").ok().as_deref() {
                None | Some("alice") => "alice",
                Some("bob") => "bob",
                _ => panic!("unsupported owned-fixture client selection"),
            };
            let expected = match std::env::var("PRISENA_HDFS_HD1_EXPECT").ok().as_deref() {
                None | Some("success") => None,
                Some("authentication") => Some(HdfsFailureClass::Authentication),
                Some("environmentPolicy") => Some(HdfsFailureClass::EnvironmentPolicy),
                Some("protection") => Some(HdfsFailureClass::Protection),
                Some("network") => Some(HdfsFailureClass::Network),
                _ => panic!("unsupported owned-fixture expected class"),
            };
            let mut fixture = Fixture::with_kdc_ports(&[18088]);
            fixture.authority.credential_now = Arc::new(SystemTime::now);
            // Test-only native adapter. The live application still uses the vault; no
            // environment/file credential source is added to the production resolver.
            let store = NativeCredentialStore::new(
                |_, _| async { Ok(()) },
                |_| async { Err(NativeCredentialStoreError::Unavailable) },
                |_| async { Ok(()) },
            )
            .with_hdfs_read(move |hold| async move {
                // The original64KiB hold pays the envelope; the simultaneously live
                // bounded raw keytab has an independent original Kerberos payment.
                let raw_payment = hold
                    .fixture_account()
                    .reserve_kerberos_owned(crate::hdfs_credential::MAX_HDFS_KEYTAB_BYTES + 1)
                    .map_err(|_| NativeCredentialStoreError::Unavailable)?;
                tokio::task::spawn_blocking(move || {
                    let _raw_payment = raw_payment;
                    let result = (|| {
                        if !hold.may_read() {
                            return Err(NativeCredentialStoreError::Unavailable);
                        }
                        let path = match client {
                            "alice" => "/private/tmp/prisena-hdfs-acceptance/keytabs/alice.keytab",
                            _ => "/private/tmp/prisena-hdfs-acceptance/keytabs/bob.keytab",
                        };
                        let maximum = crate::hdfs_credential::MAX_HDFS_KEYTAB_BYTES + 1;
                        let mut raw = Zeroizing::new(Vec::new());
                        raw.try_reserve_exact(maximum)
                            .map_err(|_| NativeCredentialStoreError::Unavailable)?;
                        open_fixture_keytab(Path::new(path))?
                            .take(
                                u64::try_from(maximum)
                                    .map_err(|_| NativeCredentialStoreError::Unavailable)?,
                            )
                            .read_to_end(&mut raw)
                            .map_err(|_| NativeCredentialStoreError::Unavailable)?;
                        NativeHdfsCredential::new(&format!("{client}@PRISENA.TEST"), raw)
                            .and_then(NativeHdfsCredential::into_payload)
                            .map_err(|_| NativeCredentialStoreError::Misconfigured)
                    })();
                    hold.complete(result)
                })
                .await
                .map_err(|_| NativeCredentialStoreError::Unavailable)
            });
            fixture.authority.native_credential_store = Some(store);
            let qualification = DriverTaskQualification::selected(&host_runtime).unwrap();
            let (submitter, driver) =
                HdfsProcessDriver::start(&tokio::runtime::Handle::current(), &qualification)
                    .unwrap();
            let runtime = Arc::new(crate::ProcessWorkbenchRuntime::default());
            let owner = Arc::new(runtime.create_workbench("hdfs.fixture").unwrap());
            let operation = fixture.operation(client);
            let account = operation.account();
            let result = submitter.check(owner, operation).await;
            let observed = match result {
                Ok(completion) => {
                    completion
                        .publish(&fixture.authority, |published| {
                            let proof = published.proof();
                            assert_eq!(proof.message_key_enctype, 20);
                            assert_eq!(proof.expected_encryption_key_bytes, 32);
                            assert!(proof.auth_conf_selected);
                            assert_eq!(proof.progress.admitted_calls, 0);
                            assert_eq!(published.answered_kdc_endpoint_ordinal(), Some(1));
                            assert!(published.close().stream_owner_released);
                            Ok(())
                        })
                        .unwrap();
                    None
                }
                Err(error) => Some(error.class()),
            };
            assert_eq!(observed, expected, "owned-fixture fixed failure class");
            let report = driver.shutdown().await.unwrap();
            assert!(report.actual_join_completed && report.process_task_debit_retained);
            assert_eq!(report.outcome, DriverJoinOutcome::Completed(Ok(())));
            drop(submitter);
            drop(driver);
            assert_retired(&account);
        })
        .unwrap();
}

fn private_directory(metadata: &std::fs::Metadata, uid: u32) -> bool {
    metadata.file_type().is_dir()
        && metadata.uid() == uid
        && metadata.permissions().mode() & 0o7777 == 0o700
}
fn open_fixture_keytab(
    path: &Path,
) -> std::result::Result<std::fs::File, NativeCredentialStoreError> {
    let uid = rustix::process::geteuid().as_raw();
    let directory = path
        .parent()
        .ok_or(NativeCredentialStoreError::Misconfigured)?;
    let state = directory
        .parent()
        .ok_or(NativeCredentialStoreError::Misconfigured)?;
    for directory in [state, directory] {
        let metadata = std::fs::symlink_metadata(directory)
            .map_err(|_| NativeCredentialStoreError::Unavailable)?;
        if !private_directory(&metadata, uid) {
            return Err(NativeCredentialStoreError::Misconfigured);
        }
    }
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| NativeCredentialStoreError::Unavailable)?;
    if !metadata.file_type().is_file() {
        return Err(NativeCredentialStoreError::Misconfigured);
    }
    // Refuse a final symlink even if it changes between metadata and open.
    let descriptor = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::CLOEXEC | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| NativeCredentialStoreError::Unavailable)?;
    Ok(std::fs::File::from(descriptor))
}

/// Check the fixture's local file guard with disposable nonsecret files only.
/// This is not the ignored real-KDC component test and opens no network socket.
#[test]
fn refuses_fixture_directories_with_wrong_mode_owner_or_symbolic_links() {
    use std::os::unix::fs::symlink;
    let state =
        tempfile::TempDir::new_in(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target")).unwrap();
    std::fs::set_permissions(state.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let directory = state.path().join("keytabs");
    std::fs::create_dir(&directory).unwrap();
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = directory.join("fictitious.keytab");
    std::fs::write(&path, b"fictitious fixture bytes").unwrap();
    assert!(open_fixture_keytab(&path).is_ok());
    let metadata = std::fs::symlink_metadata(&directory).unwrap();
    assert!(!private_directory(
        &metadata,
        metadata.uid().wrapping_add(1)
    ));
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        open_fixture_keytab(&path).err(),
        Some(NativeCredentialStoreError::Misconfigured)
    );
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = directory.join("linked.keytab");
    symlink(&path, &link).unwrap();
    assert_eq!(
        open_fixture_keytab(&link).err(),
        Some(NativeCredentialStoreError::Misconfigured)
    );
    let linked_directory = state.path().join("linked-keytabs");
    symlink(&directory, &linked_directory).unwrap();
    assert_eq!(
        open_fixture_keytab(&linked_directory.join("fictitious.keytab")).err(),
        Some(NativeCredentialStoreError::Misconfigured)
    );
    let linked_state = state.path().join("linked-state");
    symlink(state.path(), &linked_state).unwrap();
    assert_eq!(
        open_fixture_keytab(&linked_state.join("keytabs/fictitious.keytab")).err(),
        Some(NativeCredentialStoreError::Misconfigured)
    );
}
