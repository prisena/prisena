use super::*;
use prisena_format_plugin_contract::grpc_wire::{
    RangeSourceFacts, RemoteRangeSourceAuthority, SupplyRangeChannelRequest,
};
use std::os::fd::AsFd;
use std::os::unix::net::{UnixDatagram, UnixStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn range_catalog() -> OperationCatalogV1 {
    let mut catalog = catalog();
    for operation in &mut catalog.operations {
        if matches!(
            operation.class,
            OperationClassV1::Open | OperationClassV1::LiveRead
        ) {
            operation
                .required_authority
                .push(OperationAuthorityKindV1::RemoteRangeRead);
        }
    }
    catalog
}

fn open_request(
    runtime: &JobRuntime,
    catalog: &OperationCatalogV1,
    sequence: u64,
) -> SubmitJobRequest {
    let mut request = request(
        catalog,
        sequence,
        "lifecycle.open",
        owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
        None,
        b"open",
    );
    let authority = request.source_authority.as_mut().unwrap();
    let source_authority::Scope::Local(local) = authority.scope.as_ref().unwrap() else {
        panic!("ordinary test Open must own a local delivery");
    };
    drop(
        runtime
            .descriptors
            .claim(local.descriptor_ticket.as_deref().unwrap())
            .unwrap(),
    );
    authority.scope = Some(source_authority::Scope::RemoteRange(
        RemoteRangeSourceAuthority {},
    ));
    request
}

fn supply_for(runtime: &JobRuntime, job_id: &str) -> SupplyRangeChannelRequest {
    let readiness = snapshot(runtime, job_id).credential_request.unwrap();
    SupplyRangeChannelRequest {
        context: Some(runtime.context.clone()),
        job: readiness.job,
        descriptor_ticket: None,
        source_reference: readiness.source_reference,
        deadline_ns: crate::source_range::monotonic_ns().unwrap() + 5_000_000_000,
        readiness_nonce: readiness.readiness_nonce,
        source: Some(RangeSourceFacts {
            source_length: Some(4),
            source_name: "source.parquet".into(),
            source_path: "loopback:///root/source.parquet".into(),
            source_revision: "loopback-00112233445566778899aabb".into(),
            modified_at: "2026-11-19T00:00:00Z".into(),
        }),
    }
}

fn send_right(
    runtime: &JobRuntime,
    request: &mut SupplyRangeChannelRequest,
    fd: &impl AsFd,
) -> Result<OwnedFd, Status> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let ticket = format!("eeeeeeeeeeeeeeee{sequence:016x}");
    HOST_LANE.with(|lane| {
        crate::descriptor_lane::tests::send(
            lane.borrow().as_ref().unwrap(),
            ticket.as_bytes(),
            &[fd.as_fd()],
        )
    });
    request.descriptor_ticket = Some(ticket);
    runtime.claim_range_descriptor(request)
}

fn supply(
    runtime: &Arc<JobRuntime>,
    mut request: SupplyRangeChannelRequest,
) -> (Result<ControlAck, Status>, tokio::net::UnixStream) {
    let (peer, right) = UnixStream::pair().unwrap();
    let claimed = send_right(runtime, &mut request, &right);
    assert!(claimed.is_ok());
    assert!(runtime.claim_range_descriptor(&request).is_err());
    let outcome = runtime.supply_range_channel(request, claimed);
    // Retain the sending socket until the Worker has claimed and answered it.
    drop(right);
    peer.set_nonblocking(true).unwrap();
    (outcome, tokio::net::UnixStream::from_std(peer).unwrap())
}

async fn assert_eof(mut peer: tokio::net::UnixStream) {
    let mut byte = [0];
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), peer.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0,
    );
}

fn assert_failure(runtime: &JobRuntime, id: &str, code: &str, subject: &str) {
    let snapshot = snapshot(runtime, id);
    assert_eq!(JobState::try_from(snapshot.state), Ok(JobState::Failed));
    let failure = snapshot.failure.unwrap();
    assert_eq!(failure.code.as_deref(), Some(code));
    assert_eq!(failure.subject.as_deref(), Some(subject));
    assert!(snapshot.result.is_none());
}

#[tokio::test]
async fn range_readiness_and_one_use_supply_preserve_the_installed_endpoint() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    use prisena_format_plugin_contract::range_channel::{HEADER_BYTES, Header, Kind};
    let mut open = open_request(&runtime, &catalog, 1);
    open.inline_private_json = b"range-open".to_vec();
    let id = submit(&runtime, open).unwrap();
    wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
    let ready = snapshot(&runtime, &id).credential_request.unwrap();
    assert!(ready.connection_revision.is_none());
    assert_eq!(ready.source_reference.as_deref(), Some("source-1"));
    assert!(
        runtime
            .supply_credentials(SupplyCredentialsRequest {
                job: ready.job,
                readiness_nonce: ready.readiness_nonce,
                source_reference: ready.source_reference,
                ..Default::default()
            })
            .is_err()
    );

    let grant = supply_for(&runtime, &id);
    let deadline_ns = grant.deadline_ns;
    let (accepted, mut peer) = supply(&runtime, grant.clone());
    assert_eq!(
        accepted.unwrap().disposition,
        AckDisposition::Installed as i32
    );
    let (duplicate, duplicate_peer) = supply(&runtime, grant);
    assert!(duplicate.is_err());
    assert_eof(duplicate_peer).await;
    let mut bytes = [0; HEADER_BYTES];
    tokio::time::timeout(Duration::from_secs(2), peer.read_exact(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    let request = Header::decode(&bytes)
        .unwrap()
        .validate_read(4, deadline_ns, 0)
        .unwrap();
    assert_eq!((request.offset, request.length), (0, 4));
    peer.write_all(
        &Header {
            kind: Kind::Data,
            request,
        }
        .encode()
        .unwrap(),
    )
    .await
    .unwrap();
    peer.write_all(b"data").await.unwrap();
    wait_for_state(&runtime, &id, JobState::Succeeded).await;
    let result = snapshot(&runtime, &id).result.unwrap();
    let session = result.published_session.unwrap().session_id.unwrap();
    {
        let state = runtime.lock().unwrap();
        let facts = state.session_owners[&session].source.range_facts().unwrap();
        assert_eq!(facts.source_length, Some(4));
        assert_eq!(facts.source_name, "source.parquet");
    }
    let mut byte = [0];
    assert_eq!(
        peer.try_read(&mut byte).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    runtime.terminal_snapshot_sent(&id);
    assert_eof(peer).await;
}

#[tokio::test]
async fn nonce_and_authority_refusals_close_their_claimed_right() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let id = submit(&runtime, open_request(&runtime, &catalog, 1)).unwrap();
    wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
    let original = supply_for(&runtime, &id);
    let mut stale = original.clone();
    stale.readiness_nonce = Some("not-current".into());
    let (status, peer) = supply(&runtime, stale);
    assert!(status.is_err());
    assert_eof(peer).await;
    assert_failure(&runtime, &id, "sourceUnavailable", "range-supply");
    let (retry, peer) = supply(&runtime, original);
    assert!(retry.is_err());
    assert_eof(peer).await;

    let mut legacy = open_request(&runtime, &catalog, 2);
    legacy.source_authority = Some(remote_source("source-2", "legacy-revision"));
    let legacy = submit(&runtime, legacy).unwrap();
    let (status, peer) = supply(&runtime, supply_for(&runtime, &legacy));
    assert!(status.is_err());
    assert_eof(peer).await;
    assert_eq!(
        snapshot(&runtime, &legacy).state,
        JobState::AwaitingCredentials as i32
    );
}

#[tokio::test]
async fn invalid_facts_deadlines_and_descriptor_type_fail_only_the_job() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let bad_supplies: [fn(&mut SupplyRangeChannelRequest); 10] = [
        |request| request.source = None,
        |request| request.source.as_mut().unwrap().source_length = None,
        |request| request.source.as_mut().unwrap().source_name = "é".repeat(513),
        |request| request.source.as_mut().unwrap().source_path = "p".repeat(8193),
        |request| request.source.as_mut().unwrap().source_revision.push('\n'),
        |request| request.source.as_mut().unwrap().source_name.insert(0, ' '),
        |request| request.source.as_mut().unwrap().modified_at = "2026-11-19T00:00:00+08:00".into(),
        |request| request.source.as_mut().unwrap().modified_at = "2026-11-31T00:00:00Z".into(),
        |request| request.deadline_ns = 0,
        |request| request.deadline_ns = u64::MAX,
    ];
    let next_sequence = bad_supplies.len() as u64 + 1;
    for (index, change) in bad_supplies.into_iter().enumerate() {
        let id = submit(&runtime, open_request(&runtime, &catalog, index as u64 + 1)).unwrap();
        let mut grant = supply_for(&runtime, &id);
        change(&mut grant);
        let (status, peer) = supply(&runtime, grant);
        assert!(status.is_err());
        assert_eof(peer).await;
        assert_failure(&runtime, &id, "sourceUnavailable", "range-supply");
    }
    let id = submit(&runtime, open_request(&runtime, &catalog, next_sequence)).unwrap();
    let mut grant = supply_for(&runtime, &id);
    let (_peer, right) = UnixDatagram::pair().unwrap();
    let claimed = send_right(&runtime, &mut grant, &right);
    assert!(claimed.is_ok());
    assert!(runtime.supply_range_channel(grant, claimed).is_err());
    assert_failure(&runtime, &id, "sourceUnavailable", "range-supply");
}

#[tokio::test]
async fn supply_wait_uses_the_job_policy_timeout() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let mut policy = WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default());
    policy.credential_wait_seconds = 1;
    let id = submit(
        &runtime,
        with_job_policy(open_request(&runtime, &catalog, 1), policy),
    )
    .unwrap();
    wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
    wait_for_state(&runtime, &id, JobState::Failed).await;
    assert_failure(&runtime, &id, "sourceUnavailable", "range-supply");
}

#[tokio::test]
async fn expired_readiness_cannot_be_supplied_before_the_timer_runs() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let id = submit(&runtime, open_request(&runtime, &catalog, 1)).unwrap();
    let grant = supply_for(&runtime, &id);
    runtime
        .lock()
        .unwrap()
        .jobs
        .get_mut(&id)
        .unwrap()
        .supply_expires_at = Some(Instant::now() - Duration::from_millis(1));
    let (status, peer) = supply(&runtime, grant);
    assert_eq!(status.unwrap_err().code(), tonic::Code::DeadlineExceeded);
    assert_eof(peer).await;
    assert_failure(&runtime, &id, "sourceUnavailable", "range-supply");
}

#[tokio::test]
async fn range_deadline_during_result_preparation_refuses_publication() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let preparing = Arc::new(Notify::new());
    let (release, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    *runtime.preparation_hook.lock().unwrap() = Some(Arc::new({
        let preparing = preparing.clone();
        move || {
            preparing.notify_one();
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    }));
    let id = submit(&runtime, open_request(&runtime, &catalog, 1)).unwrap();
    let mut grant = supply_for(&runtime, &id);
    grant.deadline_ns = crate::source_range::monotonic_ns().unwrap() + 500_000_000;
    let (installed, peer) = supply(&runtime, grant);
    installed.unwrap();
    tokio::time::timeout(Duration::from_secs(2), preparing.notified())
        .await
        .unwrap();
    assert_eof(peer).await;
    release.send(()).unwrap();
    wait_for_state(&runtime, &id, JobState::Failed).await;
    assert_failure(&runtime, &id, "readDeadlineExceeded", "source");
}

#[tokio::test]
async fn later_jobs_match_the_session_length_and_revision() {
    let (runtime, _stop, catalog) = runtime_with_catalog(
        JobRuntimePolicy::default(),
        TestAdapter::new(),
        range_catalog(),
    );
    let open = submit(&runtime, open_request(&runtime, &catalog, 1)).unwrap();
    let (status, _peer) = supply(&runtime, supply_for(&runtime, &open));
    status.unwrap();
    wait_for_state(&runtime, &open, JobState::Succeeded).await;
    let result = snapshot(&runtime, &open).result.unwrap();
    let session = result
        .published_session
        .as_ref()
        .unwrap()
        .session_id
        .clone()
        .unwrap();
    assert_eq!(
        runtime.acknowledge_result(result).unwrap().disposition,
        AckDisposition::Claimed as i32
    );

    for (sequence, length, revision) in [
        (2, Some(5), "loopback-00112233445566778899aabb"),
        (3, Some(4), "loopback-bbaa99887766554433221100"),
    ] {
        let preview = submit(
            &runtime,
            request(
                &catalog,
                sequence,
                "lifecycle.logical-preview",
                owner(OwnerKind::Session, "window-1", &session),
                Some(&session),
                b"preview",
            ),
        )
        .unwrap();
        let mut grant = supply_for(&runtime, &preview);
        let facts = grant.source.as_mut().unwrap();
        facts.source_length = length;
        facts.source_revision = revision.into();
        let (status, peer) = supply(&runtime, grant);
        assert!(status.is_err());
        assert_eof(peer).await;
        assert_failure(&runtime, &preview, "sourceChanged", "revision");
    }
    let state = runtime.lock().unwrap();
    let facts = state.session_owners[&session].source.range_facts().unwrap();
    assert_eq!(facts.source_length, Some(4));
    assert_eq!(facts.source_revision, "loopback-00112233445566778899aabb");
}
