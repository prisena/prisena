use super::*;

#[test]
fn normal_generated_factory_has_one_query_route_and_only_its_preview_compiled_profile() {
    let adapter = crate::create(Arc::new(
        prisena_plugin_sdk::session_admission::SessionAdmission::default(),
    ));
    let preview = adapter
        .local_live_read_profile("iceberg.preview.v1")
        .unwrap();
    assert_eq!(preview.resources.memory_bytes(), 2 * 1024 * 1024 * 1024);
    assert_eq!(preview.resources.max_active(), 1);
    assert_eq!(preview.execution.batch_size, 8192);
    assert_eq!(preview.execution.target_partitions, 1);
    for operation in [
        "iceberg.open.v1",
        "iceberg.query.v1",
        "iceberg.preview",
        "delta.preview.v1",
    ] {
        assert!(adapter.local_live_read_profile(operation).is_none());
    }
    let queries = crate::MANIFEST
        .functions
        .iter()
        .filter(|f| f.class == prisena_format_plugin_contract::OperationClassV1::EngineExecution)
        .collect::<Vec<_>>();
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0].id, "iceberg.query");
    assert!(
        crate::MANIFEST
            .functions
            .iter()
            .any(|f| f.id == "iceberg.preview"
                && f.class == prisena_format_plugin_contract::OperationClassV1::LiveRead)
    );
}
#[test]
fn ordinary_reference_decision_is_borrowed_exact_parser_and_does_not_grant_file_authority() {
    let root = Path::new("/actual/held/root");
    let (decisions, requested, calls) = crate::ocf_import::observe_test_requests(|| {
        [
            crate::local_reference::local_member_profile(root, "data/part.parquet"),
            crate::local_reference::local_member_profile(root, "../foreign.parquet"),
            crate::local_reference::local_member_profile(root, "s3://bucket/data.parquet"),
            crate::local_reference::local_member_profile(
                root,
                "file:///actual/held/root/data/%2fescape.parquet",
            ),
        ]
    });
    assert_eq!((requested, calls), (0, 0));
    assert_eq!(decisions, [true, false, false, false]);
    assert!(!root.exists(), "decision did not reopen or create any file");
    let error = RangeError::Funding(prisena_plugin_sdk::query_funding::FundingError::Capacity);
    assert_eq!(binding_failure(&error).code, "queryMemoryExhausted");
    assert_eq!(
        binding_failure(&RangeError::Cancelled),
        AdapterFailure::canceled()
    );
}
