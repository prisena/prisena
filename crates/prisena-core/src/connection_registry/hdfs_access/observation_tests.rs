use super::*;
use crate::connection_registry::hdfs_access::tests::{Fixture, assert_retired, poll};
use metadata::test_support::{TokenShape, response};

fn request(account: &ledger::OperationAccount) -> ObservationRequest {
    ObservationRequest {
        scope: ScopeId {
            root_generation: 1,
            authorization_nonce: [1; 16],
        },
        root: HdfsMountedRootV1::new("/acceptance").unwrap(),
        path: HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap(),
        _payment: account
            .reserve_owned(std::mem::size_of::<ObservationRequest>() + 8192)
            .unwrap(),
    }
}
fn decode_case(operation: &HdfsCheckOperation, logical: &[u8]) -> metadata::Result<Decoded> {
    let request = request(&operation.account);
    decode(
        ObservationReply {
            logical,
            call_id: 7,
            client_id: &[1; 16],
            need_block_token: false,
        },
        &request,
        &operation.config,
        &operation.account,
        &operation.control,
    )
}

/// Pure paid metadata fixture for retained-source ownership tests. No actual
/// transport, source authorization or native close proof is supplied.
pub(crate) fn retained_source_metadata_fixture() -> (HdfsFileObservation, ledger::OperationAccount)
{
    let mut fixture = Fixture::new();
    retained_source_metadata_for(&mut fixture)
}

/// Same finite metadata decode under the caller's original current Binding.
/// This is a unit fixture, not Source/Job or native close qualification.
pub(in crate::connection_registry::hdfs_access) fn retained_source_metadata_for(
    fixture: &mut Fixture,
) -> (HdfsFileObservation, ledger::OperationAccount) {
    retained_source_metadata_blocks(fixture, 2)
}

pub(in crate::connection_registry::hdfs_access) fn retained_source_metadata_blocks(
    fixture: &mut Fixture,
    blocks: usize,
) -> (HdfsFileObservation, ledger::OperationAccount) {
    let operation = fixture.operation("alice");
    let account = operation.account();
    let Decoded {
        outcome,
        datanodes,
        owner,
    } = decode_case(&operation, &response(blocks, 1, TokenShape::Empty, false)).unwrap();
    let configuration_payment = account.reserve_kerberos_owned(256 * 1024).unwrap();
    let observation = HdfsFileObservation {
        identity: operation.identity.clone(),
        request: request(&account),
        config: operation.config.clone(),
        outcome,
        datanodes,
        expires_at: 100,
        observed_at_seconds: 1,
        close: prisena_hdfs_nn::CloseReport {
            stream_owner_released: true,
            shutdown_requested_successfully: true,
            progress: Default::default(),
        },
        answered_kdc_endpoint_ordinal: None,
        _configuration_payment: configuration_payment,
        _owner: owner,
    };
    drop(operation);
    (observation, account)
}

#[test]
fn hd10_requested_layout_is_admitted_before_allocation_and_retained_through_free() {
    let _serial = super::super::tests::TEST_LOCK.blocking_lock();
    let account = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(15))
        .unwrap();
    let baseline = account.snapshot().live;
    let mut budget = DecodeBudget::new(&account);
    assert!(matches!(
        budget.slice(metadata::MAX_DECODED_BYTES / 8, 0u64),
        Err(metadata::Failure::Limit)
    ));
    assert_eq!(account.snapshot().live, baseline);
    let values = budget.slice(128, 42u64).unwrap();
    assert_eq!(&*values.values, &[42; 128]);
    assert!(account.snapshot().live.bytes >= baseline.bytes + 1024);
    account.close_admission();
    assert!(matches!(
        budget.slice(1, 0u8),
        Err(metadata::Failure::Funding)
    ));
    drop(values);
    assert_eq!(account.snapshot().live, baseline);
    assert!(!account.snapshot().accounting_fault);
}

#[test]
fn shared_observation_uses_its_prepaid_backing_and_keeps_the_complete_original_witness() {
    let _serial = super::super::tests::TEST_LOCK.blocking_lock();
    let mut fixture = Fixture::new();
    let operation = fixture.operation("alice");
    let account = operation.account();
    let baseline = account.snapshot().live;
    let Decoded {
        outcome,
        datanodes,
        owner,
    } = decode_case(&operation, &response(2, 1, TokenShape::Empty, false)).unwrap();
    let configuration_payment = account.reserve_kerberos_owned(256 * 1024).unwrap();
    // Synthetic decoded metadata only: no real transport/source admission is
    // represented by these fixed close/time facts in this ownership unit test.
    let observation = HdfsFileObservation {
        identity: operation.identity.clone(),
        request: request(&account),
        config: operation.config.clone(),
        outcome,
        datanodes,
        expires_at: 100,
        observed_at_seconds: 1,
        close: prisena_hdfs_nn::CloseReport {
            stream_owner_released: true,
            shutdown_requested_successfully: true,
            progress: Default::default(),
        },
        answered_kdc_endpoint_ordinal: None,
        _configuration_payment: configuration_payment,
        _owner: owner,
    };
    let paid = account.snapshot().live;
    account.close_admission();
    let original = observation.into_shared();
    let alias = original.clone();
    assert_eq!(
        account.snapshot().live,
        paid,
        "sharing uses the original before-allocation payment"
    );
    let content = alias.observation().content().unwrap().unwrap();
    assert_eq!(
        (content.file_id(), content.length(), content.block_count()),
        (42, 2, 2)
    );
    drop(original);
    assert_eq!(account.snapshot().live, paid);
    assert_eq!(
        alias
            .observation()
            .content()
            .unwrap()
            .unwrap()
            .block_count(),
        2
    );
    drop(alias);
    assert_eq!(account.snapshot().live, baseline);
}

#[test]
fn hd10_retained_content_compares_every_content_field_and_freezes_only_mapped_numeric_dn() {
    let _serial = super::super::tests::TEST_LOCK.blocking_lock();
    let mut fixture = Fixture::new();
    let operation = fixture.operation("alice");
    let baseline = operation.account.snapshot().live;
    let logical = response(2, 1, TokenShape::Empty, false);
    let decoded = decode_case(&operation, &logical).unwrap();
    assert_eq!(
        decoded.datanodes[0],
        Some("127.0.0.1:19868".parse().unwrap())
    );
    assert!(decoded.datanodes[1..].iter().all(Option::is_none));
    let Observed::Closed(content) = &decoded.outcome else {
        panic!("closed witness");
    };
    assert_eq!(
        (content.file_id(), content.length(), content.block_count()),
        (42, 2, 2)
    );
    assert!(operation.account.snapshot().live.bytes > baseline.bytes);
    for member in 0..8 {
        let mut fresh = decode_case(&operation, &logical).unwrap();
        let Observed::Closed(fresh_content) = &mut fresh.outcome else {
            panic!("closed witness");
        };
        assert!(content.same_content(fresh_content));
        match member {
            0 => fresh_content.file_id += 1,
            1 => fresh_content.length += 1,
            2 => fresh_content.modified += 1,
            3 => fresh_content.pool.values[0] ^= 1,
            4 => fresh_content.blocks.values[1].id += 1,
            5 => fresh_content.blocks.values[1].generation += 1,
            6 => fresh_content.blocks.values[1].offset += 1,
            _ => fresh_content.blocks.values[1].length += 1,
        }
        assert!(!content.same_content(fresh_content));
    }
    drop(decoded);
    assert_eq!(operation.account.snapshot().live, baseline);
}

#[test]
fn hd10_invalid_reply_and_original_cancellation_restore_the_local_account_baseline() {
    let _serial = super::super::tests::TEST_LOCK.blocking_lock();
    let mut fixture = Fixture::new();
    let operation = fixture.operation("alice");
    let baseline = operation.account.snapshot().live;
    for logical in [
        response(1, 1, TokenShape::Valid, false),
        response(1, 1, TokenShape::Missing, false),
        response(2, 1, TokenShape::Empty, true),
    ] {
        assert!(decode_case(&operation, &logical).is_err());
        assert_eq!(operation.account.snapshot().live, baseline);
    }
    operation.cancel_handle().cancel();
    assert_eq!(
        decode_case(&operation, &response(1, 1, TokenShape::Empty, false)).err(),
        Some(metadata::Failure::Canceled)
    );
    assert_eq!(operation.account.snapshot().live, baseline);
}

#[test]
fn hd10_authority_and_mount_containment_are_checked_before_submission() {
    let _serial = super::super::tests::TEST_LOCK.blocking_lock();
    let mut fixture = Fixture::new();
    let seed = fixture.operation("alice");
    let binding = seed.identity.credential_binding_id.clone();
    drop(seed);
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let scope = ScopeId {
        root_generation: 1,
        authorization_nonce: [1; 16],
    };
    let path = HdfsAbsolutePath::new("/other/file").unwrap();
    assert!(matches!(
        fixture.authority.begin_hdfs_file_observation(
            "alice",
            "revision.alice",
            &binding,
            scope,
            &root,
            &path
        ),
        Err(HdfsAccessFailure::UnsupportedPath)
    ));
    let path = HdfsAbsolutePath::new("/acceptance/file").unwrap();
    assert!(matches!(
        fixture.authority.begin_hdfs_file_observation(
            "alice",
            "revision.old",
            &binding,
            scope,
            &root,
            &path
        ),
        Err(HdfsAccessFailure::Authority)
    ));
    assert!(matches!(
        fixture.authority.begin_hdfs_file_observation(
            "alice",
            "revision.alice",
            "binding.other",
            scope,
            &root,
            &path
        ),
        Err(HdfsAccessFailure::Authority)
    ));
    assert!(!fixture.authority.binding_has_active_lease(&binding));
}

#[tokio::test]
async fn hd10_read_preparation_keeps_original_spending_deadline_and_open_admission_after_drain() {
    use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
    let _serial = super::super::tests::TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let seed = fixture.operation("alice");
    let binding = seed.identity.credential_binding_id.clone();
    drop(seed);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(60);
    let frozen = ledger::reading::FrozenReadingOperation::freeze(
        started,
        deadline,
        Budget {
            operation: Operation::Open,
            live_bytes: 8 * 1024 * 1024,
            kerberos_bytes: 1024 * 1024,
            decoded_dn_bytes: 1024,
            socket_stream_bytes: 4096,
            final_control_stream_bytes: 1024,
            ipc_live_bytes: 1024 * 1024,
            logical_calls_and_segments: 4,
            physical_attempts: 4,
            namenode_channels: 1,
            datanode_attempts: 1,
            queued_operations: 2,
            owned_tasks: 2,
            final_control_calls: 1,
            final_control_attempts: 1,
        },
    )
    .unwrap();
    let reading = ledger::HdfsAggregate::global()
        .begin_reading_operation(frozen)
        .unwrap();
    let original = reading.preparation_account();
    let baseline = original.snapshot().live;
    let marker = original.reserve_owned(4096).unwrap();
    original.record_kdc_acquisition(); // Simulated prior original work, never reset by the phase.
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let path = HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap();
    let mut preparation = fixture
        .authority
        .begin_hdfs_preparation_observation(
            &reading,
            "alice",
            "revision.alice",
            &binding,
            HdfsObservationTarget {
                scope: ScopeId {
                    root_generation: 1,
                    authorization_nonce: [1; 16],
                },
                root: &root,
                path: &path,
            },
        )
        .unwrap();
    assert_eq!(preparation.account().deadline(), deadline);
    assert!(preparation.operation.control.deadline <= Instant::now() + Duration::from_secs(15));
    assert_eq!(preparation.account().snapshot().spent.kdc_acquisitions, 1);
    assert!(preparation.account().snapshot().live.bytes >= baseline.bytes + 4096);
    preparation.operation.drain().await;
    drop(preparation);
    assert!(original.checkpoint().is_ok());
    assert!(!original.snapshot().admission_closed);
    assert_eq!(original.snapshot().spent.kdc_acquisitions, 1);
    drop(marker);
    assert_eq!(original.snapshot().live, baseline);
}

/// Protocol-library evidence only: uses the owned HD-8 fixture's explicitly
/// supplied synthetic keytab through a test vault adapter, never a real vault.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "owned HD-8 browse fixture; set PRISENA_HDFS_ACCEPTANCE_KEYTAB to its alice.keytab and run alone"]
fn hd10_fixture_token_free_oracle_observation() {
    use crate::hdfs_credential::NativeHdfsCredential;
    use std::io::Read;
    let keytab_path = std::env::var_os("PRISENA_HDFS_ACCEPTANCE_KEYTAB")
        .expect("explicit owned-fixture keytab path");
    let mut raw = zeroize::Zeroizing::new(Vec::new());
    std::fs::File::open(keytab_path)
        .unwrap()
        .take(45 * 1024 + 1)
        .read_to_end(&mut raw)
        .unwrap();
    assert!(raw.len() <= 45 * 1024);
    let payload = NativeHdfsCredential::new("alice@PRISENA.TEST", raw)
        .unwrap()
        .into_payload()
        .unwrap();
    let payload = Arc::new(Mutex::new(Some(payload)));
    let runtime = supervisor::process::HdfsHostRuntime::new().unwrap();
    runtime.block_on(async {
        let _serial = super::super::tests::TEST_LOCK.lock().await;
        let mut fixture = Fixture::with_kdc_ports(&[18088]);
        fixture.authority.credential_now = Arc::new(SystemTime::now);
        fixture.authority.native_credential_store = Some(NativeCredentialStore::new(
            |_, _| async { Ok(()) }, |_| async { Err(NativeCredentialStoreError::Unavailable) },
            |_| async { Ok(()) }).with_hdfs_read(move |hold| {
                let payload = Arc::clone(&payload);
                async move {
                    let payload = payload.lock().unwrap().take()
                        .ok_or(NativeCredentialStoreError::Unavailable);
                    Ok(hold.complete(payload))
                }
            }));
        let seed = fixture.operation("alice");
        let binding = seed.identity.credential_binding_id.clone(); drop(seed);
        let root = HdfsMountedRootV1::new("/acceptance/alice").unwrap();
        let path = HdfsAbsolutePath::new("/acceptance/alice/oracle.parquet").unwrap();
        let qualification = supervisor::process::DriverTaskQualification::selected(&runtime).unwrap();
        let (submitter, driver) = supervisor::process::HdfsProcessDriver::start(
            &tokio::runtime::Handle::current(), &qualification).unwrap();
        let workbenches = Arc::new(crate::ProcessWorkbenchRuntime::default());
        let owner = Arc::new(workbenches.create_workbench("hd10.fixture").unwrap());
        let operation = fixture.authority.begin_hdfs_file_observation("alice", "revision.alice",
            &binding, ScopeId { root_generation: 1, authorization_nonce: [1; 16] }, &root, &path).unwrap();
        let account = operation.account();
        let completion = submitter.observe(owner, operation).await.unwrap();
        assert!(completion.drain().vault_owner_retired);
        completion.publish(&fixture.authority, |observation| {
            let content = observation.content().unwrap().expect("ordinary closed oracle");
            assert_eq!((content.length(), content.block_count()), (346300, 6));
            assert_eq!(observation.datanodes().count(), 1);
            assert_eq!(observation.datanodes().next().unwrap().1, "127.0.0.1:19868".parse().unwrap());
            assert_eq!(observation.close().progress.admitted_calls, 1);
            assert!(observation.close().stream_owner_released);
            println!("HD10_ORACLE needBlockToken=false bytes={} blocks={} mapped_dn=1 nn_calls=1",
                content.length(), content.block_count());
            Ok(())
        }).unwrap();
        assert_eq!(account.snapshot().spent.kdc_acquisitions, 1);
        assert_retired(&account);
        let shutdown = driver.shutdown().await.unwrap();
        assert!(shutdown.actual_join_completed);
        drop(submitter); drop(driver);
    }).unwrap();
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(in crate::connection_registry::hdfs_access) async fn exercise_submission<
    P: supervisor::PersistentDriverLease,
>(
    submitter: &supervisor::HdfsCheckSubmitter<P>,
    owner: &Arc<crate::Workbench>,
) {
    let mut fixture = Fixture::new();
    let seed = fixture.operation("alice");
    let binding = seed.identity.credential_binding_id.clone();
    drop(seed);
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let path = HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap();
    let scope = ScopeId {
        root_generation: 1,
        authorization_nonce: [1; 16],
    };
    fixture.vault.locked.store(true, Ordering::Release);
    let operation = fixture
        .authority
        .begin_hdfs_file_observation("alice", "revision.alice", &binding, scope, &root, &path)
        .unwrap();
    let account = operation.account();
    assert_eq!(
        submitter.observe(Arc::clone(owner), operation).await.err(),
        Some(HdfsAccessFailure::Credential(
            ConnectionAvailability::Locked
        ))
    );
    assert_eq!(account.snapshot().spent.kdc_acquisitions, 0);
    assert_retired(&account);

    fixture.vault.locked.store(false, Ordering::Release);
    fixture.vault.hold.store(true, Ordering::Release);
    let before_reads = fixture.vault.reads.load(Ordering::Acquire);
    let operation = fixture
        .authority
        .begin_hdfs_file_observation("alice", "revision.alice", &binding, scope, &root, &path)
        .unwrap();
    let account = operation.account();
    let mut pending = Box::pin(submitter.observe(Arc::clone(owner), operation));
    assert!(poll(pending.as_mut()).is_pending());
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.vault.reads.load(Ordering::Acquire) == before_reads {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("diagnostic watchdog: original vault started");
    drop(pending); // requester is gone; the actual driver must retain the vault owner
    assert!(fixture.authority.binding_has_active_lease(&binding));
    assert_eq!(account.snapshot().spent.kdc_acquisitions, 0);
    fixture.vault.gate.release();
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.authority.binding_has_active_lease(&binding) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("diagnostic watchdog: actual owner retired");
    assert_eq!(account.snapshot().spent.kdc_acquisitions, 0);
    assert_retired(&account);
}
