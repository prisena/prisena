//! DTO and error-mapping tests. Real directory grants are exercised by the
//! Default Worker's Host/descriptor-lane conformance fixtures, never a new factory.
use super::*;
use prisena_delta::{DeltaInput, DeltaLimit, DeltaLogEntry, DeltaLogEntryKind};

#[test]
fn open_is_exactly_an_object_with_no_version_path_or_member_fields() {
    for accepted in [b"{}".as_slice(), b" \n{}\t"] {
        assert!(request::<OpenRequest>(accepted, "delta-open").is_ok());
    }
    for refused in [
        b"[]".as_slice(),
        b"null",
        b"{\"version\":0}",
        b"{\"tableMember\":\"a\"}",
        b"{\"path\":\"/tmp/table\"}",
        b"{} {}",
    ] {
        assert_eq!(
            request::<OpenRequest>(refused, "delta-open")
                .err()
                .unwrap()
                .code,
            "privateSchemaMismatch"
        );
    }
}

#[test]
fn retained_request_shapes_and_raw_section_are_closed() {
    for refused in [
        b"[]".as_slice(),
        b"{\"offset\":-1}",
        b"{\"offset\":4294967296}",
        b"{\"offset\":false}",
        b"{\"other\":1}",
    ] {
        assert!(request::<WindowRequest>(refused, "window").is_err());
    }
    let own = request::<FilesRequest>(b"{}", "files").unwrap();
    assert_eq!(own.offset, 0);
    assert_eq!(own.file, None);
    assert!(!own.outline);
    for refused in [
        b"{}".as_slice(),
        b"{\"section\":\"other\"}",
        b"{\"section\":\"schema\",\"path\":\"x\"}",
        b"{\"section\":\"log\",\"version\":-1}",
    ] {
        assert!(request::<RawRequest>(refused, "raw").is_err());
    }
    for section in ["schema", "log", "stats"] {
        let own = request::<RawRequest>(format!("{{\"section\":\"{section}\"}}").as_bytes(), "raw")
            .unwrap();
        assert_eq!(own.section.name(), section);
    }
}

#[test]
fn input_and_lexical_checkpoint_failures_preserve_the_original_adapter_failure() {
    let original = AdapterFailure::new("callerDeadline", "original-subject").with_diagnostic(
        OperationDiagnosticV1::public_message(
            OperationFailureStage::Execution,
            "Original caller detail.",
        ),
    );
    assert_eq!(
        leaf_failure(DeltaError::Input(input::InputError(original.clone()))),
        original
    );
    assert_eq!(
        leaf_failure(DeltaError::Json {
            scope: "schema",
            error: DeltaJsonError::Interrupted(input::InputError(original.clone()))
        }),
        original
    );
}

struct BytesInput(Arc<[u8]>);
impl DeltaInput for BytesInput {
    type Error = input::InputError;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(vec![DeltaLogEntry {
            name: "00000000000000000000.json".into(),
            kind: DeltaLogEntryKind::File,
            bytes: self.0.len() as u64,
        }])
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Ok(Arc::clone(&self.0))
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn bounded_syntax_resource_and_unsupported_errors_have_contextual_public_categories() {
    let mut syntax = BytesInput(Arc::from(b"{".as_slice()));
    let error = prisena_delta::inspect(&mut syntax, &DeltaOpenBudget::default()).unwrap_err();
    let failure = leaf_failure(error);
    assert_eq!(failure.code, "deltaInvalidMetadata");
    assert!(failure.diagnostic().is_some());
    let failure = leaf_failure(DeltaError::Limit {
        axis: DeltaLimit::CommitBytes,
        limit: 1,
        attempted: 2,
    });
    assert_eq!(failure.code, "deltaBudgetExceeded");
    assert!(failure.diagnostic().is_some());
    let failure = leaf_failure(DeltaError::CheckpointRequired {
        selected: 2,
        missing: 0,
    });
    assert_eq!(failure.code, "deltaUnsupported");
    assert!(failure.diagnostic().is_some());
    let failure = leaf_failure(DeltaError::UnsupportedAction {
        name: "\u{0}untrusted action".into(),
    });
    assert_eq!(failure.code, "deltaUnsupported");
    assert!(failure.diagnostic().is_some());
    assert_eq!(
        leaf_failure(DeltaError::SourceChanged).code,
        "sourceChanged"
    );
}

#[test]
fn covered_publication_preserves_original_capture_and_admission_failure_categories() {
    assert_eq!(
        publication_failure(CoveredSessionError::Capture(CaptureFailure::Canceled)),
        AdapterFailure::canceled()
    );
    assert_eq!(
        publication_failure(CoveredSessionError::Capture(
            CaptureFailure::DeadlineExceeded { limit_millis: 1 }
        ))
        .code,
        "openDeadlineExceeded"
    );
    let original = AdapterFailure::new("workerRetentionLimit", "original-subject");
    assert_eq!(
        publication_failure(CoveredSessionError::Admission(original.clone())),
        original
    );
}

#[test]
fn normal_generated_factory_declares_only_preview_as_local_and_keeps_closed_capacity() {
    use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
    let adapter = DeltaAdapter::new(Arc::new(SessionAdmission::default()));
    assert!(!row_source::RowSourcePolicy::METADATA_ONLY.requested());
    assert!(adapter.row_source_policy.requested());
    assert!(adapter.row_source_policy.normal_profile());
    assert_eq!(adapter.row_source_policy.max_row_members(), 32);
    let generated = declaration::DeltaPlugin(adapter);
    for key in [
        "delta.open.v1",
        "delta.query.v1",
        "delta.schema.v1",
        "delta.preview",
        "foreign.preview.v1",
    ] {
        assert!(generated.local_live_read_profile(key).is_none());
    }
    let profile = generated
        .local_live_read_profile("delta.preview.v1")
        .unwrap();
    assert_eq!(profile.resources.memory_bytes(), 2 * 1024 * 1024 * 1024);
    assert_eq!(profile.resources.max_active(), 1);
    assert_eq!(profile.execution.target_partitions, 1);
    assert_eq!(profile.execution.executor_threads, 1);
    assert_eq!(profile.execution.batch_size, 8192);
    assert!(
        declaration::MANIFEST
            .functions
            .iter()
            .any(|f| f.id == "delta.query"
                && f.class == prisena_format_plugin_contract::OperationClassV1::EngineExecution)
    );
    assert!(
        declaration::MANIFEST
            .functions
            .iter()
            .any(|f| f.id == "delta.preview"
                && f.class == prisena_format_plugin_contract::OperationClassV1::LiveRead)
    );
}
