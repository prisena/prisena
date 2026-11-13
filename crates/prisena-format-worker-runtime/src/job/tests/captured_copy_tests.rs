//! Captured-copy grants (ADR-0242) through the Job runtime: Submit owns the
//! copy's read-only right, only an operation that declares
//! `CapturedCopyRead` admits it, and Session release retires it exactly as a
//! local file's right.

use super::*;
use prisena_format_plugin_contract::captured_copy::{
    CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
    CapturedCopyProvenance, CapturedCopyTimePrecision,
};
use std::os::fd::AsFd;

fn provenance(size: u64) -> CapturedCopyProvenance {
    CapturedCopyProvenance {
        protocol: CapturedCopyProtocol::Ftps,
        endpoint_display: "ftps://files.example.test:990".into(),
        path_display: "ftps://files.example.test:990/pub/orders.parquet".into(),
        size,
        content_sha256: [0x3c; 32],
        server_modified: CapturedCopyModifiedTime {
            unix_seconds: 1_793_000_000,
            nanoseconds: 250_000_000,
            precision: CapturedCopyTimePrecision::Milliseconds,
        },
        capture_started_unix_millis: 1_793_000_100_000,
        capture_completed_unix_millis: 1_793_000_100_900,
        checks: vec![
            CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
            CapturedCopyCheck::AuthenticatedStreamEnd,
        ],
        length_basis: CapturedCopyLengthBasis::Exact,
    }
}

/// A read-only copy whose name is gone, as the Host delivers it.
fn unnamed_copy(bytes: &[u8]) -> File {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("copy");
    std::fs::write(&path, bytes).unwrap();
    let copy = File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    copy
}

/// How many of this process's descriptors name `copy`'s object.
fn held(copy: &std::fs::Metadata) -> usize {
    std::fs::read_dir("/dev/fd")
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<libc::c_int>().ok())
        .filter(|descriptor| {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: fstat borrows the enumerated descriptor and writes stat
            // on success; one closed during enumeration is skipped.
            (unsafe { libc::fstat(*descriptor, stat.as_mut_ptr()) } == 0) && {
                // SAFETY: a successful fstat initialized the whole value.
                let stat = unsafe { stat.assume_init() };
                stat.st_dev == copy.dev() as libc::dev_t && stat.st_ino == copy.ino() as libc::ino_t
            }
        })
        .count()
}

/// An Open of `copy` under a captured-copy grant, its right delivered on
/// this thread's lane. The helper's ordinary local delivery is retired first.
fn copy_open(
    runtime: &JobRuntime,
    catalog: &OperationCatalogV1,
    sequence: u64,
    copy: &File,
    stated: &CapturedCopyProvenance,
) -> SubmitJobRequest {
    let mut request = request(
        catalog,
        sequence,
        "lifecycle.open",
        owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
        None,
        b"open",
    );
    let Some(source_authority::Scope::Local(local)) = request
        .source_authority
        .as_ref()
        .and_then(|authority| authority.scope.as_ref())
    else {
        panic!("the Open helper carries a local grant");
    };
    drop(
        runtime
            .descriptors
            .claim(local.descriptor_ticket.as_deref().unwrap())
            .unwrap(),
    );
    let ticket = format!("{:032x}", 0xc0_u128 << 64 | u128::from(sequence));
    HOST_LANE.with(|lane| {
        crate::descriptor_lane::tests::send(
            lane.borrow().as_ref().unwrap(),
            ticket.as_bytes(),
            &[copy.as_fd()],
        )
    });
    let mut wire = stated.to_wire().unwrap();
    wire.descriptor_ticket = Some(ticket);
    request.source_authority = Some(SourceAuthority {
        source_reference: Some(format!("source-{sequence}")),
        scope: Some(source_authority::Scope::CapturedCopy(Box::new(wire))),
    });
    request
}

/// The lifecycle catalog with `CapturedCopyRead` added to the operations
/// `declares` selects.
fn declaring(declares: impl Fn(&OperationDeclarationV1) -> bool) -> OperationCatalogV1 {
    let mut catalog = catalog();
    for operation in &mut catalog.operations {
        if declares(operation) {
            operation
                .required_authority
                .push(OperationAuthorityKindV1::CapturedCopyRead);
        }
    }
    catalog
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_operation_that_does_not_declare_captured_copies_refuses_one_and_closes_its_right() {
    let local_only = {
        let mut catalog = catalog();
        for operation in &mut catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation.required_authority = vec![OperationAuthorityKindV1::LocalFileRead];
            }
        }
        catalog
    };
    // Neither the local-file-and-remote fixture nor a local-file-only Open
    // reads a copy: a copy satisfies no other source declaration (B-R25).
    for catalog in [catalog(), local_only] {
        let (runtime, _, catalog) =
            runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), catalog);
        let copy = unnamed_copy(b"orders");
        let identity = copy.metadata().unwrap();
        let request = copy_open(&runtime, &catalog, 1, &copy, &provenance(6));
        let refused = submit(&runtime, request).unwrap_err();
        assert_eq!(refused.code(), tonic::Code::PermissionDenied);
        assert!(runtime.lock().unwrap().jobs.is_empty());
        // Submit claimed the right before refusing, then closed it: only the
        // test's own descriptor still names the copy.
        assert_eq!(held(&identity), 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_declared_captured_copy_opens_a_session_that_reads_it_until_release() {
    let catalog = declaring(|operation| {
        matches!(
            operation.class,
            OperationClassV1::Open | OperationClassV1::LiveRead | OperationClassV1::EngineExecution
        )
    });
    let (runtime, _, catalog) =
        runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), catalog);
    let copy = unnamed_copy(b"captured orders");
    let identity = copy.metadata().unwrap();
    let stated = provenance(15);
    let id = submit(&runtime, copy_open(&runtime, &catalog, 1, &copy, &stated)).unwrap();
    // A copy is not remote: it waits for no credential.
    wait_for_state(&runtime, &id, JobState::Succeeded).await;
    let result = snapshot(&runtime, &id).result.unwrap();
    let session_id = result
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    runtime.acknowledge_result(result).unwrap();
    let source = runtime.lock().unwrap().session_owners[&session_id]
        .source
        .clone();
    assert!(source.is_captured_copy());
    assert_eq!(source.connection_revision(), None);
    {
        use std::os::unix::fs::FileExt;
        let (file, provenance) = source.captured_copy_file().unwrap();
        let mut bytes = vec![0; 32];
        let read = file.descriptor().read_at(&mut bytes, 0).unwrap();
        assert_eq!(&bytes[..read], b"captured orders");
        assert_eq!(provenance, stated);
    }
    // The Session's live reads run on the same declared copy.
    let preview = submit(
        &runtime,
        request(
            &catalog,
            2,
            "lifecycle.logical-preview",
            owner(OwnerKind::Session, "window-1", &session_id),
            Some(&session_id),
            b"preview",
        ),
    )
    .unwrap();
    wait_for_state(&runtime, &preview, JobState::Succeeded).await;
    assert_eq!(held(&identity), 2);
    runtime
        .release_session(
            owner(OwnerKind::Session, "window-1", &session_id),
            SessionReference {
                session_id: Some(session_id.clone()),
            },
        )
        .unwrap();
    assert_eq!(
        source.captured_copy_file().unwrap_err(),
        AdapterSourceAccessError::Released
    );
    assert_eq!(held(&identity), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_read_whose_operation_omits_captured_copies_is_refused() {
    let catalog = declaring(|operation| operation.class == OperationClassV1::Open);
    let (runtime, _, catalog) =
        runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), catalog);
    let copy = unnamed_copy(b"copy");
    let id = submit(
        &runtime,
        copy_open(&runtime, &catalog, 1, &copy, &provenance(4)),
    )
    .unwrap();
    wait_for_state(&runtime, &id, JobState::Succeeded).await;
    let result = snapshot(&runtime, &id).result.unwrap();
    let session_id = result
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    runtime.acknowledge_result(result).unwrap();
    assert_eq!(
        submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.logical-preview",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"preview",
            ),
        )
        .unwrap_err()
        .code(),
        tonic::Code::PermissionDenied
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_captured_copy_right_is_claimed_once_by_its_ticket() {
    let catalog = declaring(|operation| operation.class == OperationClassV1::Open);
    let (runtime, _, catalog) =
        runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), catalog);
    let copy = unnamed_copy(b"once");
    let identity = copy.metadata().unwrap();
    let request = copy_open(&runtime, &catalog, 1, &copy, &provenance(4));
    let Ok(claimed) = runtime.claim_submission_descriptors(&request) else {
        panic!("the first Submit claims the delivered right");
    };
    let Err(replayed) = runtime.claim_submission_descriptors(&request) else {
        panic!("a ticket names one right once");
    };
    assert_eq!(replayed.code(), tonic::Code::FailedPrecondition);
    assert_eq!(held(&identity), 2);
    drop(claimed);
    assert_eq!(held(&identity), 1);
    // A replayed Submit finds no right to install.
    assert_eq!(
        submit(&runtime, request).unwrap_err().code(),
        tonic::Code::FailedPrecondition
    );
}

#[test]
fn actual_ordinary_captured_open_authority_correlation_requires_the_real_copy_right() {
    use prisena_format_plugin_contract::native_job_request_prefix::{
        OrdinaryRole, Prefix, Selector,
    };
    use prost::Message;
    let selected = declaring(|op| op.class == OperationClassV1::Open);
    let (runtime, _, selected) =
        runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), selected);
    let copy = unnamed_copy(b"once");
    let identity = copy.metadata().unwrap();
    let mut submit = copy_open(&runtime, &selected, 7, &copy, &provenance(4));
    submit.context = Some(runtime.context.clone());
    assert!(submit.source_reference.is_none());
    assert!(submit.connection_revision.is_none());
    let authority = submit.source_authority.as_ref().unwrap();
    let source = authority.source_reference.clone().unwrap();
    let Some(source_authority::Scope::CapturedCopy(copy_authority)) = authority.scope.as_ref()
    else {
        panic!("copy authority")
    };
    let ticket = copy_authority.descriptor_ticket.clone().unwrap();
    runtime.before_control_copy().unwrap();
    assert!(runtime.descriptors.has_pending_ordinary_ticket(&ticket));
    assert_eq!(held(&identity), 2);
    let actual = JobRequest {
        request: 7,
        body: Some(job_request::Body::Submit(Box::new(submit))),
    };
    let baseline = runtime.lock().unwrap().queued_parameter_bytes;
    let receipt = stage_actual_ordinary_request(
        &runtime,
        "actual-copy-open-role",
        &actual,
        OrdinaryRole::CapturedCopyDescriptor,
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
    let mut changed = actual.clone();
    let Some(job_request::Body::Submit(submit)) = changed.body.as_mut() else {
        panic!("Submit")
    };
    submit.connection_revision = Some("foreign-revision".into());
    assert!(!runtime.raw_request_matches(1, &prefix, &changed, &authority));
    let fd = runtime.descriptors.claim_pending_only(&ticket).unwrap();
    assert!(!runtime.raw_request_matches(1, &prefix, &actual, &authority));
    assert!(runtime.descriptors.claim_pending_only(&ticket).is_err());
    drop(fd);
    assert_eq!(held(&identity), 1);
    drop(authority);
    assert_eq!(runtime.lock().unwrap().queued_parameter_bytes, baseline);
}
