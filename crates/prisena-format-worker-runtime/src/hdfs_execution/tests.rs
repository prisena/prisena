use super::*;
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use prisena_format_plugin_contract::reader_range::FrozenSource;

fn info() -> SourceInfo {
    SourceInfo {
        source_reference: "source-original".into(),
        connection_revision: "opaque-revision".into(),
        connection_id: "connection-original".into(),
        credential_binding_id: "binding-original".into(),
        source_correlation_epoch: 29,
        window: "window-original".into(),
        worker_epoch: "epoch-original".into(),
        metadata_bytes: 256,
        witness_fingerprint: [1; 32],
        source_readiness: [2; 32],
        release_nonce: [3; 32],
        pregrant_nonce: [4; 32],
        operation_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
        metadata_profile_digest: [5; 32],
        witness_predebited_bytes: 32 * 1024,
        open_control_predebited_bytes: 32 * 1024,
        display_name: "file.parquet".into(),
        display_path: "/fixture/file.parquet".into(),
    }
}
fn profile() -> HdfsOpenResourceProfile {
    HdfsOpenResourceProfile {
        metadata_profile_digest: [5; 32],
        execution_profile_digest: [6; 32],
        planning_bytes: 512,
        working_bytes: 512,
        quarantine_bytes: 512,
        control_bytes: 512,
        control_ipc_bytes: 512,
    }
}
fn original(info: &SourceInfo) -> HdfsExecutionOwner {
    HdfsExecutionOwner::import_original_open(
        profile(),
        info,
        "job-original",
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap()
}
fn partition(info: &SourceInfo, readiness: [u8; 32]) -> FormatPartitionGrant {
    FormatPartitionGrant {
        source: FrozenSource {
            correlation: Correlation {
                launch_nonce: [7; 32],
                reader_epoch: [8; 32],
                format_worker_epoch: native_identity_fingerprint(
                    NativeIdentity::FormatWorkerEpoch,
                    &info.worker_epoch,
                )
                .unwrap(),
                format_worker_readiness: readiness,
                job: native_identity_fingerprint(NativeIdentity::Job, "job-original").unwrap(),
                connection: native_identity_fingerprint(
                    NativeIdentity::Connection,
                    &info.connection_id,
                )
                .unwrap(),
                binding: native_identity_fingerprint(
                    NativeIdentity::CredentialBinding,
                    &info.credential_binding_id,
                )
                .unwrap(),
                source: native_identity_fingerprint(
                    NativeIdentity::RetainedSource,
                    &info.source_reference,
                )
                .unwrap(),
                source_readiness: info.source_readiness,
                witness_fingerprint: info.witness_fingerprint,
                credential_generation: [9; 32],
                funding_partition: [10; 32],
                connection_revision: info.source_correlation_epoch,
            },
            length: 8,
            operation_deadline_ns: info.operation_deadline_ns,
            generation_deadline_ns: info.operation_deadline_ns,
            remaining_range_requests: 4,
            remaining_ipc_stream_bytes: 8192,
        },
        partition_nonce: [11; 32],
        format_bytes: 4096,
        quarantine_bytes: 2048,
        ipc_live_bytes: 2048 + 512,
        owned_tasks: 1,
        queued_operations: 1,
    }
}
fn executing(info: &SourceInfo) -> (HdfsExecutionOwner, HdfsExecutionHandle) {
    let original = original(info);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    original
        .import_partition(partition(info, [12; 32]), &[12; 32], 8)
        .unwrap();
    original.descriptor_ready().unwrap();
    (original, handle)
}

#[test]
fn original_handles_share_one_finite_format_share_and_disjoint_quarantine() {
    let info = info();
    let (_original, handle) = executing(&info);
    let alias = handle.clone();
    assert!(handle.is_same_original(&alias));
    let other = original(&info).handle();
    assert!(!handle.is_same_original(&other));
    let retained = handle
        .reserve_retained(Layout::from_size_align(3000, 8).unwrap())
        .unwrap();
    assert_eq!(alias.usage().values_bytes, 3000);
    assert!(matches!(
        alias.reserve_working(Layout::from_size_align(585, 8).unwrap()),
        Err(HdfsExecutionError::Capacity)
    ));
    let quarantine = alias
        .reserve_range_quarantine(Layout::from_size_align(2048, 8).unwrap())
        .unwrap();
    assert_eq!(handle.usage().quarantine_bytes, 2048);
    assert!(matches!(
        handle.reserve_range_quarantine(Layout::new::<u8>()),
        Err(HdfsExecutionError::Capacity)
    ));
    drop(retained);
    assert_eq!(alias.usage().values_bytes, 0);
    drop(quarantine);
    assert_eq!(alias.usage().quarantine_bytes, 0);
}

#[test]
fn actual_join_does_not_retire_late_original_values_or_allow_new_allocations() {
    let info = info();
    let (original, handle) = executing(&info);
    let retained = handle
        .reserve_retained(Layout::from_size_align(1024, 8).unwrap())
        .unwrap();
    let work = handle
        .reserve_driver(Layout::from_size_align(512, 8).unwrap())
        .unwrap();
    // A live driver cannot be called joined merely because its wrapper ended.
    assert_eq!(
        original.producer_joined(),
        Err(HdfsExecutionError::Invariant)
    );
    // The invariant intentionally poisons this epoch; the actual loans remain
    // outstanding; a poisoned book keeps debt through later destruction.
    assert!(handle.usage().fault);
    assert_eq!(handle.usage().values_bytes, 1024);
    drop(work);
    drop(retained);
    assert_eq!(handle.usage().values_bytes, 1024); // poisoned debt is retained
}

#[test]
fn ordinary_join_preserves_late_p_and_its_drop_without_deadline_refund_shortcuts() {
    let info = info();
    let (original, handle) = executing(&info);
    let retained = handle
        .reserve_retained(Layout::from_size_align(1024, 8).unwrap())
        .unwrap();
    original.producer_joined().unwrap();
    original.burn();
    assert!(handle.usage().producer_joined);
    assert_eq!(handle.usage().values_bytes, 1024);
    assert!(matches!(
        handle.reserve_working(Layout::new::<u8>()),
        Err(HdfsExecutionError::Authority)
    ));
    drop(retained);
    assert_eq!(handle.usage().values_bytes, 0);
}

#[test]
fn wrong_original_identity_readiness_epoch_and_witness_are_not_a_payment_import() {
    let info = info();
    for mutation in 0..8 {
        let original = original(&info);
        original.begin_import().unwrap();
        original.witness_ready().unwrap();
        let mut grant = partition(&info, [12; 32]);
        match mutation {
            0 => grant.source.correlation.job[0] ^= 1,
            1 => grant.source.correlation.format_worker_epoch[0] ^= 1,
            2 => grant.source.correlation.source[0] ^= 1,
            3 => grant.source.correlation.source_readiness[0] ^= 1,
            4 => grant.source.correlation.connection[0] ^= 1,
            5 => grant.source.correlation.binding[0] ^= 1,
            6 => grant.source.correlation.connection_revision += 1,
            _ => grant.source.correlation.witness_fingerprint[0] ^= 1,
        }
        assert_eq!(
            original.import_partition(grant, &[12; 32], 8),
            Err(HdfsExecutionError::Authority)
        );
        original.burn();
        assert!(matches!(
            original.import_partition(partition(&info, [12; 32]), &[12; 32], 8),
            Err(HdfsExecutionError::Authority)
        ));
    }
}

#[test]
fn partition_and_descriptor_are_one_nonrenewable_original_attempt() {
    let info = info();
    let original = original(&info);
    original.begin_import().unwrap();
    original.witness_ready().unwrap();
    let grant = partition(&info, [12; 32]);
    assert_eq!(
        original.import_partition(grant, &[13; 32], 8),
        Err(HdfsExecutionError::Authority)
    );
    original.import_partition(grant, &[12; 32], 8).unwrap();
    assert_eq!(
        original.import_partition(grant, &[12; 32], 8),
        Err(HdfsExecutionError::Authority)
    );
    original.descriptor_ready().unwrap();
    assert_eq!(
        original.descriptor_ready(),
        Err(HdfsExecutionError::Authority)
    );
}

#[test]
fn incomplete_original_witness_or_zero_source_epoch_refuse_before_import() {
    let mut info = info();
    info.witness_predebited_bytes = info.metadata_bytes;
    assert!(matches!(
        HdfsExecutionOwner::import_original_open(
            profile(),
            &info,
            "job-original",
            CancellationToken::new(),
            CancellationToken::new()
        ),
        Err(HdfsExecutionError::Capacity)
    ));
    info.witness_predebited_bytes = 32 * 1024;
    info.source_correlation_epoch = 0;
    assert!(matches!(
        HdfsExecutionOwner::import_original_open(
            profile(),
            &info,
            "job-original",
            CancellationToken::new(),
            CancellationToken::new()
        ),
        Err(HdfsExecutionError::Authority)
    ));
}

#[test]
fn independent_subscription_waits_for_real_join_and_last_values_after_original_owner_drop() {
    use prisena_format_plugin_contract::grpc_wire::job_event;
    let info = info();
    let original = original(&info);
    let control = original
        .detach_settlement_control(crate::reader_retirement::ReaderRetirement::layout().unwrap())
        .unwrap();
    let observer = Arc::new(
        crate::reader_retirement::ReaderRetirement::new(
            7,
            "job-original",
            &info,
            Arc::new(tokio::sync::Notify::new()),
            control,
        )
        .unwrap(),
    );
    original.attach_retirement(&observer).unwrap();
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    original
        .import_partition(partition(&info, [12; 32]), &[12; 32], 8)
        .unwrap();
    original.descriptor_ready().unwrap();
    let late = handle
        .reserve_retained(Layout::from_size_align(1024, 8).unwrap())
        .unwrap();
    assert!(observer.take_event(7).unwrap().is_none());
    original.burn();
    original.producer_joined().unwrap();
    assert!(matches!(
        observer.take_event(7).unwrap().unwrap().event,
        Some(job_event::Event::ReaderWorkRetired(_))
    ));
    assert!(observer.take_event(7).unwrap().is_none());
    drop(original);
    drop(handle);
    // Dropped Job/owner and an empty producer are not last-alias release.
    assert!(observer.take_event(7).unwrap().is_none());
    drop(late);
    assert!(matches!(
        observer.take_event(7).unwrap().unwrap().event,
        Some(job_event::Event::ReaderAliasesReleased(_))
    ));
    assert!(matches!(
        observer.take_event(7).unwrap().unwrap().event,
        Some(job_event::Event::SourceReleased(_))
    ));
    assert!(observer.settled());
}

#[test]
fn prepartition_actual_join_is_distinct_and_its_original_control_move_never_recredits() {
    use prisena_format_plugin_contract::grpc_wire::job_event;
    let info = info();
    let original = original(&info);
    let quote = crate::reader_retirement::ReaderRetirement::layout().unwrap();
    let before = original
        .account
        .update(|state| Ok(state.capacity[Domain::OpenControl.index()]))
        .unwrap();
    let control = original.detach_settlement_control(quote).unwrap();
    assert_eq!(
        original
            .account
            .update(|state| Ok(state.capacity[Domain::OpenControl.index()]))
            .unwrap(),
        before - quote.size()
    );
    assert!(matches!(
        original.detach_settlement_control(quote),
        Err(HdfsExecutionError::Authority)
    ));
    let observer = Arc::new(
        crate::reader_retirement::ReaderRetirement::new(
            9,
            "job-original",
            &info,
            Arc::new(tokio::sync::Notify::new()),
            control,
        )
        .unwrap(),
    );
    original.attach_retirement(&observer).unwrap();
    original.begin_import().unwrap();
    original.burn();
    original.producer_joined().unwrap();
    assert!(observer.take_event(8).unwrap().is_none());
    assert!(matches!(
        observer.take_event(9).unwrap().unwrap().event,
        Some(job_event::Event::OpenImportWorkRetired(_))
    ));
    assert!(observer.take_event(9).unwrap().is_none());
    drop(original);
    assert!(matches!(
        observer.take_event(9).unwrap().unwrap().event,
        Some(job_event::Event::SourceReleased(_))
    ));
    assert!(observer.settled());
}

#[test]
fn held_or_forgotten_original_value_keeps_unknown_debt_until_actual_destruction() {
    use std::mem::ManuallyDrop;
    let info = info();
    let original = original(&info);
    let control = original
        .detach_settlement_control(crate::reader_retirement::ReaderRetirement::layout().unwrap())
        .unwrap();
    let observer = Arc::new(
        crate::reader_retirement::ReaderRetirement::new(
            10,
            "job-original",
            &info,
            Arc::new(tokio::sync::Notify::new()),
            control,
        )
        .unwrap(),
    );
    original.attach_retirement(&observer).unwrap();
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    original
        .import_partition(partition(&info, [12; 32]), &[12; 32], 8)
        .unwrap();
    original.descriptor_ready().unwrap();
    let mut held = ManuallyDrop::new(
        handle
            .reserve_range_quarantine(Layout::from_size_align(256, 8).unwrap())
            .unwrap(),
    );
    original.burn();
    original.producer_joined().unwrap();
    assert!(observer.take_event(10).unwrap().is_some());
    drop(original);
    drop(handle);
    assert!(observer.take_event(10).unwrap().is_none());
    assert!(!observer.settled());
    // Explicit test cleanup models the real backing destructor, never a timeout
    // or ACK-based rescue of a forgotten native allocation.
    unsafe { ManuallyDrop::drop(&mut held) };
    assert!(observer.take_event(10).unwrap().is_some());
    assert!(observer.take_event(10).unwrap().is_some());
    assert!(observer.settled());
}

#[test]
fn ipc_subshares_are_disjoint_and_late_quarantine_cannot_borrow_the_work_floor() {
    let info = info();
    let original = original(&info);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    let mut grant = partition(&info, [12; 32]);
    grant.ipc_live_bytes = 512 + 512;
    original.import_partition(grant, &[12; 32], 8).unwrap();
    original.descriptor_ready().unwrap();
    let work = handle
        .reserve_driver(Layout::from_size_align(512, 8).unwrap())
        .unwrap();
    let retained = handle
        .reserve_retained(Layout::from_size_align(3000, 8).unwrap())
        .unwrap();
    assert_eq!(handle.usage().ipc_live_bytes, 512);
    assert!(matches!(
        handle.reserve_range_quarantine(Layout::from_size_align(513, 1).unwrap()),
        Err(HdfsExecutionError::Capacity)
    ));
    let late = handle
        .reserve_range_quarantine(Layout::from_size_align(512, 1).unwrap())
        .unwrap();
    assert_eq!(handle.usage().ipc_live_bytes, 1024);
    drop(work);
    original.burn();
    original.producer_joined().unwrap();
    assert_eq!(handle.usage().ipc_live_bytes, 512);
    assert_eq!(handle.usage().values_bytes, 3000);
    drop(late);
    assert_eq!(handle.usage().ipc_live_bytes, 0);
    drop(retained);
}

#[test]
fn inadequate_ipc_control_or_values_subshare_refuses_without_partial_import() {
    let info = info();
    let original = original(&info);
    original.begin_import().unwrap();
    original.witness_ready().unwrap();
    let mut grant = partition(&info, [12; 32]);
    grant.ipc_live_bytes = 511;
    assert_eq!(
        original.import_partition(grant, &[12; 32], 8),
        Err(HdfsExecutionError::Capacity)
    );
    grant.ipc_live_bytes = 512 + 511;
    assert_eq!(
        original.import_partition(grant, &[12; 32], 8),
        Err(HdfsExecutionError::Capacity)
    );
    let handle = original.handle();
    assert_eq!(handle.usage().values_bytes, 0);
    assert_eq!(handle.usage().ipc_live_bytes, 0);
}

#[test]
fn genuinely_unlaunched_owner_retires_without_claiming_a_producer_join() {
    use prisena_format_plugin_contract::grpc_wire::job_event;
    let info = info();
    let original = original(&info);
    let control = original
        .detach_settlement_control(crate::reader_retirement::ReaderRetirement::layout().unwrap())
        .unwrap();
    let observer = Arc::new(
        crate::reader_retirement::ReaderRetirement::new(
            11,
            "job-original",
            &info,
            Arc::new(tokio::sync::Notify::new()),
            control,
        )
        .unwrap(),
    );
    original.attach_retirement(&observer).unwrap();
    let handle = original.handle();
    let gate = handle
        .reserve_open_control(Layout::from_size_align(32, 8).unwrap())
        .unwrap();
    original.begin_unlaunched_retirement().unwrap();
    assert!(observer.take_event(11).unwrap().is_none());
    drop(gate);
    original.finish_unlaunched_retirement().unwrap();
    assert!(!handle.usage().producer_joined);
    assert!(handle.usage().never_started_retired);
    assert!(matches!(
        observer.take_event(11).unwrap().unwrap().event,
        Some(job_event::Event::OpenImportWorkRetired(_))
    ));
    drop(original);
    drop(handle);
    assert!(matches!(
        observer.take_event(11).unwrap().unwrap().event,
        Some(job_event::Event::SourceReleased(_))
    ));
    assert!(observer.settled());
}

#[test]
fn same_original_work_scope_pays_client_and_kernel_without_a_second_total() {
    let info = info();
    let (original, handle) = executing(&info);
    let client = handle
        .start_driver_control(Layout::from_size_align(64, 8).unwrap())
        .unwrap();
    let remaining =
        profile().control_bytes - crate::hdfs_control::ScopeOwner::layout().unwrap().size() - 64;
    let kernel = handle
        .reserve_control(Layout::from_size_align(remaining, 1).unwrap())
        .unwrap();
    assert_eq!(handle.usage().work_bytes, profile().control_bytes);
    assert_eq!(handle.usage().ipc_live_bytes, profile().control_ipc_bytes);
    assert!(matches!(
        handle.reserve_control(Layout::new::<u8>()),
        Err(HdfsExecutionError::Capacity)
    ));
    assert_eq!(handle.usage().values_bytes, 0);
    drop(client);
    assert_eq!(handle.usage().work_bytes, profile().control_bytes);
    drop(kernel);
    assert_eq!(
        handle.account.control_scope.lock().unwrap().as_ptr(),
        Weak::<crate::hdfs_control::ScopeState>::new().as_ptr()
    );
    assert_eq!(handle.usage().work_bytes, 0);
    assert_eq!(handle.usage().ipc_live_bytes, 0);
    original.close_after_actual_join().unwrap();
    original.producer_joined().unwrap();
}

#[test]
fn consumed_host_completion_retains_generation_expiry_until_final_publication() {
    let info = info();
    let (original, handle) = executing(&info);
    handle.await_host_completion().unwrap();
    handle.accept_host_completion().unwrap();
    assert!(handle.check_completed_current().is_ok());
    assert!(handle.check_source_current().is_err());
    let projection = handle.reserve_retained(Layout::new::<u64>()).unwrap();
    drop(projection);
    original.close_after_actual_join().unwrap();
    original.producer_joined().unwrap();
    assert!(original.verify_publication().is_ok());
    original
        .account
        .update(|state| {
            state
                .partition
                .as_mut()
                .unwrap()
                .source
                .generation_deadline_ns = 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        original.verify_publication(),
        Err(HdfsExecutionError::Deadline)
    );
}

#[test]
fn hdfs_readonly_import_quote_covers_actual_components_and_refuses_oversized_backing() {
    use prisena_format_plugin_contract::reader_open_requirements::{
        SOURCE_STRING_CAPACITY_BOUNDS, import_quote,
    };
    let mut info = info();
    let layouts = crate::reader_description::import_layouts().unwrap();
    let quote = import_quote(&layouts, info.metadata_bytes).unwrap();
    let account = HdfsExecutionOwner::control_quote(&info).unwrap();
    let source = crate::AdapterSourceAuthority::reader_control_quote(&info).unwrap();
    assert!(quote.witness_bytes >= info.metadata_bytes + account + source.size());
    assert!(
        quote.open_control_bytes
            >= crate::reader_job::ReaderGate::control_layout()
                .unwrap()
                .size()
                + crate::reader_retirement::ReaderRetirement::layout()
                    .unwrap()
                    .size()
                + crate::reader_job::readiness_layout("job-original", &info)
                    .unwrap()
                    .size()
    );
    info.witness_predebited_bytes = quote.witness_bytes;
    info.open_control_predebited_bytes = quote.open_control_bytes;
    drop(original(&info));
    info.open_control_predebited_bytes -= 1;
    assert!(matches!(
        HdfsExecutionOwner::import_original_open(
            profile(),
            &info,
            "job-original",
            CancellationToken::new(),
            CancellationToken::new()
        ),
        Err(HdfsExecutionError::Capacity)
    ));
    info.open_control_predebited_bytes += 1;
    let mut revision = String::with_capacity(SOURCE_STRING_CAPACITY_BOUNDS[1] + 1);
    revision.push_str("short-final-revision");
    info.connection_revision = revision;
    assert!(matches!(
        HdfsExecutionOwner::import_original_open(
            profile(),
            &info,
            "job-original",
            CancellationToken::new(),
            CancellationToken::new()
        ),
        Err(HdfsExecutionError::Capacity)
    ));
}
