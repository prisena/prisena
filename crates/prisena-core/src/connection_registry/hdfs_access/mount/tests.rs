use super::*;
use crate::connection_registry::hdfs_access::tests::{Fixture, TEST_LOCK};
use crate::hdfs_settings::HdfsMountedRootSettingsV1;

fn setup() -> (Fixture, String, ledger::RootAccount) {
    let mut fixture = Fixture::new();
    let root = HdfsMountedRootV1::new("/acceptance/alice").unwrap();
    let revision = fixture.authority.settings.snapshot().document_revision();
    fixture
        .authority
        .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: revision,
            connection_id: "alice".into(),
            display_name: "Alice".into(),
            root: HdfsMountedRootSettingsV1::from_root(root),
        })
        .unwrap();
    let id = fixture.authority.settings.snapshot().mounted_roots()[0]
        .mount_id
        .clone();
    (
        fixture,
        id,
        ledger::HdfsAggregate::global().begin_root().unwrap(),
    )
}
fn edit(
    authority: &mut ConnectionAuthority,
    id: &str,
    path: &str,
    name: &str,
) -> std::result::Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
    authority.apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
        expected_document_revision: authority.settings.snapshot().document_revision(),
        mount_id: id.into(),
        display_name: name.into(),
        root: HdfsMountedRootSettingsV1::from_root(HdfsMountedRootV1::new(path).unwrap()),
    })
}

#[tokio::test]
async fn per_mount_scope_detects_a_b_a_without_revoking_unrelated_or_display_changes() {
    let _serial = TEST_LOCK.lock().await;
    let (mut fixture, id, root) = setup();
    let a = fixture
        .authority
        .capture_hdfs_mount_scope(&id, "revision.alice", &root)
        .unwrap();
    edit(&mut fixture.authority, &id, "/acceptance/alice", "Renamed").unwrap();
    assert!(a.is_current());
    let revision = fixture.authority.settings.snapshot().document_revision();
    fixture
        .authority
        .apply_preference_mutation(
            revision,
            PreferenceMutation::SetAppearanceMode {
                mode: Some(crate::application_preferences::AppearanceMode::Dark),
            },
            &[],
        )
        .unwrap();
    assert!(a.is_current());
    edit(&mut fixture.authority, &id, "/acceptance/bob", "B").unwrap();
    assert!(!a.is_current());
    let b = fixture
        .authority
        .capture_hdfs_mount_scope(&id, "revision.alice", &root)
        .unwrap();
    edit(&mut fixture.authority, &id, "/acceptance/alice", "A again").unwrap();
    let next_a = fixture
        .authority
        .capture_hdfs_mount_scope(&id, "revision.alice", &root)
        .unwrap();
    assert!(!a.is_current() && !b.is_current() && next_a.is_current());
    assert!(!a.same(&next_a));
}

#[tokio::test]
async fn last_scope_alias_reclaims_the_slot_and_original_root_payment() {
    let _serial = TEST_LOCK.lock().await;
    let (mut fixture, id, root) = setup();
    let baseline = root.retained();
    let first = fixture
        .authority
        .capture_hdfs_mount_scope(&id, "revision.alice", &root)
        .unwrap();
    let second = fixture
        .authority
        .capture_hdfs_mount_scope(&id, "revision.alice", &root)
        .unwrap();
    assert!(first.same(&second));
    let slot = first.slot;
    assert!(root.retained().bytes > baseline.bytes);
    drop(first);
    assert!(table().unwrap().slots.lock().unwrap()[slot].is_some());
    drop(second);
    assert!(table().unwrap().slots.lock().unwrap()[slot].is_none());
    assert_eq!(root.retained(), baseline);
}

#[tokio::test]
async fn concurrent_final_scope_drops_cannot_leave_a_registry_only_slot() {
    let _serial = TEST_LOCK.lock().await;
    let (mut fixture, id, root) = setup();
    let baseline = root.retained();
    for _ in 0..64 {
        let first = fixture
            .authority
            .capture_hdfs_mount_scope(&id, "revision.alice", &root)
            .unwrap();
        let slot = first.slot;
        let second = first.clone();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let release = barrier.clone();
        let a = std::thread::spawn(move || {
            release.wait();
            drop(first);
        });
        let release = barrier.clone();
        let b = std::thread::spawn(move || {
            release.wait();
            drop(second);
        });
        barrier.wait();
        a.join().unwrap();
        b.join().unwrap();
        assert!(table().unwrap().slots.lock().unwrap()[slot].is_none());
        assert_eq!(root.retained(), baseline);
    }
}

#[tokio::test]
async fn precommit_failure_keeps_scope_but_indeterminate_commit_fences_it() {
    use crate::application_settings::SettingsCommitFailpoint;
    let _serial = TEST_LOCK.lock().await;
    for (point, current) in [
        (SettingsCommitFailpoint::AfterBackupSync, true),
        (SettingsCommitFailpoint::AfterPrimaryReplace, false),
    ] {
        let (mut fixture, id, root) = setup();
        let scope = fixture
            .authority
            .capture_hdfs_mount_scope(&id, "revision.alice", &root)
            .unwrap();
        fixture
            .authority
            .settings
            .set_commit_failpoint_for_test(point);
        assert!(edit(&mut fixture.authority, &id, "/acceptance/bob", "Changed").is_err());
        assert_eq!(scope.is_current(), current);
    }
}

#[tokio::test]
async fn reset_delete_and_registry_replacement_invalidate_original_scope_owners() {
    let _serial = TEST_LOCK.lock().await;
    for action in 0..3 {
        let (mut fixture, id, root) = setup();
        let scope = fixture
            .authority
            .capture_hdfs_mount_scope(&id, "revision.alice", &root)
            .unwrap();
        let revision = fixture.authority.settings.snapshot().document_revision();
        match action {
            0 => {
                fixture.authority.reset_settings(revision).unwrap();
            }
            1 => {
                fixture
                    .authority
                    .apply(ConnectionChangeIntent::ForgetMountedRoot {
                        expected_document_revision: revision,
                        mount_id: id,
                    })
                    .unwrap();
            }
            _ => {
                drop(fixture);
            }
        }
        assert!(!scope.is_current());
    }
}
