use super::*;
use crate::connection_registry::hdfs_access::tests::{Fixture, TEST_LOCK, assert_retired};
use std::task::Waker;

mod source;

fn pending(
    fixture: &mut Fixture,
) -> (
    ledger::RootAccount,
    HdfsDiscoveryBudget,
    HdfsDiscoveryRequest,
    ledger::OperationAccount,
) {
    let root = ledger::HdfsAggregate::global().begin_root().unwrap();
    let binding = fixture
        .authority
        .require_connection("alice")
        .unwrap()
        .credential_binding
        .binding_id
        .clone();
    let budget = fixture
        .authority
        .hdfs_discovery_budget("alice", "revision.alice", &binding, &root)
        .unwrap();
    let account = ledger::HdfsAggregate::global()
        .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(10))
        .unwrap();
    let admission = budget
        .reserve(HdfsAcquisitionKind::ForegroundDirect, account.deadline())
        .unwrap();
    let request = HdfsDiscoveryRequest::new(
        "alice",
        "revision.alice",
        &binding,
        HdfsAcquisitionKind::ForegroundDirect,
        account.clone(),
        Some(admission),
    )
    .unwrap();
    (root, budget, request, account)
}

fn edit_access(authority: &mut ConnectionAuthority) {
    let old = authority.require_connection("alice").unwrap().clone();
    let revision = authority.settings.snapshot().document_revision();
    authority
        .settings
        .apply(
            revision,
            SettingsMutation::ReplaceConnectionAccess {
                connection_id: old.connection_id,
                expected_connection_revision: old.connection_revision,
                connection_revision: "revision.changed".into(),
                access: old.access,
                credential_binding: CredentialBinding {
                    binding_id: "binding.changed".into(),
                    source: CredentialSource::VaultStatic {},
                },
            },
        )
        .unwrap();
}

#[tokio::test]
async fn registry_contention_waits_and_current_revision_is_checked_after_acquiring_it() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let (_root, budget, request, account) = pending(&mut fixture);
    let registry = Arc::new(tokio::sync::Mutex::new(fixture.authority));
    let mut held = registry.lock().await;
    let queued = registry.clone();
    let mut beginning = Box::pin(
        request
            .prepare(move |request| async move {
                let mut authority = queued.lock().await;
                request.begin_native(&mut authority)
            })
            .unwrap(),
    );
    assert!(
        beginning
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    edit_access(&mut held);
    // Normal access editing need not revoke the old retained Session gate.
    assert!(!budget.gate.revoked.load(Ordering::Acquire));
    assert!(
        budget
            .snapshot(HdfsAcquisitionKind::ForegroundDirect)
            .is_ok()
    );
    drop(held);
    assert!(matches!(beginning.await, Err(HdfsAccessFailure::Authority)));
    assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 0);
    assert_retired(&account);
}

#[tokio::test]
async fn canceled_registry_wait_releases_its_original_hold_without_vault_io() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let (_root, budget, request, account) = pending(&mut fixture);
    let registry = Arc::new(tokio::sync::Mutex::new(fixture.authority));
    let held = registry.lock().await;
    let queued = registry.clone();
    let mut beginning = Box::pin(
        request
            .prepare(move |request| async move { request.begin_native(&mut *queued.lock().await) })
            .unwrap(),
    );
    assert!(
        beginning
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    drop(beginning);
    drop(held);
    assert_eq!(
        budget
            .snapshot(HdfsAcquisitionKind::ForegroundDirect)
            .unwrap()
            .used,
        0
    );
    assert!(
        budget
            .snapshot(HdfsAcquisitionKind::ForegroundDirect)
            .unwrap()
            .refusal
            .is_none()
    );
    assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 0);
    assert_retired(&account);
}

#[tokio::test]
async fn current_mount_edit_or_deletion_refuses_before_new_credentials() {
    let _serial = TEST_LOCK.lock().await;
    for delete in [false, true] {
        let mut fixture = Fixture::new();
        let expected = HdfsMountedRootV1::new("/acceptance/alice").unwrap();
        let revision = fixture.authority.settings.snapshot().document_revision();
        fixture
            .authority
            .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
                expected_document_revision: revision,
                connection_id: "alice".into(),
                display_name: "Alice".into(),
                root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(expected.clone()),
            })
            .unwrap();
        let id = fixture.authority.settings.snapshot().mounted_roots()[0]
            .mount_id
            .clone();
        let (root, _budget, request, account) = pending(&mut fixture);
        let scope = fixture
            .authority
            .capture_hdfs_mount_scope(&id, "revision.alice", &root)
            .unwrap();
        let request = request.with_mount(&id, &expected, None, scope).unwrap();
        let revision = fixture.authority.settings.snapshot().document_revision();
        fixture
            .authority
            .apply(if delete {
                ConnectionChangeIntent::ForgetMountedRoot {
                    expected_document_revision: revision,
                    mount_id: id,
                }
            } else {
                ConnectionChangeIntent::UpdateHdfsMountedRoot {
                    expected_document_revision: revision,
                    mount_id: id,
                    display_name: "Changed".into(),
                    root: crate::hdfs_settings::HdfsMountedRootSettingsV1::from_root(
                        HdfsMountedRootV1::new("/acceptance/bob").unwrap(),
                    ),
                }
            })
            .unwrap();
        assert!(matches!(
            request.begin_native(&mut fixture.authority),
            Err(HdfsAccessFailure::Authority)
        ));
        assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 0);
        assert_retired(&account);
    }
}

#[tokio::test]
async fn root_epoch_fence_and_current_connection_deletion_precede_operation_creation() {
    let _serial = TEST_LOCK.lock().await;
    for delete in [false, true] {
        let mut fixture = Fixture::new();
        let (root, _budget, mut request, account) = pending(&mut fixture);
        if delete {
            let revision = fixture.authority.settings.snapshot().document_revision();
            fixture
                .authority
                .apply(ConnectionChangeIntent::DeleteConnection {
                    expected_document_revision: revision,
                    connection_id: "alice".into(),
                    expected_connection_revision: "revision.alice".into(),
                })
                .unwrap();
        } else {
            request.current_root = Some(
                HdfsCurrentRoot::new(&root, 0, || || Err(HdfsAccessFailure::Canceled)).unwrap(),
            );
        }
        assert!(request.begin_native(&mut fixture.authority).is_err());
        assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 0);
        assert_retired(&account);
    }
}
