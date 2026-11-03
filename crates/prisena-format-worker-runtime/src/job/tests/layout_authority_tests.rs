//! B-M10: the real Submit admission seam refuses a remote-table grant for a
//! local-directory-only Open. A passive layout hint supplies no authority.
use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passive_layout_cannot_turn_a_remote_table_into_local_directory_open_authority() {
    let mut catalog = catalog();
    let declaration = catalog
        .operations
        .iter_mut()
        .find(|operation| operation.class == OperationClassV1::Open)
        .unwrap();
    declaration.required_authority = vec![OperationAuthorityKindV1::LocalDirectoryRead];
    declaration.local_file_read_lease = None;
    let adapter = TestAdapter::new();
    let (runtime, _, catalog) =
        runtime_with_catalog(JobRuntimePolicy::default(), adapter.clone(), catalog);
    let mut request = request(
        &catalog,
        1,
        "lifecycle.open",
        owner(OwnerKind::Open, "window-1", "layout-table-open"),
        None,
        b"open",
    );
    // Retire the helper's real local descriptor before replacing its grant.
    let Some(source_authority::Scope::Local(local)) = request
        .source_authority
        .as_ref()
        .and_then(|source| source.scope.as_ref())
    else {
        panic!("local helper grant");
    };
    drop(
        runtime
            .descriptors
            .claim(local.descriptor_ticket.as_deref().unwrap())
            .unwrap(),
    );
    let mut source = remote_source("hinted-table", "revision-1");
    let Some(source_authority::Scope::Remote(remote)) = source.scope.as_mut() else {
        panic!("remote helper grant");
    };
    remote.selection_kind = RemoteSelectionKind::Table as i32;
    remote.selected_key = Some("tables/example".into());
    request.source_authority = Some(source);
    let refused = submit(&runtime, request).unwrap_err();
    assert_eq!(refused.code(), tonic::Code::PermissionDenied);
    assert_eq!(
        refused.message(),
        "source authority does not satisfy the operation declaration"
    );
    assert!(runtime.lock().unwrap().jobs.is_empty());
    assert_eq!(adapter.executions.load(Ordering::Acquire), 0);
}
