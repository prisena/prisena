use super::*;

#[test]
fn mounted_root_check_preserves_distinct_leaf_refusals() {
    use prisena_hdfs_nn::Failure as F;
    for (failure, expected) in [
        (F::NotDirectory, Outcome::NotDirectory {}),
        (F::NotFound, Outcome::NotFound {}),
        (F::UnresolvedPath, Outcome::SymlinkRefused {}),
        (
            F::UnsupportedEntry(prisena_hdfs_nn::UnsupportedEntry::Symlink),
            Outcome::SymlinkRefused {},
        ),
        (F::AccessDenied, Outcome::PermissionDenied {}),
        (F::UnsupportedPath, Outcome::Unsupported {}),
    ] {
        assert_eq!(leaf_result(hdfs::NnError::Leaf(failure)), expected);
    }
    assert!(matches!(
        leaf_result(hdfs::NnError::Leaf(F::Protocol)),
        Outcome::Refused { .. }
    ));
}

#[test]
fn root_check_request_has_no_caller_path_or_binding() {
    let valid = serde_json::json!({"requestId":"check.root", "mountId":"mount.alice", "connectionRevision":"revision.1"});
    let request: HdfsMountedRootCheckRequest = serde_json::from_value(valid.clone()).unwrap();
    assert!(request.valid());
    for key in ["absolutePath", "bindingId", "generation", "ownerWindow"] {
        let mut supplied = valid.clone();
        supplied[key] = "forged".into();
        assert!(serde_json::from_value::<HdfsMountedRootCheckRequest>(supplied).is_err());
    }
    for invalid in ["", "path/escape", "white space", "主体", &"x".repeat(129)] {
        let mut request = request.clone();
        request.mount_id = invalid.to_owned();
        assert!(!request.valid());
    }
}

#[test]
fn directory_check_is_one_server_reported_batch_not_cluster_availability() {
    let outcome = Outcome::Directory {
        basis: HdfsRootCheckBasis::ServerReported,
        first_batch_entries: 7,
        server_remaining_entries: 14,
    };
    let value = serde_json::to_value(outcome).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind":"directory", "basis":"serverReported", "firstBatchEntries":7,
            "serverRemainingEntries":14,
        })
    );
    assert!(value.get("available").is_none());
    assert!(value.get("complete").is_none());
}
