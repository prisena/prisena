// Included in the actual JobRuntime tests; reuse its real source/catalog and
// actual public/internal staging APIs rather than reproducing their logic.
fn ordinary_role_runtime() -> Arc<JobRuntime> {
    let mut selected = catalog();
    selected
        .operations
        .iter_mut()
        .find(|op| op.operation_key == "lifecycle.open")
        .unwrap()
        .required_authority = vec![OperationAuthorityKindV1::RemoteRead];
    runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), selected).0
}
fn ordinary_role_request(
    runtime: &JobRuntime,
    source: &str,
) -> prisena_format_plugin_contract::grpc_wire::JobRequest {
    use prisena_format_plugin_contract::grpc_wire::{JobRequest, job_request};
    JobRequest {
        request: 7,
        body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
            context: Some(runtime.context.clone()),
            owner: Some(owner(OwnerKind::Open, "role-window", "role-open")),
            operation_key: Some("lifecycle.open".into()),
            source_reference: Some(source.into()),
            connection_revision: Some("revision-role".into()),
            source_authority: Some(remote_source(source, "revision-role")),
            ..Default::default()
        }))),
    }
}
fn stage_ordinary_role(
    runtime: &JobRuntime,
    id: &str,
    source: &str,
) -> Result<TransferReference, Status> {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        OrdinaryRole, REGISTRATION_BYTES, Registration,
    };
    use prost::Message;
    let body = ordinary_role_request(runtime, source).encode_to_vec();
    let reg = Registration {
        role: OrdinaryRole::RemoteGrant,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(&body).into(),
        source_reference: Some(source),
        selector: Some("revision-role"),
        operation_key: Some("lifecycle.open"),
        window: Some("role-window"),
    };
    let mut frame = [0; REGISTRATION_BYTES];
    reg.encode(&mut frame).unwrap();
    let digest = Sha256::digest(frame).to_vec();
    let reference = TransferReference {
        transfer_id: Some(id.into()),
        encoded_bytes: REGISTRATION_BYTES as u64,
        object_sha256: digest.clone(),
    };
    runtime
        .reserve_staged_input(id, REGISTRATION_BYTES as u64, &digest)
        .unwrap();
    if let Err(error) = runtime.commit_ordinary_request_registration(1, &reference, frame.to_vec())
    {
        runtime.abandon_staged_input(id);
        return Err(error);
    }
    Ok(reference)
}

// Actual staged bytes/receipt/body hash; the registration is data only. Source
// qualification still comes from the existing declaration/native/held-FD gate.
fn stage_actual_ordinary_request(
    runtime: &JobRuntime,
    id: &str,
    request: &prisena_format_plugin_contract::grpc_wire::JobRequest,
    role: prisena_format_plugin_contract::native_job_request_prefix::OrdinaryRole,
    source: Option<&str>,
    selector: Option<&str>,
) -> TransferReference {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        REGISTRATION_BYTES, Registration,
    };
    use prost::Message;
    let body = request.encode_to_vec();
    let Some(job_request::Body::Submit(submit)) = request.body.as_ref() else {
        panic!("actual Submit")
    };
    let registration = Registration {
        role,
        request: request.request,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(&body).into(),
        source_reference: source,
        selector,
        operation_key: submit.operation_key.as_deref(),
        window: submit
            .owner
            .as_ref()
            .and_then(|owner| owner.window_id.as_deref()),
    };
    let mut frame = [0; REGISTRATION_BYTES];
    registration.encode(&mut frame).unwrap();
    let digest = Sha256::digest(frame).to_vec();
    let receipt = TransferReference {
        transfer_id: Some(id.into()),
        encoded_bytes: REGISTRATION_BYTES as u64,
        object_sha256: digest.clone(),
    };
    runtime
        .reserve_staged_input(id, REGISTRATION_BYTES as u64, &digest)
        .unwrap();
    runtime
        .commit_ordinary_request_registration(1, &receipt, frame.to_vec())
        .unwrap();
    receipt
}
#[test]
fn actual_ordinary_local_open_authority_correlation_requires_the_real_pending_descriptor() {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        OrdinaryRole, Prefix, Selector,
    };
    use prost::Message;
    let (runtime, _, selected) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
    let mut submit = request(
        &selected,
        7,
        "lifecycle.open",
        owner(OwnerKind::Open, "role-window", "role-open"),
        None,
        b"open",
    );
    submit.context = Some(runtime.context.clone());
    assert!(submit.source_reference.is_none());
    assert!(submit.connection_revision.is_none());
    let authority = submit.source_authority.as_ref().unwrap();
    let source = authority.source_reference.clone().unwrap();
    let Some(source_authority::Scope::Local(local)) = authority.scope.as_ref() else {
        panic!("actual local grant")
    };
    let ticket = local.descriptor_ticket.clone().unwrap();
    runtime.before_control_copy().unwrap();
    assert!(runtime.descriptors.has_pending_ordinary_ticket(&ticket));
    let actual = JobRequest {
        request: 7,
        body: Some(job_request::Body::Submit(Box::new(submit))),
    };
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    let receipt = stage_actual_ordinary_request(
        &runtime,
        "actual-local-open-role",
        &actual,
        OrdinaryRole::LocalDescriptor,
        Some(&source),
        Some(&ticket),
    );
    let body = actual.encode_to_vec();
    let prefix = Prefix {
        selector: Selector::OrdinaryRegistered,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(body).into(),
        metadata_ticket: None,
        registered_id: receipt.transfer_id.as_deref(),
    };
    runtime.prepare_raw_request_prefix(1, 0, &prefix).unwrap();
    let authority = runtime.claim_raw_request_authority(1, 0, &prefix).unwrap();
    assert!(runtime.raw_request_matches(1, &prefix, &actual, &authority));
    for variant in 0..5 {
        let mut changed = actual.clone();
        let Some(job_request::Body::Submit(submit)) = changed.body.as_mut() else {
            panic!("Submit")
        };
        match variant {
            0 => submit.source_reference = Some("foreign-source".into()),
            1 => submit.connection_revision = Some("foreign-revision".into()),
            2 => submit.source_authority = None,
            3 => {
                submit.source_authority.as_mut().unwrap().scope =
                    Some(source_authority::Scope::ReaderRange(Box::default()))
            }
            _ => {
                let Some(source_authority::Scope::Local(local)) =
                    submit.source_authority.as_mut().unwrap().scope.as_mut()
                else {
                    panic!("Local")
                };
                local.descriptor_ticket = Some("ffffffffffffffffffffffffffffffff".into());
            }
        }
        assert!(!runtime.raw_request_matches(1, &prefix, &changed, &authority));
    }
    let fd = runtime.descriptors.claim_pending_only(&ticket).unwrap();
    assert!(
        !runtime.raw_request_matches(1, &prefix, &actual, &authority),
        "once the actual held FD is gone, correct routing fields grant no source"
    );
    assert!(runtime.descriptors.claim_pending_only(&ticket).is_err());
    drop(fd);
    drop(authority);
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
}
#[test]
fn actual_ordinary_remote_open_authority_correlation_keeps_top_level_conflicts_and_native_exclusion()
 {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        OrdinaryRole, Prefix, Selector,
    };
    use prost::Message;
    let runtime = ordinary_role_runtime();
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    let mut actual = ordinary_role_request(&runtime, "ordinary-role-source");
    let Some(job_request::Body::Submit(submit)) = actual.body.as_mut() else {
        panic!("Submit")
    };
    submit.source_reference = None;
    submit.connection_revision = None;
    let receipt = stage_actual_ordinary_request(
        &runtime,
        "actual-remote-open-role",
        &actual,
        OrdinaryRole::RemoteGrant,
        Some("ordinary-role-source"),
        Some("revision-role"),
    );
    let body = actual.encode_to_vec();
    let prefix = Prefix {
        selector: Selector::OrdinaryRegistered,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(body).into(),
        metadata_ticket: None,
        registered_id: receipt.transfer_id.as_deref(),
    };
    runtime.prepare_raw_request_prefix(1, 0, &prefix).unwrap();
    let authority = runtime.claim_raw_request_authority(1, 0, &prefix).unwrap();
    assert!(runtime.raw_request_matches(1, &prefix, &actual, &authority));
    for variant in 0..5 {
        let mut changed = actual.clone();
        let Some(job_request::Body::Submit(submit)) = changed.body.as_mut() else {
            panic!("Submit")
        };
        match variant {
            0 => submit.source_reference = Some("foreign-source".into()),
            1 => submit.connection_revision = Some("foreign-revision".into()),
            2 => submit.source_authority = None,
            3 => {
                submit.source_authority.as_mut().unwrap().source_reference =
                    Some("foreign-source".into())
            }
            _ => {
                submit.source_authority.as_mut().unwrap().scope =
                    Some(source_authority::Scope::ReaderRange(Box::default()))
            }
        };
        assert!(!runtime.raw_request_matches(1, &prefix, &changed, &authority));
    }
    drop(authority);
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
}
#[test]
fn actual_ordinary_remote_management_receipt_is_single_use_channel_and_body_bound() {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        Prefix, REGISTRATION_BYTES, Selector,
    };
    use prost::Message;
    let runtime = ordinary_role_runtime();
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    let request = ordinary_role_request(&runtime, "ordinary-role-source");
    let body = request.encode_to_vec();
    let receipt = stage_ordinary_role(&runtime, "role-input-7", "ordinary-role-source").unwrap();
    let prefix = Prefix {
        selector: Selector::OrdinaryRegistered,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(&body).into(),
        metadata_ticket: None,
        registered_id: receipt.transfer_id.as_deref(),
    };
    assert_eq!(
        runtime.lock().unwrap().queued_parameter_bytes,
        baseline + REGISTRATION_BYTES as u64
    );
    assert!(
        runtime
            .claim_ordinary_request_registration(2, 0, &prefix)
            .is_err()
    );
    assert!(
        runtime
            .claim_ordinary_request_registration(1, 7, &prefix)
            .is_err()
    );
    let mut foreign = prefix;
    foreign.body_sha256[0] ^= 1;
    assert!(
        runtime
            .claim_ordinary_request_registration(1, 0, &foreign)
            .is_err()
    );
    let authority = runtime
        .claim_ordinary_request_registration(1, 0, &prefix)
        .unwrap();
    assert!(authority.matches_request(&request));
    assert!(
        runtime
            .claim_ordinary_request_registration(1, 0, &prefix)
            .is_err()
    );
    assert_eq!(
        runtime.lock().unwrap().queued_parameter_bytes,
        baseline + REGISTRATION_BYTES as u64,
        "actual consumed registration storage remains owned while decoder borrows authority"
    );
    let mut downgraded = request.clone();
    let Some(prisena_format_plugin_contract::grpc_wire::job_request::Body::Submit(submit)) =
        downgraded.body.as_mut()
    else {
        panic!("actual Submit")
    };
    submit.source_authority.as_mut().unwrap().scope =
        Some(source_authority::Scope::ReaderRange(Box::new(
            prisena_format_plugin_contract::grpc_wire::ReaderRangeSourceAuthority {
                metadata_descriptor_ticket: Some("0123456789abcdef0123456789abcdef".into()),
            },
        )));
    assert!(!authority.matches_request(&downgraded));
    drop(authority);
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
}
#[test]
fn actual_management_registration_rejects_linked_native_source_and_reuses_same_old_slots() {
    let runtime = ordinary_role_runtime();
    let epoch = runtime.context.worker_epoch.as_deref().unwrap();
    let (fd, frame) = crate::source_metadata::tests::pregrant_fixture_with(None, Some(epoch));
    let plan = crate::source_metadata::Plan::predecode(
        fd,
        frame,
        epoch,
        crate::source_metadata::tests::compiled_predecode,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    let original = plan.original();
    let native_source = original.event_source_identity().unwrap().source.to_owned();
    runtime
        .lock()
        .unwrap()
        .jobs
        .native_prejobs
        .insert(plan)
        .unwrap();
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    assert!(stage_ordinary_role(&runtime, "role-downgrade-7", &native_source).is_err());
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
    assert!(
        !runtime
            .lock()
            .unwrap()
            .staged_inputs
            .contains_key("role-downgrade-7")
    );
    assert!(
        !original.usage().fault,
        "refusal did not spend or poison the actual native original"
    );
    stage_ordinary_role(&runtime, "role-genuine-7", "ordinary-role-source").unwrap();
    assert_eq!(
        runtime.lock().unwrap().staged_inputs.len(),
        1,
        "same existing staged-input map, no new request queue"
    );
    runtime.abandon_staged_input("role-genuine-7");
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
}

#[test]
fn actual_raw_reader_resolver_consumes_real_registration_before_dto_and_keeps_original_slot() {
    use crate::job::request_registration::RawRequestAuthority;
    use prisena_format_plugin_contract::native_job_request_prefix::{
        Prefix, REGISTRATION_BYTES, Selector,
    };
    use prost::Message;
    let runtime = ordinary_role_runtime();
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    let request = ordinary_role_request(&runtime, "ordinary-role-source");
    let body = request.encode_to_vec();
    let receipt =
        stage_ordinary_role(&runtime, "raw-role-input-7", "ordinary-role-source").unwrap();
    let prefix = Prefix {
        selector: Selector::OrdinaryRegistered,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(&body).into(),
        metadata_ticket: None,
        registered_id: receipt.transfer_id.as_deref(),
    };
    assert!(runtime.claim_raw_request_authority(2, 0, &prefix).is_err());
    assert!(
        runtime.claim_raw_request_authority(1, 0, &prefix).is_err(),
        "no source-issued role before constructor"
    );
    assert!(matches!(
        runtime.prepare_raw_request_prefix(1, 0, &prefix).unwrap(),
        request_registration::PreparedRawRequest::RegisteredOrdinary
    ));
    assert!(
        runtime.prepare_raw_request_prefix(1, 0, &prefix).is_err(),
        "source phase is once only"
    );
    let authority = runtime.claim_raw_request_authority(1, 0, &prefix).unwrap();
    assert!(matches!(
        authority,
        RawRequestAuthority::OrdinaryRegistration(_)
    ));
    assert!(runtime.raw_request_matches(1, &prefix, &request, &authority));
    assert!(runtime.claim_raw_request_authority(1, 0, &prefix).is_err());
    assert_eq!(
        runtime.lock().unwrap().queued_parameter_bytes,
        baseline + REGISTRATION_BYTES as u64
    );
    drop(authority);
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
    let unknown = Prefix {
        selector: Selector::KnownJob,
        registered_id: Some("unknown-native-job"),
        ..prefix
    };
    assert!(runtime.claim_raw_request_authority(1, 0, &unknown).is_err());
}

#[test]
fn actual_raw_source_current_fence_keeps_prepared_and_claimed_original_and_refuses_cancel() {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        PREFIX_BYTES, Prefix, Selector,
    };
    let runtime = ordinary_role_runtime();
    let epoch = runtime.context.worker_epoch.as_deref().unwrap();
    let (fd, frame) = crate::source_metadata::tests::pregrant_fixture_with(None, Some(epoch));
    let call = CancellationToken::new();
    let plan = crate::source_metadata::Plan::predecode(
        fd,
        frame,
        epoch,
        crate::source_metadata::tests::compiled_predecode,
        call.clone(),
        CancellationToken::new(),
    )
    .unwrap();
    let handle = plan.original();
    {
        let mut state = runtime.lock().unwrap();
        state.jobs.native_prejobs.insert(plan).unwrap();
        // Literal source stream/channel fixture only. Actual Node, canonical
        // original, source prepare and claim are production methods below.
        state.raw_job_channel =
            Some(request_registration::RawJobChannelBinding::test_existing_stream(1, 1));
    }
    let prefix = Prefix {
        selector: Selector::NativeSubmit,
        request: 9,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: 51,
        body_sha256: [3; 32],
        metadata_ticket: Some(std::str::from_utf8(&frame.ticket).unwrap()),
        registered_id: None,
    };
    let mut raw = [0; PREFIX_BYTES];
    prefix.encode(&mut raw).unwrap();
    let selected = match runtime.prepare_raw_request_on_stream(1, &raw).unwrap() {
        request_registration::PreparedRawRequest::Bound(scope) => scope,
        _ => panic!("actual prepared native original"),
    };
    let before = handle.usage();
    runtime
        .check_prepared_raw_request_current(1, &raw, Some(&selected))
        .unwrap();
    assert!(
        runtime
            .check_prepared_raw_request_current(3, &raw, Some(&selected))
            .is_err()
    );
    assert!(
        runtime
            .check_prepared_raw_request_current(1, &raw, None)
            .is_err()
    );
    let mut foreign = raw;
    foreign[32] ^= 1;
    assert!(
        runtime
            .check_prepared_raw_request_current(1, &foreign, Some(&selected))
            .is_err()
    );
    let claimed = runtime.claim_raw_request_authority(1, 0, &prefix).unwrap();
    runtime
        .check_prepared_raw_request_current(1, &raw, Some(&selected))
        .unwrap();
    call.cancel();
    assert!(
        runtime
            .check_prepared_raw_request_current(1, &raw, Some(&selected))
            .is_err(),
        "actual cancelled original cannot authorize another body IO poll"
    );
    assert!(
        runtime.claim_raw_request_authority(1, 0, &prefix).is_err(),
        "pure current checks did not reset the one-use reader claim"
    );
    assert!(
        runtime.prepare_raw_request_on_stream(1, &raw).is_err(),
        "pure current checks did not reprepare a consumed source prefix"
    );
    let after = handle.usage();
    assert_eq!(before.bootstrap_values_bytes, after.bootstrap_values_bytes);
    assert_eq!(before.bootstrap_ipc_bytes, after.bootstrap_ipc_bytes);
    assert_eq!(before.fault, after.fault);
    drop(claimed);
}

#[test]
fn actual_raw_source_ordinary_none_requires_retained_issued_and_claimed_management_record() {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        PREFIX_BYTES, Prefix, Selector,
    };
    use prost::Message;
    let runtime = ordinary_role_runtime();
    let request = ordinary_role_request(&runtime, "ordinary-live-source");
    let body = request.encode_to_vec();
    let receipt =
        stage_ordinary_role(&runtime, "ordinary-live-role-7", "ordinary-live-source").unwrap();
    runtime.lock().unwrap().raw_job_channel =
        Some(request_registration::RawJobChannelBinding::test_existing_stream(1, 1));
    let prefix = Prefix {
        selector: Selector::OrdinaryRegistered,
        request: 7,
        connection_epoch: runtime.context.connection_epoch,
        body_bytes: body.len() as u32,
        body_sha256: Sha256::digest(&body).into(),
        metadata_ticket: None,
        registered_id: receipt.transfer_id.as_deref(),
    };
    let mut raw = [0; PREFIX_BYTES];
    prefix.encode(&mut raw).unwrap();
    assert!(
        runtime
            .check_prepared_raw_request_current(1, &raw, None)
            .is_err(),
        "existing ordinary record alone is not a source-issued body phase"
    );
    assert!(matches!(
        runtime.prepare_raw_request_on_stream(1, &raw).unwrap(),
        request_registration::PreparedRawRequest::RegisteredOrdinary
    ));
    runtime
        .check_prepared_raw_request_current(1, &raw, None)
        .unwrap();
    let authority = runtime.claim_raw_request_authority(1, 0, &prefix).unwrap();
    runtime
        .check_prepared_raw_request_current(1, &raw, None)
        .unwrap();
    assert!(runtime.raw_request_matches(1, &prefix, &request, &authority));
    runtime
        .check_prepared_raw_request_current(1, &raw, None)
        .unwrap();
    drop(authority);
    assert!(
        runtime
            .check_prepared_raw_request_current(1, &raw, None)
            .is_err(),
        "None cannot revive physically retired ordinary registration storage"
    );
}

/// Financial component only. This is the actual existing original/record/role
/// machinery, not a native admission/ACK, source factory or Some qualification.
pub(crate) struct ReaderJoinFixture {
    pub(crate) runtime: Arc<JobRuntime>,
    pub(crate) bank: crate::HdfsBootstrapScope,
    pub(crate) header_sha: [u8; 32],
    pub(crate) handle_a: crate::HdfsExecutionHandle,
    pub(crate) handle_b: crate::HdfsExecutionHandle,
    pub(crate) ticket_a: [u8; 32],
    pub(crate) phase_one: Vec<u8>,
    pub(crate) phase_two: Vec<u8>,
    pub(crate) wrong_role: Vec<u8>,
}
impl ReaderJoinFixture {
    pub(crate) fn new() -> Self {
        Self::with_raw_caller(false)
    }
    pub(crate) fn raw_caller() -> Self {
        Self::with_raw_caller(true)
    }
    pub(crate) fn context(&self) -> CallContext {
        self.runtime.context.clone()
    }
    fn with_raw_caller(raw_caller: bool) -> Self {
        use prisena_format_plugin_contract::{
            grpc_wire::{CancelJobRequest, JobRequest, ReaderRangeSourceAuthority, job_request},
            native_job_request_prefix::{Prefix, Selector},
        };
        use prost::Message;
        let runtime = ordinary_role_runtime();
        let epoch = runtime.context.worker_epoch.as_deref().unwrap();
        let mut info = crate::hdfs_execution::tests::info();
        info.worker_epoch = epoch.to_owned();
        let profile = if raw_caller {
            crate::grpc::raw_control::tests::financial_profile()
        } else {
            crate::grpc::raw_request::tests::fixture_profile()
        };
        let predecode: crate::NativePredecodeProfile = if raw_caller {
            crate::grpc::raw_control::tests::predecode_profile
        } else {
            crate::grpc::raw_control::tests::reader_profile
        };
        info.bootstrap_values_predebited_bytes = profile.bootstrap.live_bytes;
        info.bootstrap_ipc_predebited_bytes = profile.bootstrap.ipc_bytes;
        let ticket_a = *b"0123456789abcdef0123456789abcdef";
        let ticket_b = *b"1123456789abcdef0123456789abcdef";
        let (fd, frame_a) =
            crate::source_metadata::tests::pregrant_fixture_from_info(&info, ticket_a, 1);
        let a = crate::source_metadata::Plan::predecode(
            fd,
            frame_a,
            epoch,
            predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle_a = a.original();
        let mut frozen = [0; 144];
        frame_a.encode(&mut frozen).unwrap();
        {
            let mut state = runtime.lock().unwrap();
            state.native_pregrant_highwater.admit(1).unwrap();
            state
                .jobs
                .native_prejobs
                .record_validated_epoch_original(&frozen, info.operation_deadline_ns)
                .unwrap();
            state.jobs.native_prejobs.insert(a).unwrap();
        }
        let bank = runtime
            .lock()
            .unwrap()
            .jobs
            .native_prejobs
            .test_actual_bootstrap(&ticket_a)
            .unwrap();
        let mut info_b = crate::hdfs_execution::tests::info();
        info_b.worker_epoch = epoch.to_owned();
        info_b.bootstrap_values_predebited_bytes = profile.bootstrap.live_bytes;
        info_b.bootstrap_ipc_predebited_bytes = profile.bootstrap.ipc_bytes;
        info_b.source_reference = "source-b".into();
        info_b.pregrant_nonce = [11; 32];
        info_b.initial_pregrant_nonce = [11; 32];
        let (fd, frame_b) =
            crate::source_metadata::tests::pregrant_fixture_from_info(&info_b, ticket_b, 2);
        let b = crate::source_metadata::Plan::predecode(
            fd,
            frame_b,
            epoch,
            predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle_b = b.original();
        {
            let mut state = runtime.lock().unwrap();
            state.native_pregrant_highwater.admit(2).unwrap();
            state.jobs.native_prejobs.insert(b).unwrap();
        }
        let submit = |request, source: &str, ticket: [u8; 32]| JobRequest {
            request,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                context: Some(runtime.context.clone()),
                owner: Some(owner(OwnerKind::Open, &info.window, "fixture-open")),
                operation_key: Some("fixture.open".into()),
                function_id: Some("fixture.open".into()),
                source_reference: Some(source.into()),
                source_authority: Some(SourceAuthority {
                    source_reference: Some(source.into()),
                    scope: Some(source_authority::Scope::ReaderRange(Box::new(
                        ReaderRangeSourceAuthority {
                            metadata_descriptor_ticket: Some(
                                std::str::from_utf8(&ticket).unwrap().into(),
                            ),
                        },
                    ))),
                }),
                ..Default::default()
            }))),
        };
        let request_a = submit(1, &info.source_reference, ticket_a);
        let request_b = submit(2, &info_b.source_reference, ticket_b);
        let ordinary = ordinary_role_request(&runtime, "ordinary-role-source");
        let role =
            stage_ordinary_role(&runtime, "h2-ordinary-role-7", "ordinary-role-source").unwrap();
        fn wire(
            request: &JobRequest,
            selector: Selector,
            epoch: u64,
            ticket: Option<&str>,
            id: Option<&str>,
        ) -> Vec<u8> {
            let raw = request.encode_to_vec();
            let mut prefix = [0; 256];
            Prefix {
                selector,
                request: request.request,
                connection_epoch: epoch,
                body_bytes: raw.len() as u32,
                body_sha256: Sha256::digest(&raw).into(),
                metadata_ticket: ticket,
                registered_id: id,
            }
            .encode(&mut prefix)
            .unwrap();
            let mut bytes = Vec::new();
            bytes.push(0);
            bytes.extend_from_slice(&((256 + raw.len()) as u32).to_be_bytes());
            bytes.extend_from_slice(&prefix);
            bytes.extend_from_slice(&raw);
            bytes
        }
        let a = wire(
            &request_a,
            Selector::NativeSubmit,
            runtime.context.connection_epoch,
            Some(std::str::from_utf8(&ticket_a).unwrap()),
            None,
        );
        let b = wire(
            &request_b,
            Selector::NativeSubmit,
            runtime.context.connection_epoch,
            Some(std::str::from_utf8(&ticket_b).unwrap()),
            None,
        );
        let o = wire(
            &ordinary,
            Selector::OrdinaryRegistered,
            runtime.context.connection_epoch,
            None,
            role.transfer_id.as_deref(),
        );
        let cancel = |request| JobRequest {
            request,
            body: Some(job_request::Body::Cancel(CancelJobRequest {
                context: Some(runtime.context.clone()),
                job: Some(JobReference {
                    job_id: Some("job-a".into()),
                }),
                cancellation_nonce: Some(format!("cancel-{request}")),
            })),
        };
        let c = wire(
            &cancel(8),
            Selector::KnownJob,
            runtime.context.connection_epoch,
            None,
            Some("job-a"),
        );
        let d = wire(
            &cancel(9),
            Selector::KnownJob,
            runtime.context.connection_epoch,
            None,
            Some("job-a"),
        );
        let wrong = wire(
            &ordinary,
            Selector::OrdinaryRegistered,
            runtime.context.connection_epoch,
            None,
            Some("unregistered-h2-role"),
        );
        Self {
            runtime,
            bank,
            header_sha: frame_a.header_sha256,
            handle_a,
            handle_b,
            ticket_a,
            phase_one: [a, b, o].concat(),
            phase_two: [c, d].concat(),
            wrong_role: wrong,
        }
    }
    pub(crate) fn bind_component_record_a(
        &self,
    ) -> (
        crate::native_job_events::NativeJobEventKeeper,
        crate::hdfs_execution::InitialCancellationCustody,
    ) {
        let mut state = self.runtime.lock().unwrap();
        let prepared = state
            .jobs
            .native_prejobs
            .claim_for_submit(std::str::from_utf8(&self.ticket_a).unwrap())
            .unwrap()
            .unwrap();
        let info = crate::hdfs_execution::tests::info();
        let admitted = prepared
            .bind(
                &info.source_reference,
                &info.window,
                self.runtime.context.worker_epoch.as_deref().unwrap(),
                "fixture.open",
                crate::grpc::raw_request::tests::fixture_profile(),
                "job-a",
            )
            .unwrap();
        let crate::source_metadata::AdmittedPlan {
            plan,
            execution,
            cancellation_control,
            native_events,
        } = admitted;
        let (event, keeper) = native_events.unwrap().into_owners();
        let mut record = widest_result_record(WidestResult::Generation);
        record.id = "job-a".into();
        record.class = ScheduleClass::Open;
        record.channel = 1;
        record.channel_open = true;
        record.state = JobState::Queued;
        record.result = None;
        record.publication = None;
        record.capture = None;
        record.private_request = Some(Vec::new());
        record.source_reference = Some(info.source_reference);
        record.process_epoch = self.runtime.context.worker_epoch.clone().unwrap();
        record.owner = owner(OwnerKind::Open, &info.window, "fixture-open");
        record.owner_key = OwnerKey::parse(&record.owner).unwrap();
        record.reader = Some(crate::reader_job::ReaderJob {
            retirement_group: 0,
            plan: Some(plan),
            execution,
            gate: None,
            native_events: Some(event),
            readiness: None,
            readiness_payment: None,
        });
        state.jobs.insert("job-a".into(), record).unwrap();
        (keeper, cancellation_control.unwrap())
    }
    pub(crate) fn remove_component_record_a(&self) {
        let record = self.runtime.lock().unwrap().jobs.remove("job-a");
        if let Some(event) = record
            .as_ref()
            .and_then(|record| record.reader.as_ref())
            .and_then(|reader| reader.native_events.as_ref())
        {
            // This financial fixture never constructs/emits any output event.
            // Real source settlement may not use this unpublished-only rule.
            event.close_if_never_started();
        }
        drop(record); // outside RuntimeState lock
    }
}

#[test]
fn actual_native_progress_uses_existing_channel_deadline_without_spawning_a_timer_task() {
    // No Tokio runtime is entered. A generic spawn from the native progress
    // callback would panic, so this exercises the real caller's branch.
    let fixture = ReaderJoinFixture::new();
    let (mut keeper, cancellation_control) = fixture.bind_component_record_a();
    let original = {
        let mut state = fixture.runtime.state.lock().unwrap();
        let job = state.jobs.get_mut("job-a").unwrap();
        job.progress = None;
        job.pending_progress = None;
        job.progress_updated_at = None;
        job.progress_flush_scheduled = false;
        job.result_disposition = ResultDisposition::Unspecified;
        job.native_store_event_original().unwrap().clone()
    };
    let progress = |completed| JobProgress {
        completed: Some(completed),
        ..Default::default()
    };
    fixture
        .runtime
        .update_progress("job-a", progress("1".into()));
    let first = fixture
        .runtime
        .next_native_channel_report(1)
        .unwrap()
        .unwrap();
    drop(first);
    fixture
        .runtime
        .update_progress("job-a", progress("2".into()));
    let deadline = fixture
        .runtime
        .native_channel_recheck_at(1)
        .unwrap()
        .unwrap();
    {
        let state = fixture.runtime.state.lock().unwrap();
        let job = state.jobs.get("job-a").unwrap();
        assert_eq!(
            job.progress.as_ref().unwrap().completed.as_deref(),
            Some("1")
        );
        assert_eq!(
            job.pending_progress.as_ref().unwrap().completed.as_deref(),
            Some("2")
        );
        assert_eq!(
            deadline,
            job.progress_updated_at.unwrap() + PROGRESS_INTERVAL
        );
        assert!(job.progress_flush_scheduled);
    }
    assert!(
        fixture
            .runtime
            .next_native_channel_report(1)
            .unwrap()
            .is_none()
    );
    {
        let mut state = fixture.runtime.state.lock().unwrap();
        state.jobs.get_mut("job-a").unwrap().progress_updated_at =
            Some(Instant::now() - PROGRESS_INTERVAL);
    }
    let second = fixture
        .runtime
        .next_native_channel_report(1)
        .unwrap()
        .unwrap();
    drop(second);
    {
        let state = fixture.runtime.state.lock().unwrap();
        let job = state.jobs.get("job-a").unwrap();
        assert_eq!(
            job.progress.as_ref().unwrap().completed.as_deref(),
            Some("2")
        );
        assert!(job.pending_progress.is_none());
        assert!(!job.progress_flush_scheduled);
    }
    assert!(
        fixture
            .runtime
            .native_channel_recheck_at(1)
            .unwrap()
            .is_none()
    );
    assert!(
        fixture
            .runtime
            .next_native_channel_report(1)
            .unwrap()
            .is_none()
    );
    original.seal_producer();
    fixture.remove_component_record_a();
    drop(original);
    drop(cancellation_control);
    // Financial mechanism test: no source producer or NativeAccepted proof.
    assert!(keeper.try_retire());
    assert!(!fixture.handle_a.usage().fault);
}
