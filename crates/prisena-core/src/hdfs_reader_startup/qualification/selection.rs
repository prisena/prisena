//! Private source-selected constructor. Static tables describe the independently
//! compiled child; exact actual Host/Core getters check their own constructors.
//! No peer description, subtotal, caller amount, test adapter or flag enters.
use super::*;
use crate::connection_registry::hdfs_access::reader_runner::{
    selected_native_runner_task_source_layouts, selected_runner_bytes,
};
use prisena_format_plugin_contract::{
    hdfs_reader::Operation, hdfs_reader_source::MAX_PRIVATE_BYTES, native_source_layouts as table,
    native_source_layouts::SourceLayoutRow,
};
use prisena_format_plugin_host::hdfs_reader_startup::{
    ReaderStartupFundingDomain, selected_reader_startup_platform_requirements,
};
#[derive(Clone, Copy, Debug)]
pub(super) enum SelectionFailure {
    Table,
    Source,
    Layout,
    Capacity,
    Profile,
    Platform,
}
fn layout(family: &str, role: &str) -> Result<Layout, SelectionFailure> {
    let mut rows = table::ROWS
        .iter()
        .filter(|row| row.family == family && row.role == role);
    let row = rows.next().ok_or(SelectionFailure::Layout)?;
    if rows.next().is_some() || row.max_simultaneous == 0 {
        return Err(SelectionFailure::Layout);
    }
    let (bytes, align) = row.requested.ok_or(SelectionFailure::Layout)?;
    Layout::from_size_align(bytes, align).map_err(|_| SelectionFailure::Layout)
}
fn matches(row: SourceLayoutRow) -> bool {
    let mut expected = table::ROWS
        .iter()
        .filter(|other| other.family == row.family && other.role == row.role);
    let first = expected.next();
    let matched = first == Some(&row) && expected.next().is_none();
    #[cfg(test)]
    if !matched {
        eprintln!("ACTUAL_NATIVE_SOURCE_ROW_MISMATCH actual={row:?} expected={first:?}");
    }
    matched
}
fn sum(values: impl IntoIterator<Item = usize>) -> Result<usize, SelectionFailure> {
    values.into_iter().try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(SelectionFailure::Capacity)
    })
}
fn family_totals(family: &str, except: &[&str]) -> Result<(usize, usize), SelectionFailure> {
    let mut live = 0usize;
    let mut ipc = 0usize;
    let mut count = 0usize;
    for row in table::ROWS
        .iter()
        .filter(|row| row.family == family && !except.contains(&row.role))
    {
        let (size, _) = row.requested.ok_or(SelectionFailure::Layout)?;
        live = sum([
            live,
            size.checked_mul(row.max_simultaneous)
                .ok_or(SelectionFailure::Capacity)?,
        ])?;
        ipc = sum([
            ipc,
            row.ipc_bytes
                .checked_mul(row.max_simultaneous)
                .ok_or(SelectionFailure::Capacity)?,
        ])?;
        count += 1;
    }
    if count == 0 || ipc > live {
        return Err(SelectionFailure::Layout);
    }
    Ok((live, ipc))
}

/// Actual closed Core controls for independent source-table generation. Values
/// already paid by run/producer/metadata stay descriptive here, not recharged as
/// startup. No fake aggregate Layout represents a source subtotal or capacity.
pub(crate) fn visit_core_source_rows(mut emit: impl FnMut(SourceLayoutRow)) -> Result<(), ()> {
    let family = "reader.startup.core";
    let mut part = |role, requested: Option<Layout>, ipc, copies| {
        emit(SourceLayoutRow {
            family,
            role,
            requested: requested.map(|v| (v.size(), v.align())),
            ipc_bytes: ipc,
            max_simultaneous: copies,
        })
    };
    // These actual inline values are already paid by the same persistent
    // cold-runtime owner before selection, never by a Job/Runner allowance.
    for (role, working) in [
        "runtime-source-selection-census-working",
        "runtime-source-selection-result-working",
    ]
    .into_iter()
    .zip(super::native_runtime_selection_working_layouts())
    {
        part(role, Some(working), 0, 1);
    }
    for item in inspect_selected().known_layouts() {
        let role = match item.storage() {
            KnownStorage::HostStartupFrames => "host-frame-type",
            KnownStorage::ReaderPreGrantFrames => "child-frame-type",
            KnownStorage::ReaderProfileVerificationScratch => "child-profile-scratch-type",
            KnownStorage::NativeProcessPaymentInline => "process-payment-inline",
            KnownStorage::NativeRunnerPaymentInline => "runner-payment-inline",
            KnownStorage::NativeValueSettlementInline => "settlement-inline",
            KnownStorage::RunnerControlInline => "runner-control-inline",
            KnownStorage::RunnerRegistryInline => "runner-registry-inline",
            KnownStorage::RunnerContextInline => "runner-context-inline",
            KnownStorage::OriginalProducerDebtorInline => "producer-debt-inline",
            KnownStorage::OriginalProducerStateInline => "producer-state-inline",
            KnownStorage::OriginalProducerOwnerInline => "producer-owner-inline",
            KnownStorage::NativeMetadataOwnerInline => "metadata-owner-inline",
            KnownStorage::NativeMetadataPreparationInline => "metadata-preparation-inline",
            KnownStorage::NativePreparedReaderJobInline => "prepared-reader-inline",
            KnownStorage::OriginalHostTaskDebtorInline => "host-task-debt-inline",
            KnownStorage::OriginalHostTaskStateInline => "host-task-state-inline",
            KnownStorage::OriginalHostTaskOwnerInline => "host-task-owner-inline",
        };
        part(role, Some(item.layout()), 0, 1);
    }
    for (role, requested) in [
        "execution-authority",
        "execution-correlation",
        "execution-supply",
        "execution-registration",
        "execution-delivery",
        "execution-outcome",
        "execution-range-endpoint",
        "execution-unused-supply",
    ]
    .into_iter()
    .zip(crate::host::selected_native_reader_execution_layouts())
    {
        part(role, Some(requested), 0, 1);
    }
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    for (role, requested) in [
        "metadata-cleanup-plan-working",
        "metadata-cleanup-execution-working",
        "metadata-cleanup-result-working",
        "metadata-cleanup-observation-transfer-working",
    ]
    .into_iter()
    .zip(crate::host::selected_native_metadata_cleanup_layouts())
    {
        part(role, Some(requested), 0, 1);
    }
    let runner = selected_native_runner_task_source_layouts().map_err(|_| ())?;
    for (role, requested) in [
        ("runner-scope-arc", runner.scope_arc),
        ("runner-charge-owner", runner.charge_owner),
        ("runner-original-working", runner.original_working),
        ("runner-join-handle", runner.join_handle),
        ("runner-task-cell", runner.blocking.cell.layout),
        ("runner-task-invoice", runner.blocking.invoice.layout),
        ("runner-control-arc", runner.control_arc),
        ("runner-state-box", runner.state_box),
        ("runner-running-working", runner.running_working),
        ("runner-closure-working", runner.closure_working),
        ("runner-request-working", runner.request_working),
        ("runner-finish-future", runner.finish_future),
        ("runner-bridge-future", runner.bridge_future),
        ("runner-joined-fact", runner.joined_fact),
        ("runner-unsubmitted-fact", runner.unsubmitted_fact),
    ] {
        part(role, Some(requested), 0, 1);
    }
    part(
        "runner-task-closure-box",
        runner.blocking.closure_box.map(|v| v.layout),
        0,
        1,
    );
    use crate::hdfs_reader_export::FormatRetirementSink as Sink;
    for (role, requested) in [
        (
            "settlement-node",
            prisena_format_plugin_host::RetirementNode::<Sink>::requested_layout(),
        ),
        (
            "settlement-sink",
            prisena_format_plugin_host::RetirementNode::<Sink>::keeper_layout(),
        ),
        (
            "settlement-epoch-proof",
            prisena_format_plugin_host::RetirementNode::<Sink>::epoch_proof_layout(),
        ),
        (
            "settlement-readiness",
            prisena_format_plugin_host::HostReaderReadiness::requested_layout(),
        ),
        (
            "settlement-source",
            prisena_format_plugin_host::ReaderRetirementSource::requested_layout(),
        ),
    ] {
        part(
            role,
            Some(requested),
            if role == "settlement-node" {
                prisena_format_plugin_host::RetirementNode::<Sink>::early_ipc_capacity_bytes()
            } else {
                0
            },
            1,
        );
    }
    Ok(())
}

pub(super) fn select_compiled() -> Result<SelectedNativeStartupQualification, SelectionFailure> {
    table::check_target().map_err(|_| SelectionFailure::Table)?;
    if !table::MISSING_SOURCE_FAMILIES.is_empty() || table::SOURCE_DATA_SHA256 == [0; 32] {
        return Err(SelectionFailure::Table);
    }
    let process = table::compiled_native_worker_process_source_requirements("parquet")
        .map_err(|_| SelectionFailure::Source)?;
    process.validate().map_err(|_| SelectionFailure::Source)?;
    if !crate::host::native_worker_process_source_factory().selects("parquet") {
        return Err(SelectionFailure::Source);
    }
    let open = super::super::open::select_compiled_open().map_err(|_| SelectionFailure::Profile)?;
    let reader = table::compiled_native_reader_source_requirements("parquet")
        .map_err(|_| SelectionFailure::Source)?;
    if reader.plugin_id != "parquet"
        || reader.operation != open.operation
        || reader.reading.operation != Operation::Open
        || table::READER_SOURCE_REQUIREMENTS
            .iter()
            .filter(|row| row.plugin_id == "parquet")
            .count()
            != 1
        || table::reader_source_digest(&reader).map_err(|_| SelectionFailure::Table)?
            != reader.source_digest
    {
        return Err(SelectionFailure::Profile);
    }
    reader
        .reading
        .validate()
        .map_err(|_| SelectionFailure::Capacity)?;
    reader
        .transport
        .validate(reader.reading)
        .map_err(|_| SelectionFailure::Capacity)?;
    let census = crate::host::selected_native_reader_startup_census()
        .map_err(|_| SelectionFailure::Source)?;
    if census.process_payment_layout() != Layout::new::<NativeReaderProcessPayment>()
        || census.spawn_action_count() != 10
        || census.argv_pointer_slots() != 3
        || census.envp_pointer_slots() != 1
        || census.host_owned_startup_fd_slots() != 9
        || census.child_inherited_fd_slots() != 3
        || census.child_stdio_fd_slots() != 3
        || census.child_temporary_check_fd_slots() != 1
    {
        return Err(SelectionFailure::Layout);
    }
    let mut valid = true;
    let mut host_count = 0usize;
    let mut child_count = 0usize;
    census.visit_source_parts(|part| {
        let family = match part.funding_domain() {
            ReaderStartupFundingDomain::Runner => {
                host_count += 1;
                "reader.startup.host"
            }
            ReaderStartupFundingDomain::Process => {
                child_count += 1;
                "reader.startup.child"
            }
        };
        valid &= matches(part.row(family));
    });
    valid &= table::ROWS
        .iter()
        .filter(|row| row.family == "reader.startup.host")
        .count()
        == host_count
        && table::ROWS
            .iter()
            .filter(|row| row.family == "reader.startup.child")
            .count()
            == child_count;
    let mut core_count = 0usize;
    visit_core_source_rows(|row| {
        core_count += 1;
        valid &= matches(row);
    })
    .map_err(|_| SelectionFailure::Layout)?;
    valid &= table::ROWS
        .iter()
        .filter(|row| row.family == "reader.startup.core")
        .count()
        == core_count;
    if !valid {
        return Err(SelectionFailure::Layout);
    }
    let platform =
        selected_reader_startup_platform_requirements().map_err(|_| SelectionFailure::Platform)?;
    if platform.socket_ends() != 6
        || platform.temporary_spawn_duplicates() != 3
        || platform.capacity_allowance_bytes() != 6 * 2 * (8192 + 65536)
    {
        return Err(SelectionFailure::Platform);
    }
    let retained = prisena_format_plugin_host::compiled_native_retained_source_plan::<
        crate::host::PreparedRetainedProjectionIngress,
    >()
    .map_err(|_| SelectionFailure::Source)?;
    crate::host::verify_native_retained_future_source_parts(&retained)
        .map_err(|_| SelectionFailure::Source)?;
    let profile = reader.layout_profile;
    for (role, actual) in [
        ("payment", profile.layouts.payment),
        ("nn_funding", profile.layouts.nn_funding),
        ("located_reply", profile.layouts.located_reply),
        ("partition", profile.layouts.partition),
    ] {
        if actual.layout().map_err(|_| SelectionFailure::Layout)?
            != layout("reader.child.profile", role)?
        {
            return Err(SelectionFailure::Layout);
        }
    }
    let nn = prisena_hdfs_nn::located_file_info_reservation_quote_for_owner(
        profile
            .layouts
            .located_reply
            .layout()
            .map_err(|_| SelectionFailure::Layout)?,
    )
    .ok_or(SelectionFailure::Capacity)?;
    let final_headroom = profile
        .layouts
        .final_reservation(
            nn.requested_bytes,
            nn.kerberos_bytes,
            nn.payment_count,
            prisena_hdfs_file_observation::MAX_DECODED_BYTES,
        )
        .map_err(|_| SelectionFailure::Capacity)?;
    if profile.final_reservation != final_headroom {
        return Err(SelectionFailure::Profile);
    }
    // The private Reader constructor independently exports its complete
    // control quote. Host's mutex backing is a different source and must not
    // replace the Reader's selected platform policy. This is compiled data,
    // source-digest checked above, never a price supplied by a running peer.
    let partition = reader.partition_control_bytes;
    if partition
        <= sum([
            profile.layouts.partition.bytes as usize,
            std::mem::size_of::<[usize; 2]>(),
        ])?
    {
        return Err(SelectionFailure::Layout);
    }
    let runtime = family_totals(
        "reader.child.control",
        &["serve-future", "final-write-future"],
    )?;
    if runtime
        != (
            reader.runtime_control_bytes,
            reader.runtime_control_ipc_bytes,
        )
    {
        #[cfg(test)]
        eprintln!(
            "ACTUAL_NATIVE_CHILD_RUNTIME_SOURCE_MISMATCH rows={runtime:?} quoted={:?}",
            (
                reader.runtime_control_bytes,
                reader.runtime_control_ipc_bytes
            )
        );
        return Err(SelectionFailure::Layout);
    }
    let serve = layout("reader.child.control", "serve-future")?;
    let final_io = layout("reader.child.control", "final-write-future")?;
    let minimum_live = sum([
        partition,
        runtime.0,
        serve.size().max(final_io.size()),
        final_headroom.bytes as usize,
    ])?;
    let minimum_crypto = sum([serve.size(), final_headroom.kerberos_bytes as usize])?;
    if reader.reading.live_bytes < minimum_live as u64
        || reader.reading.kerberos_bytes < minimum_crypto as u64
        || reader.reading.ipc_live_bytes
            < sum([
                runtime.1,
                prisena_format_plugin_contract::reader_range::HEADER_BYTES,
            ])? as u64
        || reader.capsule_maximum_bytes < 4
        || reader.capsule_maximum_bytes > MAX_PRIVATE_BYTES
        || sum([
            reader.capsule_maximum_bytes,
            reader.reading.kerberos_bytes as usize,
        ])? > crate::hdfs_account::selected_original_reading_limits().kerberos_bytes
    {
        return Err(SelectionFailure::Capacity);
    }
    let limits = crate::hdfs_account::selected_original_reading_limits();
    // Actual same-original counts: one existing intention Runner, one Format
    // producer, one Format queue and one future settlement receiver. These are
    // independent from Reader's declared finite capacities and cannot overlap.
    if usize::from(reader.reading.owned_tasks)
        .checked_add(2)
        .is_none_or(|n| n > limits.tasks)
        || usize::from(reader.reading.queued_operations)
            .checked_add(3)
            .is_none_or(|n| n > limits.queued_operations)
    {
        return Err(SelectionFailure::Capacity);
    }
    let legacy = reader.legacy_namenode;
    for (actual, assigned) in [
        (legacy.payload, reader.transport.namenode),
        (legacy.final_control, reader.transport.final_control),
    ] {
        if actual.connections < assigned.attempts
            || actual.calls < assigned.attempts
            || actual.stream_bytes < assigned.stream_bytes
            || actual.logical_bytes == 0
        {
            return Err(SelectionFailure::Capacity);
        }
    }
    if legacy
        .payload
        .calls
        .checked_add(legacy.final_control.calls)
        .is_none_or(|n| n > crate::hdfs_account::NN_CALL_CEILING)
        || legacy
            .payload
            .connections
            .checked_add(legacy.final_control.connections)
            .is_none_or(|n| n > 192)
        || legacy
            .payload
            .stream_bytes
            .checked_add(legacy.final_control.stream_bytes)
            .is_none_or(|n| n > crate::hdfs_account::NN_STREAM_CEILING)
        || legacy
            .payload
            .logical_bytes
            .checked_add(legacy.final_control.logical_bytes)
            .is_none_or(|n| n > 512 * 1024 * 1024)
    {
        return Err(SelectionFailure::Capacity);
    }
    // Reap frees child storage/count, not Host stack or transferred endpoints.
    // Host fixed work remains on SAME actual Runner ticket until true Task free.
    let runner_bytes = sum([
        selected_runner_bytes().map_err(|_| SelectionFailure::Source)?,
        census.host_rust_bytes(),
    ])?;
    let process_bytes = census.child_pregrant_bytes();
    let settlement_bytes = sum([
        crate::hdfs_reader_export::FormatRetirementSink::requested_control_bytes()
            .map_err(|_| SelectionFailure::Source)?,
        platform.capacity_allowance_bytes(),
    ])?;
    let fmt = sum([
        open.format_bytes[0],
        open.format_bytes[1],
        open.format_bytes[2],
        open.format_bytes[3],
        open.bootstrap.live_bytes,
    ])?;
    let capsule = crate::hdfs_reader_export::HostCapsuleEnvelope::requested_live_bytes(
        reader.capsule_maximum_bytes,
    )
    .map_err(|_| SelectionFailure::Capacity)?;
    if sum([capsule, reader.reading.kerberos_bytes as usize])? > limits.kerberos_bytes {
        return Err(SelectionFailure::Capacity);
    }
    let startup_control =
        crate::hdfs_account::reading::NativeReaderStartupHold::requested_control_bytes()
            .map_err(|_| SelectionFailure::Capacity)?;
    let execution_control = crate::host::selected_native_reader_execution_layouts()
        .into_iter()
        .try_fold(0usize, |sum, layout| {
            sum.checked_add(layout.size())
                .ok_or(SelectionFailure::Capacity)
        })?;
    let permit = Layout::new::<crate::hdfs_account::Permit>().size();
    let escrow_control = Layout::new::<crate::hdfs_account::reading::HostReadEscrow>().size();
    let producer_control =
        crate::hdfs_account::reading::OriginalFormatProducer::requested_control_bytes();
    let producer_task =
        crate::hdfs_account::reading::OriginalFormatProducer::task_owner_layout().size();
    let host_task_control =
        crate::hdfs_account::reading::OriginalReaderHostTask::requested_control_bytes();
    let worker_sender = open.import_layouts.format_retirement.size();
    let permit_count = [2usize, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]
        .into_iter()
        .sum::<usize>();
    // Reader crypto/noncrypto2; Format+quarantine2; escrow, Process,
    // startupcontrol, Hostexecution, Runner, settlement, ProducerControl,
    // producerTask, WorkerSender and HostTaskControl each1 = fourteen fees.
    let peak = sum([
        reader.reading.live_bytes as usize,
        fmt,
        runner_bytes,
        process_bytes,
        settlement_bytes,
        capsule,
        startup_control,
        execution_control,
        escrow_control,
        // Each separate original predebit physically owns its own Permit;
        // prepaid Runner/settlement MOVE once rather than reserving a second.
        producer_control,
        producer_task,
        host_task_control,
        worker_sender,
        permit
            .checked_mul(permit_count)
            .ok_or(SelectionFailure::Capacity)?,
    ])?;
    if peak > crate::hdfs_account::selected_original_reading_limits().bytes {
        return Err(SelectionFailure::Capacity);
    }
    let ipc_peak =
        sum([
            reader.reading.ipc_live_bytes as usize,
            open.format_bytes[4],
            open.format_bytes[5],
            open.format_bytes[2],
            open.bootstrap.ipc_bytes,
            census.host_ipc_bytes(),
            census.child_pregrant_ipc_bytes(),
            capsule,
            prisena_format_plugin_host::RetirementNode::<
                crate::hdfs_reader_export::FormatRetirementSink,
            >::early_ipc_capacity_bytes(),
        ])?;
    if ipc_peak > limits.ipc_bytes {
        return Err(SelectionFailure::Capacity);
    }
    Ok(SelectedNativeStartupQualification {
        open,
        retained,
        process_payment_layout: census.process_payment_layout(),
        process_bytes,
        process_ipc_bytes: census.child_pregrant_ipc_bytes(),
        runner_bytes,
        runner_ipc_bytes: census.host_ipc_bytes(),
        settlement_bytes,
        settlement_ipc_bytes: prisena_format_plugin_host::RetirementNode::<
            crate::hdfs_reader_export::FormatRetirementSink,
        >::early_ipc_capacity_bytes(),
        transport: crate::hdfs_account::reading::transport::ReaderTransportPlan {
            namenode: crate::hdfs_account::reading::transport::RpcClaims {
                calls: reader.transport.namenode.calls,
                attempts: reader.transport.namenode.attempts,
                socket_stream_bytes: reader.transport.namenode.stream_bytes,
            },
            datanode: crate::hdfs_account::reading::transport::DnClaims {
                segments: reader.transport.datanode.segments,
                attempts: reader.transport.datanode.attempts,
                decoded_bytes: reader.transport.datanode.decoded_bytes,
                socket_stream_bytes: reader.transport.datanode.stream_bytes,
            },
            final_control: crate::hdfs_account::reading::transport::RpcClaims {
                calls: reader.transport.final_control.calls,
                attempts: reader.transport.final_control.attempts,
                socket_stream_bytes: reader.transport.final_control.stream_bytes,
            },
        },
        legacy_namenode: legacy,
        capsule_maximum_bytes: reader.capsule_maximum_bytes,
        reading_request: reader.reading,
        reader_profile: profile,
    })
}
