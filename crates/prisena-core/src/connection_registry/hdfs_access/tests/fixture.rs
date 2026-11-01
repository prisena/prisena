//! Coordinator-only component check against the already owned HD-8 fixture.
//! It is ignored by default and is not native vault/UI or application acceptance.
//! No fixture setup, credential path or bytes enter diagnostics or a WebView.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use super::super::supervisor::process::{
    DriverJoinOutcome, DriverTaskQualification, HdfsProcessDriver,
};
use super::*;
use std::io::Read;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[tokio::test]
#[ignore = "coordinator only: start HD-8 browse fixture outside the sandbox; set PRISENA_HDFS_HD1_FIXTURE=1"]
async fn hdfs_hd1_owned_fixture_check() {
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
                std::fs::File::open(path)
                    .map_err(|_| NativeCredentialStoreError::Unavailable)?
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
    let qualification = DriverTaskQualification::selected().unwrap();
    let (submitter, driver) =
        HdfsProcessDriver::start(&tokio::runtime::Handle::current(), &qualification).unwrap();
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
}
