use super::*;
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use prisena_format_plugin_contract::reader_range::FrozenSource;

pub(crate) fn info() -> SourceInfo {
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
        initial_pregrant_nonce: [4; 32],
        pregrant_nonce: [4; 32],
        operation_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
        metadata_profile_digest: [5; 32],
        witness_predebited_bytes: 32 * 1024,
        open_control_predebited_bytes: 32 * 1024,
        bootstrap_values_predebited_bytes: 32 * 1024,
        bootstrap_ipc_predebited_bytes: 16 * 1024,
        display_name: "file.parquet".into(),
        display_path: "/fixture/file.parquet".into(),
    }
}
pub(crate) fn profile() -> HdfsOpenResourceProfile {
    HdfsOpenResourceProfile {
        bootstrap:
            prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements {
                live_bytes: 32 * 1024,
                ipc_bytes: 16 * 1024,
            },
        metadata_profile_digest: [5; 32],
        execution_profile_digest: [6; 32],
        planning_bytes: 512,
        working_bytes: 512,
        quarantine_bytes: 512,
        control_bytes: 512,
        control_ipc_bytes: 512,
        output_ipc_bytes: 256,
    }
}
fn original(info: &SourceInfo) -> HdfsExecutionOwner {
    original_on_channel(info, 1)
}
fn original_on_channel(info: &SourceInfo, channel: u64) -> HdfsExecutionOwner {
    let owner = HdfsExecutionOwner::import_original_open(
        profile(),
        info,
        "job-original",
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    owner
        .prepare_retirements(channel, info, &Arc::new(tokio::sync::Notify::new()))
        .unwrap();
    owner
}
// Component writer boundary only; actual socket sends/physical teardown have
// their own direct-lane tests and do not derive proof from this helper.
fn sent_kind(
    actor: &crate::reader_retirement::ReaderRetirement,
    channel: u64,
) -> Option<prisena_format_plugin_contract::reader_retirement::Kind> {
    let frame = actor.peek_frame(channel).unwrap()?;
    let kind = prisena_format_plugin_contract::reader_retirement::Message::decode(&frame)
        .unwrap()
        .kind;
    actor.sent(&frame).unwrap();
    Some(kind)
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
        ipc_live_bytes: 2048 + 512 + 256,
        owned_tasks: 1,
        queued_operations: 1,
    }
}
pub(crate) fn executing_with_changed(
    info: &SourceInfo,
) -> (
    HdfsExecutionOwner,
    HdfsExecutionHandle,
    Arc<tokio::sync::Notify>,
) {
    let (owner, handle) = executing(info);
    let changed = owner.observed_retirement(Role::OpenImport).changed_signal();
    (owner, handle, changed)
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
fn actual_join_is_latched_without_returning_live_work_or_values_and_blocks_new_borrows() {
    let info = info();
    let (original, handle) = executing(&info);
    let retained = handle
        .reserve_retained(Layout::from_size_align(1024, 8).unwrap())
        .unwrap();
    let work = handle
        .reserve_driver(Layout::from_size_align(512, 8).unwrap())
        .unwrap();
    original.producer_joined().unwrap();
    assert!(handle.usage().producer_joined);
    assert!(!handle.usage().work_retired);
    assert!(!handle.usage().fault);
    assert_eq!(handle.usage().work_bytes, 512);
    assert_eq!(handle.usage().values_bytes, 1024);
    assert!(matches!(
        handle.reserve_working(Layout::new::<u8>()),
        Err(HdfsExecutionError::Authority)
    ));
    drop(work);
    assert!(handle.usage().work_retired);
    assert_eq!(handle.usage().work_bytes, 0);
    assert_eq!(handle.usage().values_bytes, 1024);
    drop(retained);
    assert_eq!(handle.usage().values_bytes, 0);
    assert!(!handle.usage().fault);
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
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    let info = info();
    let original = original_on_channel(&info, 7);
    let source = original.observed_retirement(Role::SourceRoot);
    let import = original.observed_retirement(Role::OpenImport);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    original
        .import_partition(partition(&info, [12; 32]), &[12; 32], 8)
        .unwrap();
    let format = original.observed_retirement(Role::Format);
    original.descriptor_ready().unwrap();
    let late = handle
        .reserve_retained(Layout::from_size_align(1024, 8).unwrap())
        .unwrap();
    assert_eq!(sent_kind(&format, 7), None);
    original.burn();
    original.producer_joined().unwrap();
    assert_eq!(sent_kind(&import, 7), Some(Kind::ImportWorkRetired));
    assert_eq!(sent_kind(&import, 7), Some(Kind::BootstrapValuesRetired));
    assert_eq!(sent_kind(&format, 7), Some(Kind::WorkRetired));
    assert_eq!(sent_kind(&format, 7), None);
    drop(original);
    drop(handle);
    assert_eq!(sent_kind(&format, 7), None);
    assert_eq!(sent_kind(&source, 7), None);
    drop(late);
    assert_eq!(sent_kind(&format, 7), Some(Kind::ValuesReleased));
    assert_eq!(sent_kind(&source, 7), Some(Kind::SourceReleased));
    assert!(format.ready());
    assert!(source.ready());
    assert!(import.ready());
}

#[test]
fn prepartition_actual_join_is_distinct_and_its_original_control_move_never_recredits() {
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    let info = info();
    let original = original_on_channel(&info, 9);
    let quote = crate::reader_retirement::ReaderRetirement::layout().unwrap();
    assert_eq!(
        original
            .account
            .update(|s| Ok(s.capacity[Domain::OpenControl.index()]))
            .unwrap(),
        info.open_control_predebited_bytes - quote.size()
    );
    assert!(matches!(
        original.detach_settlement_control(Role::OpenImport, quote),
        Err(HdfsExecutionError::Authority)
    ));
    let source = original.observed_retirement(Role::SourceRoot);
    let import = original.observed_retirement(Role::OpenImport);
    original.begin_import().unwrap();
    original.burn();
    original.producer_joined().unwrap();
    assert_eq!(sent_kind(&import, 8), None);
    assert_eq!(sent_kind(&import, 9), Some(Kind::ImportWorkRetired));
    assert_eq!(sent_kind(&import, 9), Some(Kind::BootstrapValuesRetired));
    assert_eq!(sent_kind(&import, 9), None);
    assert_eq!(sent_kind(&source, 9), None);
    drop(original);
    assert_eq!(sent_kind(&source, 9), Some(Kind::SourceReleased));
    assert!(source.ready());
    assert!(import.ready());
}

#[test]
fn held_or_forgotten_original_value_keeps_unknown_debt_until_actual_destruction() {
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    use std::mem::ManuallyDrop;
    let info = info();
    let original = original_on_channel(&info, 10);
    let source = original.observed_retirement(Role::SourceRoot);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    original
        .import_partition(partition(&info, [12; 32]), &[12; 32], 8)
        .unwrap();
    let format = original.observed_retirement(Role::Format);
    original.descriptor_ready().unwrap();
    let mut held = ManuallyDrop::new(
        handle
            .reserve_range_quarantine(Layout::from_size_align(256, 8).unwrap())
            .unwrap(),
    );
    original.burn();
    original.producer_joined().unwrap();
    assert_eq!(sent_kind(&format, 10), Some(Kind::WorkRetired));
    drop(original);
    drop(handle);
    assert_eq!(sent_kind(&format, 10), None);
    assert!(!format.ready());
    assert_eq!(sent_kind(&source, 10), None);
    // Explicitly destroy the real owned backing; no timeout/ACK rescue.
    unsafe { ManuallyDrop::drop(&mut held) };
    assert_eq!(sent_kind(&format, 10), Some(Kind::ValuesReleased));
    assert_eq!(sent_kind(&source, 10), Some(Kind::SourceReleased));
    assert!(format.ready());
    assert!(source.ready());
}

#[test]
fn ipc_subshares_are_disjoint_and_late_quarantine_cannot_borrow_the_work_floor() {
    let info = info();
    let original = original(&info);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    let mut grant = partition(&info, [12; 32]);
    let original_ipc_cap = grant.ipc_live_bytes;
    let mut underfunded = grant;
    underfunded.ipc_live_bytes = 512 + 512;
    assert_eq!(
        original.import_partition(underfunded, &[12; 32], 8),
        Err(HdfsExecutionError::Capacity),
        "old implicit remainder has no independently reserved output share"
    );
    // This fixture tests a 512-byte Q floor, not the helper's larger optional
    // 2048-byte Q grant. Tighten the live grant to its exact tested floor and
    // state the output share explicitly INSIDE the existing original IPC cap.
    grant.quarantine_bytes = 512;
    grant.ipc_live_bytes = 512 + 512 + profile().output_ipc_bytes as u64;
    assert!(grant.ipc_live_bytes <= original_ipc_cap);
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
    use prisena_format_plugin_contract::reader_retirement::{Kind, Message, Role};
    let info = info();
    let original = original_on_channel(&info, 11);
    let source = original.observed_retirement(Role::SourceRoot);
    let import = original.observed_retirement(Role::OpenImport);
    let handle = original.handle();
    let gate = handle
        .reserve_open_control(Layout::from_size_align(32, 8).unwrap())
        .unwrap();
    original.begin_unlaunched_retirement().unwrap();
    assert_eq!(sent_kind(&import, 11), None);
    drop(gate);
    original.finish_unlaunched_retirement().unwrap();
    assert!(!handle.usage().producer_joined);
    assert!(handle.usage().never_started_retired);
    let frame = import.peek_frame(11).unwrap().unwrap();
    let receipt = Message::decode(&frame).unwrap();
    assert_eq!(receipt.kind, Kind::ImportWorkRetired);
    assert_eq!(receipt.payload, [2]);
    import.sent(&frame).unwrap();
    assert_eq!(sent_kind(&import, 11), Some(Kind::BootstrapValuesRetired));
    drop(original);
    drop(handle);
    assert_eq!(sent_kind(&source, 11), Some(Kind::SourceReleased));
    assert!(source.ready());
    assert!(import.ready());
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
    complete_through_actual_range_gate_and_bound_receipt(&original, &handle, &info, false);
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

#[test]
fn output_ipc_cannot_borrow_quarantine_or_work_and_each_real_backing_competes_in_original_values() {
    let info = info();
    let (_original, handle) = executing(&info);
    let output = handle
        .reserve_output_backing(Layout::array::<u8>(256).unwrap())
        .unwrap();
    let quarantine = handle
        .reserve_range_quarantine(Layout::array::<u8>(2048).unwrap())
        .unwrap();
    let work = handle
        .reserve_driver(Layout::array::<u8>(512).unwrap())
        .unwrap();
    assert_eq!(handle.usage().values_bytes, 256);
    assert_eq!(handle.usage().quarantine_bytes, 2048);
    assert_eq!(handle.usage().work_bytes, 512);
    assert_eq!(handle.usage().ipc_live_bytes, 256 + 2048 + 512);
    assert!(matches!(
        handle.reserve_output_alias_ipc(1),
        Err(HdfsExecutionError::Capacity)
    ));
    drop(quarantine);
    drop(work);
    assert_eq!(handle.usage().ipc_live_bytes, 256);
    assert!(
        matches!(
            handle.reserve_output_backing(Layout::new::<u8>()),
            Err(HdfsExecutionError::Capacity)
        ),
        "unused Q and WORK cannot fund output IPC"
    );
    drop(output);
    assert_eq!(handle.usage().values_bytes, 0);
    assert_eq!(handle.usage().ipc_live_bytes, 0);
}
#[test]
fn output_alias_ipc_delays_values_receipt_after_original_backing_bytes_reach_zero() {
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    let info = info();
    let (original, handle) = executing(&info);
    let format = original.observed_retirement(Role::Format);
    let bytes = handle
        .reserve_retained(Layout::array::<u8>(32).unwrap())
        .unwrap();
    let ipc = handle.reserve_output_alias_ipc(64).unwrap();
    original.close_after_actual_join().unwrap();
    original.producer_joined().unwrap();
    assert_eq!(sent_kind(&format, 1), Some(Kind::WorkRetired));
    drop(bytes);
    assert_eq!(handle.usage().values_bytes, 0);
    assert_eq!(handle.usage().ipc_live_bytes, 64);
    assert_eq!(
        sent_kind(&format, 1),
        None,
        "physical IPC alias is independent debt after live bytes retire"
    );
    drop(ipc);
    assert_eq!(sent_kind(&format, 1), Some(Kind::ValuesReleased));
    assert_eq!(handle.usage().ipc_live_bytes, 0);
}
#[test]
fn inadequate_disjoint_output_grant_refuses_before_future_control_or_partition_is_consumed() {
    let info = info();
    let original = original(&info);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    let mut bad = partition(&info, [12; 32]);
    bad.ipc_live_bytes = bad.quarantine_bytes + profile().control_ipc_bytes as u64;
    assert_eq!(
        original.import_partition(bad, &[12; 32], 8),
        Err(HdfsExecutionError::Capacity)
    );
    assert_eq!(handle.usage().values_bytes, 0);
    assert_eq!(handle.usage().ipc_live_bytes, 0);
    original
        .import_partition(partition(&info, [12; 32]), &[12; 32], 8)
        .unwrap();
    original.descriptor_ready().unwrap();
    let output = handle
        .reserve_output_backing(Layout::array::<u8>(256).unwrap())
        .unwrap();
    drop(output);
}

// Allocation observer is test-only and uses the actual System deallocator. It
// observes the original role Arc backing rather than interpreting an ACK/count.
pub(crate) mod sender_deallocation {
    use super::*;
    use std::alloc::{GlobalAlloc, System};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    static WATCH: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_THREAD: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_SIZE: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_ALIGN: AtomicUsize = AtomicUsize::new(0);
    fn capture_native(pointer: *mut u8, layout: Layout) {
        let target = NATIVE_THREAD.load(Ordering::Acquire);
        if target == 0 || pointer.is_null() {
            return;
        }
        if target == unsafe { libc::pthread_self() } as usize
            && layout.size() == NATIVE_SIZE.load(Ordering::Acquire)
            && layout.align() == NATIVE_ALIGN.load(Ordering::Acquire)
        {
            let _ = WATCH_SECOND.compare_exchange(
                0,
                pointer as usize,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    // Extend the SAME generation-tagged System observer to the actual four
    // Store/Recv array/invoice allocations. This is test-only fixed storage.
    static EXTRA_WATCH: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
    static EXTRA_FREED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static SHAPE_SIZE: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static SHAPE_ALIGN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static FREED: AtomicU64 = AtomicU64::new(0);
    static SERIAL: Mutex<()> = Mutex::new(());
    static WATCH_SECOND: AtomicUsize = AtomicUsize::new(0);
    static FREED_SECOND: AtomicU64 = AtomicU64::new(0);
    // Even generations are stable; odd generations only publish/reset the
    // watch. A deallocation binds this exact generation BEFORE System.free.
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    static PAUSE_AFTER_FREE: AtomicUsize = AtomicUsize::new(0);
    static SYSTEM_FREED: AtomicBool = AtomicBool::new(false);
    static RELEASE_OLD_CALLBACK: AtomicBool = AtomicBool::new(false);
    static BLOCK_NEW_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
    static ALLOCATIONS_IN_SYSTEM: AtomicUsize = AtomicUsize::new(0);
    static START_OLD_DROP: AtomicBool = AtomicBool::new(false);
    struct ActualAllocation;
    impl ActualAllocation {
        fn enter() -> Self {
            loop {
                while BLOCK_NEW_ALLOCATIONS.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                ALLOCATIONS_IN_SYSTEM.fetch_add(1, Ordering::AcqRel);
                if !BLOCK_NEW_ALLOCATIONS.load(Ordering::Acquire) {
                    return Self;
                }
                ALLOCATIONS_IN_SYSTEM.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
    impl Drop for ActualAllocation {
        fn drop(&mut self) {
            ALLOCATIONS_IN_SYSTEM.fetch_sub(1, Ordering::AcqRel);
        }
    }
    fn advance_generation() -> u64 {
        GENERATION
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .expect("physical observer generation exhausted")
            + 1
    }
    fn arm(first: usize, second: usize) {
        assert_eq!(advance_generation() % 2, 1);
        WATCH.store(first, Ordering::Release);
        WATCH_SECOND.store(second, Ordering::Release);
        for item in &EXTRA_WATCH {
            item.store(0, Ordering::Release);
        }
        for item in &EXTRA_FREED {
            item.store(0, Ordering::Release);
        }
        for item in &SHAPE_SIZE {
            item.store(0, Ordering::Release);
        }
        for item in &SHAPE_ALIGN {
            item.store(0, Ordering::Release);
        }
        FREED.store(0, Ordering::Release);
        FREED_SECOND.store(0, Ordering::Release);
        assert_eq!(advance_generation() % 2, 0);
    }
    fn clear_watch() {
        arm(0, 0);
    }
    #[derive(Clone, Copy)]
    struct Observation {
        generation: u64,
        first: bool,
        second: bool,
        extra: [bool; 2],
    }
    fn capture_before_system(pointer: usize, layout: Layout) -> Option<Observation> {
        let generation = GENERATION.load(Ordering::Acquire);
        if generation == 0 || !generation.is_multiple_of(2) {
            return None;
        }
        let shape = |index: usize| {
            SHAPE_SIZE[index].load(Ordering::Acquire) == 0
                || (SHAPE_SIZE[index].load(Ordering::Acquire) == layout.size()
                    && SHAPE_ALIGN[index].load(Ordering::Acquire) == layout.align())
        };
        let first = pointer == WATCH.load(Ordering::Acquire) && shape(0);
        let second = pointer == WATCH_SECOND.load(Ordering::Acquire) && shape(1);
        let extra = [0, 1]
            .map(|index| pointer == EXTRA_WATCH[index].load(Ordering::Acquire) && shape(index + 2));
        if (!first && !second && !extra[0] && !extra[1])
            || GENERATION.load(Ordering::Acquire) != generation
        {
            return None;
        }
        Some(Observation {
            generation,
            first,
            second,
            extra,
        })
    }
    fn record_after_system(observation: Option<Observation>) {
        if let Some(observation) = observation {
            // Exact generation tags prevent an old post-free callback from
            // crediting a later owner at a reused address. fetch_max also keeps
            // an old callback from erasing a newer genuine free observation.
            if observation.first {
                FREED.fetch_max(observation.generation, Ordering::AcqRel);
            }
            if observation.second {
                FREED_SECOND.fetch_max(observation.generation, Ordering::AcqRel);
            }
            for (index, active) in observation.extra.into_iter().enumerate() {
                if active {
                    EXTRA_FREED[index].fetch_max(observation.generation, Ordering::AcqRel);
                }
            }
        }
    }
    fn first_freed() -> bool {
        let generation = GENERATION.load(Ordering::Acquire);
        generation != 0
            && generation.is_multiple_of(2)
            && WATCH.load(Ordering::Acquire) != 0
            && FREED.load(Ordering::Acquire) == generation
            && GENERATION.load(Ordering::Acquire) == generation
    }
    pub(crate) struct AllocationWatch {
        _guard: std::sync::MutexGuard<'static, ()>,
    }
    impl Drop for AllocationWatch {
        fn drop(&mut self) {
            NATIVE_THREAD.store(0, Ordering::Release);
            clear_watch();
        }
    }
    pub(crate) fn watch_two(first: usize, second: usize) -> AllocationWatch {
        let guard = SERIAL.lock().unwrap();
        arm(first, second);
        AllocationWatch { _guard: guard }
    }
    pub(crate) fn watch_exact_four(parts: [(usize, Layout); 4]) -> AllocationWatch {
        let guard = SERIAL.lock().unwrap();
        assert_eq!(advance_generation() % 2, 1);
        WATCH.store(parts[0].0, Ordering::Release);
        WATCH_SECOND.store(parts[1].0, Ordering::Release);
        FREED.store(0, Ordering::Release);
        FREED_SECOND.store(0, Ordering::Release);
        for (index, (pointer, layout)) in parts.into_iter().enumerate() {
            assert_ne!(pointer, 0);
            SHAPE_SIZE[index].store(layout.size(), Ordering::Release);
            SHAPE_ALIGN[index].store(layout.align(), Ordering::Release);
            if index >= 2 {
                EXTRA_WATCH[index - 2].store(pointer, Ordering::Release);
                EXTRA_FREED[index - 2].store(0, Ordering::Release);
            }
        }
        assert_eq!(advance_generation() % 2, 0);
        AllocationWatch { _guard: guard }
    }
    pub(crate) fn source_index_freed(index: usize) -> bool {
        let generation = GENERATION.load(Ordering::Acquire);
        let (pointer, freed) = match index {
            0 => (WATCH.load(Ordering::Acquire), FREED.load(Ordering::Acquire)),
            1 => (
                WATCH_SECOND.load(Ordering::Acquire),
                FREED_SECOND.load(Ordering::Acquire),
            ),
            2 | 3 => (
                EXTRA_WATCH[index - 2].load(Ordering::Acquire),
                EXTRA_FREED[index - 2].load(Ordering::Acquire),
            ),
            _ => return false,
        };
        generation != 0
            && generation.is_multiple_of(2)
            && pointer != 0
            && freed == generation
            && GENERATION.load(Ordering::Acquire) == generation
    }
    pub(crate) fn source_pair_freed(pair: usize) -> bool {
        if pair == 0 {
            return both_freed();
        }
        assert_eq!(pair, 1);
        let generation = GENERATION.load(Ordering::Acquire);
        generation != 0
            && generation.is_multiple_of(2)
            && EXTRA_WATCH
                .iter()
                .all(|part| part.load(Ordering::Acquire) != 0)
            && EXTRA_FREED
                .iter()
                .all(|part| part.load(Ordering::Acquire) == generation)
            && GENERATION.load(Ordering::Acquire) == generation
    }
    pub(crate) fn watch_box_and_native(boxed: usize, native: Layout) -> AllocationWatch {
        let watch = watch_two(boxed, 0);
        NATIVE_SIZE.store(native.size(), Ordering::Release);
        NATIVE_ALIGN.store(native.align(), Ordering::Release);
        NATIVE_THREAD.store(unsafe { libc::pthread_self() } as usize, Ordering::Release);
        watch
    }
    pub(crate) fn finish_native_capture() -> bool {
        NATIVE_THREAD.store(0, Ordering::Release);
        WATCH_SECOND.load(Ordering::Acquire) != 0
    }
    pub(crate) fn both_freed() -> bool {
        let generation = GENERATION.load(Ordering::Acquire);
        generation != 0
            && generation.is_multiple_of(2)
            && WATCH.load(Ordering::Acquire) != 0
            && WATCH_SECOND.load(Ordering::Acquire) != 0
            && FREED.load(Ordering::Acquire) == generation
            && FREED_SECOND.load(Ordering::Acquire) == generation
            && GENERATION.load(Ordering::Acquire) == generation
    }
    struct Observed;
    unsafe impl GlobalAlloc for Observed {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let active = ActualAllocation::enter();
            let allocated = unsafe { System.alloc(l) };
            capture_native(allocated, l);
            crate::reader_job::tests::observe_actual_allocation(allocated, l);
            drop(active);
            crate::native_hdfs_base::tests::observe_allocation(allocated, l);
            allocated
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            let active = ActualAllocation::enter();
            let allocated = unsafe { System.alloc_zeroed(l) };
            capture_native(allocated, l);
            crate::reader_job::tests::observe_actual_allocation(allocated, l);
            drop(active);
            allocated
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            let active = ActualAllocation::enter();
            let allocated = unsafe { System.realloc(p, l, n) };
            drop(active);
            allocated
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            let observation = capture_before_system(p as usize, l);
            let monitor_observation =
                crate::job::native_execution::tests::before_system_free(p as usize, l);
            let gate_observation =
                crate::reader_job::tests::capture_before_system_free(p as usize, l);
            let pause = PAUSE_AFTER_FREE
                .compare_exchange(p as usize, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok();
            if pause {
                // Test-only isolation makes the delayed-callback regression
                // independent of allocator address reuse and other test tasks.
                // Every event below still comes from a real System deallocate.
                BLOCK_NEW_ALLOCATIONS.store(true, Ordering::Release);
                while ALLOCATIONS_IN_SYSTEM.load(Ordering::Acquire) != 0 {
                    std::thread::yield_now();
                }
            }
            unsafe {
                System.dealloc(p, l);
            }
            if pause {
                SYSTEM_FREED.store(true, Ordering::Release);
                while !RELEASE_OLD_CALLBACK.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
            }
            record_after_system(observation);
            crate::job::native_execution::tests::after_system_free(monitor_observation);
            crate::reader_job::tests::record_after_system_free(gate_observation);
        }
    }
    #[global_allocator]
    static ALLOCATOR: Observed = Observed;
    struct PausedActualFree(Option<std::thread::JoinHandle<()>>);
    impl PausedActualFree {
        fn begin(owner: Box<[u8; 32]>) -> Self {
            SYSTEM_FREED.store(false, Ordering::Release);
            RELEASE_OLD_CALLBACK.store(false, Ordering::Release);
            START_OLD_DROP.store(false, Ordering::Release);
            PAUSE_AFTER_FREE.store(owner.as_ptr() as usize, Ordering::Release);
            let worker = std::thread::spawn(move || {
                while !START_OLD_DROP.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                drop(owner);
            });
            let guard = Self(Some(worker));
            START_OLD_DROP.store(true, Ordering::Release);
            guard
        }
        fn wait(&mut self) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while !SYSTEM_FREED.load(Ordering::Acquire) {
                if std::time::Instant::now() >= deadline {
                    self.finish();
                    panic!("actual System deallocation barrier timeout");
                }
                std::thread::yield_now();
            }
        }
        fn finish(&mut self) {
            RELEASE_OLD_CALLBACK.store(true, Ordering::Release);
            BLOCK_NEW_ALLOCATIONS.store(false, Ordering::Release);
            if let Some(worker) = self.0.take() {
                worker.join().expect("actual deallocator worker");
            }
            PAUSE_AFTER_FREE.store(0, Ordering::Release);
        }
    }
    impl Drop for PausedActualFree {
        fn drop(&mut self) {
            RELEASE_OLD_CALLBACK.store(true, Ordering::Release);
            BLOCK_NEW_ALLOCATIONS.store(false, Ordering::Release);
            if let Some(worker) = self.0.take() {
                let _ = worker.join();
            }
            PAUSE_AFTER_FREE.store(0, Ordering::Release);
        }
    }
    #[test]
    fn delayed_actual_system_free_cannot_credit_a_new_watch_generation_at_same_address() {
        let owner = Box::new([0_u8; 32]);
        let pointer = owner.as_ptr() as usize;
        let _watch = watch_two(pointer, pointer);
        let mut pending = PausedActualFree::begin(owner);
        pending.wait();
        // Register a future generation at the identical address while the old
        // real System.free callback is paused. No fake deallocation is invoked;
        // test-only allocation isolation prevents unrelated address reuse.
        arm(pointer, pointer);
        let before = both_freed();
        pending.finish();
        assert!(!before);
        assert!(
            !both_freed(),
            "an old real free cannot credit a later observer generation"
        );
        // The oracle must also observe an actual fresh Box destruction. A no-op
        // observer cannot pass by accepting injected synthetic free events.
        let fresh = Box::new([0_u8; 32]);
        arm(fresh.as_ptr() as usize, fresh.as_ptr() as usize);
        drop(fresh);
        assert!(
            both_freed(),
            "fresh generation requires its real System.free"
        );
    }
    #[test]
    fn delayed_old_actual_callback_cannot_erase_newer_actual_system_free() {
        let old = Box::new([0_u8; 32]);
        let fresh = Box::new([0_u8; 32]);
        let _watch = watch_two(old.as_ptr() as usize, old.as_ptr() as usize);
        let mut pending = PausedActualFree::begin(old);
        pending.wait();
        arm(fresh.as_ptr() as usize, fresh.as_ptr() as usize);
        drop(fresh); // Real System.free; no allocation occurs under the barrier.
        let new_actual_observed = both_freed();
        pending.finish();
        assert!(new_actual_observed);
        assert!(
            both_freed(),
            "old generation must not erase a genuine later free"
        );
    }
    #[test]
    fn real_reverse_backpressure_preserves_exact_frame_and_sender_free_precedes_final_control() {
        use prisena_format_plugin_contract::reader_retirement::{
            Kind, Message, RETIREMENT_FRAME_BYTES, Role,
        };
        use std::os::unix::net::UnixDatagram;
        let _serial = SERIAL.lock().unwrap();
        let info = info();
        let original = original_on_channel(&info, 31);
        let actor = original
            .take_prepared_retirement(Role::OpenImport)
            .unwrap()
            .unwrap();
        original.begin_import().unwrap();
        original.burn();
        original.producer_joined().unwrap();
        let (host, worker) = UnixDatagram::pair().unwrap();
        host.set_nonblocking(true).unwrap();
        worker.set_nonblocking(true).unwrap();
        let filler = [0x55; RETIREMENT_FRAME_BYTES];
        let mut count = 0;
        loop {
            match worker.send(&filler) {
                Ok(_) => count += 1,
                Err(e) if crate::descriptor_lane::retirement_backpressured(&e) => break,
                Err(e) => panic!("fill original native socket: {e}"),
            }
        }
        assert!(count > 0);
        let frame = actor.peek_frame(31).unwrap().unwrap();
        assert!(crate::descriptor_lane::retirement_backpressured(
            &worker.send(&frame).unwrap_err()
        ));
        assert_eq!(actor.peek_frame(31).unwrap(), Some(frame));
        assert!(!actor.ready());
        let mut received = [0; RETIREMENT_FRAME_BYTES];
        for _ in 0..count {
            assert_eq!(host.recv(&mut received).unwrap(), RETIREMENT_FRAME_BYTES);
            assert_eq!(received, filler);
        }
        assert_eq!(worker.send(&frame).unwrap(), RETIREMENT_FRAME_BYTES);
        actor.sent(&frame).unwrap();
        let bootstrap = actor.peek_frame(31).unwrap().unwrap();
        assert_eq!(
            Message::decode(&bootstrap).unwrap().kind,
            Kind::BootstrapValuesRetired
        );
        assert_eq!(worker.send(&bootstrap).unwrap(), RETIREMENT_FRAME_BYTES);
        actor.sent(&bootstrap).unwrap();
        assert!(actor.peek_frame(31).unwrap().is_none());
        assert_eq!(host.recv(&mut received).unwrap(), RETIREMENT_FRAME_BYTES);
        assert_eq!(
            Message::decode(&received).unwrap().kind,
            Kind::ImportWorkRetired
        );
        assert_eq!(host.recv(&mut received).unwrap(), RETIREMENT_FRAME_BYTES);
        assert_eq!(
            Message::decode(&received).unwrap().kind,
            Kind::BootstrapValuesRetired
        );
        assert_eq!(Arc::strong_count(&actor), 1);
        assert_eq!(Arc::weak_count(&actor), 0);
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<crate::reader_retirement::ReaderRetirement>())
            .unwrap();
        let address = (Arc::as_ptr(&actor) as usize).checked_sub(offset).unwrap();
        arm(address, address);
        let actor = Arc::into_inner(actor).expect("sole sender without weak aliases");
        assert!(first_freed());
        let control = actor.finish().unwrap();
        assert!(first_freed());
        clear_watch();
        // Arc and real native Mutex/pending/controller values have all dropped
        // before the independently prepaid fixed-stack control send.
        assert_eq!(worker.send(&control).unwrap(), RETIREMENT_FRAME_BYTES);
        assert_eq!(host.recv(&mut received).unwrap(), RETIREMENT_FRAME_BYTES);
        let final_receipt = Message::decode(&received).unwrap();
        assert_eq!(
            (final_receipt.kind, final_receipt.ordinal),
            (Kind::ControlRetired, 3)
        );
        assert_eq!(
            host.recv(&mut received).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[test]
    fn original_value_keeper_is_once_only_and_frees_actual_box_before_its_values_loan() {
        struct Value {
            execution: HdfsExecutionHandle,
            released: Arc<AtomicBool>,
        }
        impl crate::OriginalValueRetirement for Value {
            fn try_retire(&mut self) -> bool {
                if !self.released.load(Ordering::Acquire) {
                    return false;
                }
                arm(self as *mut Self as usize, self as *mut Self as usize);
                true
            }
        }
        impl Drop for Value {
            fn drop(&mut self) {
                assert!(self.execution.usage().values_bytes >= size_of::<Self>());
            }
        }
        let _serial = SERIAL.lock().unwrap();
        let info = info();
        let (original, handle) = executing(&info);
        let actor = original
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::Format,
            )
            .unwrap()
            .unwrap();
        let released = Arc::new(AtomicBool::new(false));
        handle
            .retain_original_value(Value {
                execution: handle.clone(),
                released: released.clone(),
            })
            .unwrap();
        assert!(handle.usage().values_bytes >= size_of::<Value>());
        assert!(actor.reap_value().unwrap());
        released.store(true, Ordering::Release);
        assert!(!actor.reap_value().unwrap());
        assert!(first_freed(), "actual keeper Box must be destroyed");
        clear_watch();
        assert_eq!(handle.usage().values_bytes, 0);
        struct Empty;
        impl crate::OriginalValueRetirement for Empty {
            fn try_retire(&mut self) -> bool {
                true
            }
        }
        assert!(handle.retain_original_value(Empty).is_err());
        original.close_after_actual_join().unwrap();
        original.producer_joined().unwrap();
    }
    #[test]
    fn actual_keeper_destructor_panic_preserves_its_original_values_backing_debt() {
        struct Panics(Arc<AtomicUsize>);
        impl crate::OriginalValueRetirement for Panics {
            fn try_retire(&mut self) -> bool {
                arm(self as *mut Self as usize, self as *mut Self as usize);
                true
            }
        }
        impl Drop for Panics {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::AcqRel);
                panic!("actual producer destructor panic");
            }
        }
        let _serial = SERIAL.lock().unwrap();
        let info = info();
        let (original, handle) = executing(&info);
        let actor = original
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::Format,
            )
            .unwrap()
            .unwrap();
        let drops = Arc::new(AtomicUsize::new(0));
        handle.retain_original_value(Panics(drops.clone())).unwrap();
        let original_debt = handle.usage().values_bytes;
        assert!(original_debt > 0);
        assert_eq!(actor.reap_value(), Err(HdfsExecutionError::Invariant));
        assert!(
            first_freed(),
            "actual failed Box drop still frees its shell"
        );
        clear_watch();
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_eq!(
            handle.usage().values_bytes,
            original_debt,
            "unknown destruction cannot return original backing debt"
        );
        assert!(
            handle.usage().fault,
            "producer Drop panic closes SAME original account"
        );
        // The existing poison path cancels this SAME original shutdown token.
        // Public admission checks cancellation before the ledger, so its exact
        // owning refusal is Authority. The ledger independently stays faulted
        // and returns Invariant; neither path can create a new allocation.
        assert!(handle.account.shutdown.is_cancelled());
        assert_eq!(
            handle.account.update(|_| Ok(())),
            Err(HdfsExecutionError::Invariant)
        );
        assert!(matches!(
            handle.reserve_retained(Layout::new::<u8>()),
            Err(HdfsExecutionError::Authority)
        ));
        drop(actor);
        assert_eq!(handle.usage().values_bytes, original_debt);
    }
    #[test]
    fn actual_canonical_arc_free_precedes_custom_drop_and_panic_keeps_original_fees() {
        struct Panics {
            bytes: Vec<u8>,
            drops: Arc<AtomicUsize>,
        }
        impl AsRef<[u8]> for Panics {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        impl Drop for Panics {
            fn drop(&mut self) {
                assert!(
                    first_freed(),
                    "actual Arc shell must free before value Drop"
                );
                self.drops.fetch_add(1, Ordering::AcqRel);
                panic!("actual encoded owner destructor panic");
            }
        }
        let _serial = SERIAL.lock().unwrap();
        let info = info();
        let (_original, handle) = executing(&info);
        let changed = Arc::new(tokio::sync::Notify::new());
        let ledger = crate::projection_memory::PayloadMemoryLedger::new(
            4096,
            1,
            CancellationToken::new(),
            changed,
        );
        let (_memory, receiver) = ledger
            .open_result_receiver(
                CancellationToken::new(),
                Arc::new(crate::timing::WorkerStageTiming::default()),
            )
            .unwrap();
        let actual = Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<Panics>())
            .unwrap()
            .0
            .pad_to_align();
        let backing = handle.reserve_retained(actual).unwrap();
        let fee = receiver.reserve(128).unwrap();
        let drops = Arc::new(AtomicUsize::new(0));
        let (payload, mut retirement, address) = crate::projection_memory::test_original_response(
            Panics {
                bytes: vec![1; 16],
                drops: drops.clone(),
            },
            backing,
            fee,
        );
        arm(address, address);
        assert!(!retirement.try_retire());
        assert_eq!(drops.load(Ordering::Acquire), 0);
        drop(payload);
        assert!(!retirement.try_retire());
        assert!(first_freed());
        clear_watch();
        assert_eq!(drops.load(Ordering::Acquire), 1);
        let debt = handle.usage().values_bytes;
        assert_eq!(debt, actual.size());
        assert!(
            handle.usage().fault,
            "encoded owner Drop panic closes SAME original account"
        );
        // The existing poison path cancels this SAME original shutdown token.
        // Public admission checks cancellation before the ledger, so its exact
        // owning refusal is Authority. The ledger independently stays faulted
        // and returns Invariant; neither path can create a new allocation.
        assert!(handle.account.shutdown.is_cancelled());
        assert_eq!(
            handle.account.update(|_| Ok(())),
            Err(HdfsExecutionError::Invariant)
        );
        assert!(matches!(
            handle.reserve_retained(Layout::new::<u8>()),
            Err(HdfsExecutionError::Authority)
        ));
        drop(retirement);
        assert_eq!(handle.usage().values_bytes, debt);
        assert_eq!(
            ledger.usage().reserved,
            128,
            "custom Drop panic cannot refund actual receiver fees"
        );
    }
    enum KnownRefusal {
        Capacity,
        Duplicate,
        Closed,
    }
    fn unpublished_registration_refusal_preserves_owner_and_returns_actual_fees(
        mode: KnownRefusal,
    ) {
        use crate::OriginalValueRetirement;
        struct Bytes {
            bytes: Vec<u8>,
            _loan: HdfsAllocationLoan,
        }
        impl AsRef<[u8]> for Bytes {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        struct Combined(crate::OpenResponseRetirement<Bytes>);
        impl crate::OriginalValueRetirement for Combined {
            fn try_retire(&mut self) -> bool {
                self.0.try_retire()
            }
        }
        struct First(u8);
        impl crate::OriginalValueRetirement for First {
            fn try_retire(&mut self) -> bool {
                self.0 == 7
            }
        }
        let _serial = SERIAL.lock().unwrap();
        let info = info();
        let (original, handle) = executing(&info);
        let actor = original
            .take_prepared_retirement(
                prisena_format_plugin_contract::reader_retirement::Role::Format,
            )
            .unwrap()
            .unwrap();
        if matches!(mode, KnownRefusal::Duplicate) {
            handle.retain_original_value(First(7)).unwrap();
            assert!(!actor.reap_value().unwrap());
        }
        let ledger = crate::projection_memory::PayloadMemoryLedger::new(
            4096,
            1,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let (_memory, receiver) = ledger
            .open_result_receiver(
                CancellationToken::new(),
                Arc::new(crate::timing::WorkerStageTiming::default()),
            )
            .unwrap();
        let original_bytes = handle
            .reserve_retained(Layout::array::<u8>(16).unwrap())
            .unwrap();
        let actual_arc = Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<Bytes>())
            .unwrap()
            .0
            .pad_to_align();
        let backing = handle.reserve_retained(actual_arc).unwrap();
        let fee = receiver.reserve(128).unwrap();
        let (payload, retirement, _) = crate::projection_memory::test_original_response(
            Bytes {
                bytes: vec![1; 16],
                _loan: original_bytes,
            },
            backing,
            fee,
        );
        let filler = if matches!(mode, KnownRefusal::Capacity) {
            let capacity = handle.account.state.lock().unwrap().capacity[Domain::Values.index()];
            let available = capacity - handle.usage().values_bytes;
            Some(
                handle
                    .reserve_retained(Layout::array::<u8>(available).unwrap())
                    .unwrap(),
            )
        } else {
            None
        };
        if matches!(mode, KnownRefusal::Closed) {
            handle.account.cancellation.cancel();
        }
        let before = handle.usage().values_bytes;
        let mut refused = handle
            .retain_original_value(Combined(retirement))
            .unwrap_err();
        assert_eq!(
            refused.error,
            if matches!(mode, KnownRefusal::Capacity) {
                HdfsExecutionError::Capacity
            } else {
                HdfsExecutionError::Authority
            }
        );
        assert_eq!(
            handle.usage().values_bytes,
            before,
            "no dynamic keeper Box was published or left charged"
        );
        assert!(
            !refused.owner.try_retire(),
            "private unpublished payload is still an actual alias"
        );
        assert_eq!(ledger.usage().reserved, 128);
        drop(payload);
        drop(filler);
        assert!(
            refused.owner.try_retire(),
            "caller can destroy private aliases before retiring returned original owner"
        );
        drop(refused);
        assert_eq!(
            handle.usage().values_bytes,
            0,
            "known no-publication refusal returns actual original live fees after physical cleanup"
        );
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().leases, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn capacity_registration_refusal_returns_unpublished_owner_for_physical_cleanup() {
        unpublished_registration_refusal_preserves_owner_and_returns_actual_fees(
            KnownRefusal::Capacity,
        )
    }
    #[test]
    fn duplicate_registration_refusal_returns_unpublished_owner_for_physical_cleanup() {
        unpublished_registration_refusal_preserves_owner_and_returns_actual_fees(
            KnownRefusal::Duplicate,
        )
    }
    #[test]
    fn closed_registration_refusal_returns_unpublished_owner_for_physical_cleanup() {
        unpublished_registration_refusal_preserves_owner_and_returns_actual_fees(
            KnownRefusal::Closed,
        )
    }
}

#[test]
fn immutable_completed_correlation_is_original_prepaid_inline_and_imported_once() {
    let info = info();
    let original = original(&info);
    let handle = original.begin_import().unwrap();
    original.witness_ready().unwrap();
    assert!(handle.imported_correlation().is_err());
    let mut refused = partition(&info, [12; 32]);
    refused.ipc_live_bytes = 1;
    assert_eq!(
        original.import_partition(refused, &[12; 32], 8),
        Err(HdfsExecutionError::Capacity)
    );
    assert!(handle.imported_correlation().is_err());
    let grant = partition(&info, [12; 32]);
    original.import_partition(grant, &[12; 32], 8).unwrap();
    assert_eq!(
        handle.imported_correlation().unwrap(),
        &grant.source.correlation
    );
    let pointer = handle.imported_correlation().unwrap() as *const Correlation;
    let mut duplicate = grant;
    duplicate.source.correlation.reader_epoch = [99; 32];
    assert!(original.import_partition(duplicate, &[12; 32], 8).is_err());
    assert_eq!(
        handle.imported_correlation().unwrap() as *const Correlation,
        pointer
    );
    assert_eq!(
        handle.imported_correlation().unwrap(),
        &grant.source.correlation
    );
    assert!(
        HdfsExecutionOwner::fixed_control_layout().unwrap().size()
            >= std::mem::size_of::<Account>() + 2 * std::mem::size_of::<usize>()
    );
    assert_eq!(
        std::mem::size_of::<crate::source_range::HdfsCompletionFence>(),
        std::mem::size_of::<HdfsExecutionHandle>()
    );
}

#[test]
fn prejob_wallet_has_no_job_or_producer_and_authentic_submit_binding_is_once_only() {
    let info = info();
    let owner = HdfsExecutionOwner::import_prejob_original_open(
        profile(),
        &info,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    let handle = owner.handle();
    assert!(!handle.usage().has_accepted_job);
    assert!(!handle.usage().producer_joined);
    assert!(owner.begin_import().is_err());
    let scope = handle.bootstrap_scope().unwrap();
    assert!(!handle.usage().has_accepted_job);
    assert_eq!(
        handle.usage().bootstrap_values_bytes,
        info.bootstrap_values_predebited_bytes
    );
    assert_eq!(
        handle.usage().bootstrap_ipc_bytes,
        info.bootstrap_ipc_predebited_bytes
    );
    assert!(handle.bootstrap_scope().is_err());
    assert!(owner.bind_actual_job("invalid job").is_err());
    assert!(!handle.usage().has_accepted_job);
    owner.bind_actual_job("actual-runtime-job").unwrap();
    assert!(handle.usage().has_accepted_job);
    assert!(owner.bind_actual_job("replacement-runtime-job").is_err());
    drop(scope);
    assert_eq!(handle.usage().bootstrap_values_bytes, 0);
    assert!(!handle.usage().bootstrap_sealed);
}

#[test]
fn real_import_join_does_not_wait_for_bootstrap_values_and_late_allocations_use_prior_escrow_only()
{
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    let info = info();
    let original = original_on_channel(&info, 45);
    let handle = original.handle();
    let actor = original.observed_retirement(Role::OpenImport);
    let scope = handle.bootstrap_scope().unwrap();
    let alias = scope.clone();
    let paid = scope
        .reserve(Layout::array::<u8>(1024).unwrap(), 1024)
        .unwrap();
    original.begin_import().unwrap();
    original.burn();
    original.producer_joined().unwrap();
    assert!(handle.usage().producer_joined);
    assert!(handle.usage().bootstrap_sealed);
    assert_eq!(sent_kind(&actor, 45), Some(Kind::ImportWorkRetired));
    assert_eq!(sent_kind(&actor, 45), None);
    assert!(!actor.ready());
    assert!(handle.bootstrap_scope().is_err());
    // This future allocation uses only the already reserved original escrow;
    // it neither calls check_current nor reserves another original total.
    let late = alias
        .reserve(Layout::array::<u8>(512).unwrap(), 512)
        .unwrap();
    drop(paid);
    drop(scope);
    drop(alias);
    assert_eq!(
        handle.usage().bootstrap_values_bytes,
        info.bootstrap_values_predebited_bytes
    );
    assert_eq!(sent_kind(&actor, 45), None);
    drop(late);
    assert_eq!(handle.usage().bootstrap_values_bytes, 0);
    assert_eq!(handle.usage().bootstrap_ipc_bytes, 0);
    assert_eq!(sent_kind(&actor, 45), Some(Kind::BootstrapValuesRetired));
    assert!(actor.ready());
    assert_eq!(sent_kind(&actor, 45), None);
}

#[test]
fn independent_bootstrap_originals_and_ipc_shortfall_refuse_before_counter_mutation() {
    let info = info();
    let a = original(&info);
    let b = original(&info);
    let ha = a.handle();
    let hb = b.handle();
    let scope = ha.bootstrap_scope().unwrap();
    let before = ha.usage();
    assert!(
        scope
            .reserve(
                Layout::array::<u8>(info.bootstrap_values_predebited_bytes).unwrap(),
                0
            )
            .is_err()
    );
    assert!(
        scope
            .reserve(
                Layout::array::<u8>(info.bootstrap_ipc_predebited_bytes + 1).unwrap(),
                info.bootstrap_ipc_predebited_bytes + 1
            )
            .is_err()
    );
    assert_eq!(ha.usage(), before);
    assert_eq!(hb.usage().bootstrap_values_bytes, 0);
    assert!(hb.bootstrap_scope().is_ok());
    drop(scope);
}

#[test]
fn compiled_bootstrap_expectation_is_independent_of_header_amounts_before_account_constructor() {
    for case in 0..4 {
        let mut info = info();
        match case {
            0 => info.bootstrap_values_predebited_bytes -= 1,
            1 => info.bootstrap_values_predebited_bytes += 1,
            2 => info.bootstrap_ipc_predebited_bytes -= 1,
            _ => info.bootstrap_ipc_predebited_bytes += 1,
        }
        assert!(matches!(
            HdfsExecutionOwner::import_prejob_original_open(
                profile(),
                &info,
                CancellationToken::new(),
                CancellationToken::new()
            ),
            Err(HdfsExecutionError::Capacity)
        ));
    }
}

#[test]
fn persistent_dispatch_word_does_not_debit_worker_bootstrap_or_fence_unrelated_retirement() {
    use prisena_format_plugin_contract::reader_retirement::{ImportEnd, Kind};
    let info = info();
    let owner = HdfsExecutionOwner::import_prejob_original_open(
        profile(),
        &info,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(
        owner.account.state.lock().unwrap().capacity[Domain::BootstrapValues.index()],
        info.bootstrap_values_predebited_bytes,
        "the SAME word's sole prior original loan lives on the Host until actual epoch reap"
    );
    owner.bind_actual_job("job-dispatch").unwrap();
    owner
        .prepare_retirements(91, &info, &Arc::new(tokio::sync::Notify::new()))
        .unwrap();
    let import = owner.observed_retirement(Role::OpenImport);
    import
        .work_retired(ImportEnd::NeverRegisteredDestroyed)
        .unwrap();
    import.bootstrap_values_retired().unwrap();
    assert_eq!(sent_kind(&import, 91), Some(Kind::ImportWorkRetired));
    assert_eq!(sent_kind(&import, 91), Some(Kind::BootstrapValuesRetired));
    assert!(
        import.ready(),
        "unrelated genuinely freed Bootstrap/Control is not held by scalar debt"
    );
    // This is only a role actor test. It makes no scalar-zero or Host Reap claim;
    // the independent actual Host Registry scalar loan remains until true reap.
}

#[test]
fn native_publication_identity_is_actual_bound_job_and_original_frozen_window_without_new_loans() {
    let mut source = info();
    let owner = original(&source);
    let actual = owner.handle();
    let before = actual.usage();
    source.window = "caller-mutated-window".into();
    actual
        .validate_native_session_identity("session-job-original", "window-original")
        .unwrap();
    assert_eq!(
        actual.validate_native_session_identity("session-foreign-job", "window-original"),
        Err(HdfsExecutionError::Authority)
    );
    assert_eq!(
        actual.validate_native_session_identity("session-job-original", &source.window),
        Err(HdfsExecutionError::Authority)
    );
    assert_eq!(
        actual.validate_native_session_identity("session-job-original", ""),
        Err(HdfsExecutionError::Authority)
    );
    assert_eq!(
        actual.usage(),
        before,
        "ID validation cannot create a Source, completed phase, allocation or loan"
    );
    let other = original_on_channel(&source, 2);
    let foreign = other.handle();
    assert!(!actual.is_same_original(&foreign));
    foreign
        .validate_native_session_identity("session-job-original", "caller-mutated-window")
        .unwrap();
    assert_eq!(
        foreign.validate_native_session_identity("session-job-original", "window-original"),
        Err(HdfsExecutionError::Authority)
    );
}
#[test]
fn malformed_original_window_refuses_before_actual_account_constructor() {
    let mut source = info();
    source.window = "invalid window".into();
    let before = prejob_account_constructions_for_test();
    assert!(matches!(
        HdfsExecutionOwner::import_prejob_original_open(
            profile(),
            &source,
            CancellationToken::new(),
            CancellationToken::new()
        ),
        Err(HdfsExecutionError::Authority)
    ));
    assert_eq!(prejob_account_constructions_for_test(), before);
}

// Finite private Reading component caller. Existing original fixture shares are
// NOT Core predebits, a source profile, real Host/Reader process reap, or native
// qualification. The actual serial Client, FD close, Work/PW loans, Gate decode
// and private consumed completion transition below are the production code.
fn complete_through_actual_range_gate_and_bound_receipt(
    original: &HdfsExecutionOwner,
    handle: &HdfsExecutionHandle,
    info: &SourceInfo,
    failed: bool,
) {
    use crate::source_range::{Client, PendingDescriptorLease, RangeAuthority};
    use prisena_format_plugin_contract::{
        grpc_wire::SupplyReaderRangeRequest,
        reader_grant::{DescriptorTicket, GRANT_BYTES, Grant},
        reader_partition::{COMPLETION_RECEIPT_BYTES, HostCompletionReceipt},
        reader_range::{HEADER_BYTES, Header, Kind},
    };
    use std::{
        io::{Read, Write},
        os::{fd::OwnedFd, unix::net::UnixStream},
    };
    struct Authority {
        execution: HdfsExecutionHandle,
        gate: crate::reader_job::ReaderGateRef,
        _work: crate::HdfsControlLoan,
    }
    impl RangeAuthority for Authority {
        fn check_current(&self, c: &Correlation, deadline: u64) -> crate::source_range::Result<()> {
            self.execution
                .check_source_current()
                .map_err(|_| crate::source_range::Error::Authority)?;
            if self.execution.imported_correlation().ok() != Some(c)
                || deadline > self.execution.account.deadline_ns
            {
                return Err(crate::source_range::Error::Authority);
            }
            Ok(())
        }
        fn admit_request(
            &mut self,
            request: &Header,
            maximum: u64,
        ) -> crate::source_range::Result<()> {
            self.execution
                .admit_range(request, maximum)
                .map_err(|_| crate::source_range::Error::Limit)
        }
        fn record_ipc(&mut self, sent: u64, received: u64) -> crate::source_range::Result<()> {
            self.execution
                .record_range_ipc(sent, received)
                .map_err(|_| crate::source_range::Error::Limit)
        }
        fn reader_done(&mut self) -> crate::source_range::Result<()> {
            self.execution
                .await_host_completion()
                .map_err(|_| crate::source_range::Error::Authority)?;
            self.gate
                .reader_done()
                .map_err(|_| crate::source_range::Error::Authority)
        }
    }
    let control = handle
        .reserve_open_control(crate::reader_job::ReaderGate::control_layout().unwrap())
        .unwrap();
    let gate = crate::reader_job::ReaderGateRef::new(handle, control).unwrap();
    let actual = original
        .account
        .update(|state| Ok(state.partition.unwrap()))
        .unwrap();
    gate.install_partition(actual).unwrap();
    let receipt = HostCompletionReceipt {
        correlation: actual.source.correlation,
        partition_nonce: actual.partition_nonce,
        partition_digest: actual.digest().unwrap(),
        receipt_nonce: [63; 32],
        failure: if failed {
            Some(prisena_format_plugin_contract::reader_range::Failure::Unavailable)
        } else {
            None
        },
    };
    let mut encoded = [0; COMPLETION_RECEIPT_BYTES];
    receipt.encode(&mut encoded, &actual).unwrap();
    let foreign = original_on_channel(info, 99);
    let foreign_handle = foreign.handle();
    let unchanged = foreign_handle.usage();
    assert_eq!(
        gate.install_completion(&foreign_handle, &encoded),
        Err(HdfsExecutionError::Authority)
    );
    assert_eq!(
        foreign_handle.usage(),
        unchanged,
        "foreign actual account refuses before receipt decode/loan or phase transition"
    );
    let mut wrong = actual;
    wrong.partition_nonce[0] ^= 1;
    let wrong_receipt = HostCompletionReceipt {
        correlation: wrong.source.correlation,
        partition_nonce: wrong.partition_nonce,
        partition_digest: wrong.digest().unwrap(),
        receipt_nonce: [62; 32],
        failure: None,
    };
    let mut bad = [0; COMPLETION_RECEIPT_BYTES];
    wrong_receipt.encode(&mut bad, &wrong).unwrap();
    assert_eq!(
        gate.install_completion(handle, &bad),
        Err(HdfsExecutionError::Authority)
    );
    gate.install_completion(handle, &encoded).unwrap();
    assert_eq!(
        gate.install_completion(handle, &encoded),
        Err(HdfsExecutionError::Authority),
        "receipt can be installed only once"
    );
    assert_eq!(
        gate.require_completion(handle),
        Err(HdfsExecutionError::Authority),
        "even a correct Host data receipt cannot replace actual ReaderDone and local FD close"
    );
    assert!(handle.check_completed_current().is_err());
    let (client, mut peer) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    peer.set_write_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let ticket = "77777777777777777777777777777777";
    let grant = Grant {
        source: actual.source,
        ticket: DescriptorTicket::parse(ticket).unwrap(),
    };
    let mut frame = [0; GRANT_BYTES];
    grant.encode(&mut frame).unwrap();
    let request = SupplyReaderRangeRequest {
        context: None,
        job: None,
        readiness_nonce: Vec::new(),
        descriptor_ticket: Some(ticket.into()),
        grant_frame: frame.to_vec(),
    };
    let pending = PendingDescriptorLease::decode_claimed(OwnedFd::from(client), &request).unwrap();
    pending
        .verify_actual_job(
            handle.account.bound_job().unwrap(),
            &handle.account.worker_epoch,
            &handle.account.source,
        )
        .unwrap();
    pending.verify_source(&actual.source).unwrap();
    gate.install_descriptor(pending).unwrap();
    let (pending, partition) = gate.take_descriptor(handle).unwrap();
    assert_eq!(partition, actual);
    let work = handle
        .start_driver_control(Layout::new::<Authority>())
        .unwrap();
    let caller = Layout::new::<Client<Authority>>()
        .extend(Layout::new::<[u8; HEADER_BYTES]>())
        .unwrap()
        .0
        .pad_to_align();
    let pw = handle.reserve_working(caller).unwrap();
    assert!(handle.usage().values_bytes >= caller.size());
    assert!(handle.usage().work_bytes > 0);
    let authority = Authority {
        execution: handle.clone(),
        gate: gate.clone(),
        _work: work,
    };
    let descriptor = pending.bind(actual.source, authority).unwrap();
    let peer_task = std::thread::spawn(move || {
        let mut bytes = [0; HEADER_BYTES];
        peer.read_exact(&mut bytes).unwrap();
        let mut response = Header::decode(&bytes).unwrap();
        assert_eq!(response.kind, Kind::Finish);
        response.kind = Kind::ReaderDone;
        response.encode(&mut bytes).unwrap();
        peer.write_all(&bytes).unwrap();
        let mut end = [0; 1];
        assert_eq!(
            peer.read(&mut end).unwrap(),
            0,
            "real original range FD is closed before Host completion can establish Completed"
        );
    });
    let await_host = {
        let client = Client::attach(descriptor).unwrap();
        let mut header = [0; HEADER_BYTES];
        client.finish(&mut header).unwrap()
    };
    peer_task.join().unwrap();
    drop(pw);
    assert!(
        handle.usage().work_bytes > 0,
        "ReaderDone/FD-close/receipt do not return actual live authority Work"
    );
    assert!(!handle.usage().producer_joined);
    let result = gate.require_completion(handle);
    if failed {
        assert_eq!(result, Err(HdfsExecutionError::Authority));
        assert!(handle.check_completed_current().is_err());
    } else {
        result.unwrap();
        assert!(handle.check_completed_current().is_ok());
        gate.require_completion(handle).unwrap();
    }
    assert_eq!(
        gate.install_completion(handle, &encoded),
        Err(HdfsExecutionError::Authority),
        "consumed receipt cannot be replayed/reissued"
    );
    drop(await_host);
    assert_eq!(
        handle.usage().work_bytes,
        0,
        "actual final authority/scoped Work frees before that original share returns"
    );
    drop(gate);
    assert_eq!(handle.usage().open_control_bytes, 0);
    assert_eq!(handle.usage().values_bytes, 0);
}
#[test]
fn actual_range_reader_done_receipt_foreign_replay_and_original_pw_are_separate_facts() {
    let source = info();
    let (owner, handle) = executing(&source);
    complete_through_actual_range_gate_and_bound_receipt(&owner, &handle, &source, false);
    assert!(handle.check_completed_current().is_ok());
    assert!(!handle.usage().producer_joined);
}
#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn completed_job_retains_h2_receive_control_for_result_ack() {
    use bytes::native_funding::{
        AllocationRequest, IpcCharge, SourceAllocationRequest, SourceOperation,
    };
    use prisena_format_plugin_contract::reader_pregrant::{Kind, PregrantFrame};
    use sha2::{Digest, Sha256};

    let source = info();
    let (owner, handle) = executing(&source);
    let pregrant = PregrantFrame {
        kind: Kind::Metadata,
        ticket: *b"0123456789abcdef0123456789abcdef",
        operation_pregrant: source.pregrant_nonce,
        header_sha256: [7; 32],
        whole_input_bytes: 4096,
        dispatch_ordinal: 1,
    };
    let mut frozen = [0; 144];
    pregrant.encode(&mut frozen).unwrap();
    let (events, mut keeper) = crate::NativeJobEventOriginal::new(
        handle.bootstrap_scope().unwrap(),
        pregrant,
        Sha256::digest(frozen).into(),
        handle.clone(),
    )
    .unwrap();
    let scope = events.native_scope();

    complete_through_actual_range_gate_and_bound_receipt(&owner, &handle, &source, false);
    let fence =
        crate::source_range::HdfsCompletionFence::from_actual_component_gate(handle.clone())
            .unwrap();
    handle
        .begin_native_session_commit(&fence)
        .unwrap()
        .mark_published();
    owner.close_after_actual_join().unwrap();
    owner.producer_joined().unwrap();
    assert!(handle.check_current().is_err());
    assert!(events.check_request_current().is_ok());

    let actual =
        tonic::transport::server::NativeConnectionOrigin::recv_event_current_requested_layouts();
    // Same source operation and layout as H2 queuing the bound request DATA.
    let request = || unsafe {
        SourceAllocationRequest::from_source(
            SourceOperation::H2RecvEvent,
            AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            },
        )
    };
    let charge = scope.reserve_source_request(request());
    let admitted = charge.is_ok();
    drop(charge);

    events.seal_producer();
    assert!(scope.reserve_source_request(request()).is_err());
    drop(scope);
    drop(events);
    assert!(keeper.try_retire());
    assert!(!handle.usage().fault);
    assert!(
        admitted,
        "completed Job's bound control DATA must reach the raw reader"
    );
}

#[test]
fn actual_failed_host_receipt_never_builds_completed_phase_even_after_real_range_close() {
    let source = info();
    let (owner, handle) = executing(&source);
    complete_through_actual_range_gate_and_bound_receipt(&owner, &handle, &source, true);
    assert!(handle.check_completed_current().is_err());
    assert!(!handle.usage().producer_joined);
}

#[test]
fn true_join_work_bootstrap_and_last_gate_control_are_independent_retirement_facts() {
    use prisena_format_plugin_contract::reader_retirement::{Kind, Role};
    let source = info();
    let (owner, execution) = executing(&source);
    let import = owner
        .take_prepared_retirement(Role::OpenImport)
        .unwrap()
        .unwrap();
    let loan = execution
        .reserve_open_control(crate::reader_job::ReaderGate::control_layout().unwrap())
        .unwrap();
    let gate = crate::reader_job::ReaderGateRef::new(&execution, loan).unwrap();
    let late = gate.clone();
    drop(gate);
    owner.close_after_actual_join().unwrap();
    owner.producer_joined().unwrap();
    assert!(execution.usage().producer_joined);
    assert!(execution.usage().work_retired);
    assert!(execution.usage().bootstrap_sealed);
    assert!(execution.usage().open_control_bytes > 0);
    assert!(!execution.usage().fault);
    assert_eq!(sent_kind(&import, 1), Some(Kind::ImportWorkRetired));
    assert_eq!(sent_kind(&import, 1), Some(Kind::BootstrapValuesRetired));
    assert!(import.ready());
    assert!(
        Arc::weak_count(&import) > 0,
        "real initial Control cannot retire while actual Gate control alias/loan survives"
    );
    drop(late);
    assert_eq!(execution.usage().open_control_bytes, 0);
    assert_eq!(Arc::weak_count(&import), 0);
    assert!(!execution.usage().fault);
}
