//! Compiled finite HDFS development Open requirements. This is read-only DATA,
//! not Source8, payment, admission, a new budget or a native acceptance receipt.
//! Original128MiB/Worker64MiB/Host256MiB and all policy counts stay unchanged.
use super::{hdfs_capture, hdfs_capture_inputs, hdfs_job_open, reader_range};
use prisena_format_worker_runtime::{
    HdfsAllocationLoan, HdfsExecutionError, HdfsOpenResourceProfile,
};
use prisena_parquet::{
    ParquetOpenBudget,
    capture_funding::{
        FundedCaptureSourceBounds, FundedCaptureSourceLayouts, funded_capture_source_bounds,
        funded_capture_source_layouts,
    },
};
use prisena_plugin_sdk::{
    hdfs_session_store::HdfsSessionSourceLayouts,
    range_storage::{HdfsRangeSourceLayouts, hdfs_range_source_layouts},
    session_admission::{HdfsAdmissionSourceLayouts, hdfs_admission_source_layouts},
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;

// Explicit finite development domain capacities selected within the EXISTING
// original/process ceilings. They are neither source prices nor prior payment.
// Every actual dynamic Layout still needs its own original before-constructor
// invoice. Larger metadata, journals or encoded responses can truthfully hit
// their owning limit; local/S3 default Parquet capabilities are unchanged.
const PLANNING_BYTES: usize = 16 * 1024 * 1024;
const WORKING_BYTES: usize = 8 * 1024 * 1024;
const QUARANTINE_BYTES: usize = 4 * 1024 * 1024;
const EXISTING_WORKER_BYTES: usize = 64 * 1024 * 1024;

/// Exact private actual source quantities; no underlying value/Arc/Weak escapes.
#[derive(Clone, Copy, Debug)]
pub struct ParquetActualSourceLayouts {
    pub capture: FundedCaptureSourceLayouts,
    pub capture_bounds: FundedCaptureSourceBounds,
    pub session: HdfsSessionSourceLayouts,
    pub admission: HdfsAdmissionSourceLayouts,
    pub ranges: HdfsRangeSourceLayouts,
    pub native_inputs: [Layout; 4],
    pub capture_owners: [Layout; 6],
    pub job_capture: [Layout; 2],
    pub document: [Layout; 7],
    pub session_working: [Layout; 3],
    pub range_kernel: [Layout; 4],
    pub capture_future: Layout,
    pub capture_future_wrapper: Layout,
    /// SAME original driver/header control, not a second channel or account.
    pub runtime_driver_bytes: usize,
    /// Complete same-original alias-drop working, distinct from Session roots.
    pub session_alias_drop_working: Layout,
}
pub fn parquet_hdfs_actual_source_layouts() -> Result<ParquetActualSourceLayouts, HdfsExecutionError>
{
    let kernel = reader_range::hdfs::control_layouts()?;
    Ok(ParquetActualSourceLayouts {
        capture: funded_capture_source_layouts::<HdfsAllocationLoan>()
            .map_err(|_| HdfsExecutionError::Capacity)?,
        capture_bounds: funded_capture_source_bounds(),
        session: crate::hdfs_native_sessions::native_session_source_layouts()
            .map_err(|_| HdfsExecutionError::Capacity)?,
        admission: hdfs_admission_source_layouts(),
        ranges: hdfs_range_source_layouts().map_err(|_| HdfsExecutionError::Capacity)?,
        native_inputs: hdfs_capture_inputs::native_capture_inputs_source_layouts(),
        capture_owners: hdfs_capture::capture_owner_source_layouts(),
        job_capture: hdfs_job_open::job_capture_source_layouts(),
        document: crate::document::hdfs_funded::native_open_document_source_layouts::<
            hdfs_capture::HdfsCaptureFunding,
        >()
        .map_err(|_| HdfsExecutionError::Capacity)?,
        session_working: crate::hdfs_native_sessions::session_working_source_layouts(),
        range_kernel: kernel.kernel,
        capture_future: kernel.capture_future,
        capture_future_wrapper: kernel.future_wrapper,
        runtime_driver_bytes: kernel.runtime_driver_bytes,
        session_alias_drop_working:
            prisena_format_worker_runtime::hdfs_session_alias_drop_working_layout()?,
    })
}
/// Selected finite format domain capacities and actual same-driver controls.
/// These cannot replace the full runtime transport/process source requirements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParquetFormatSourceRequirements {
    pub metadata_digest: [u8; 32],
    pub planning_bytes: usize,
    pub working_bytes: usize,
    pub quarantine_bytes: usize,
    pub control_bytes: usize,
}
fn layout(digest: &mut Sha256, value: Layout) {
    digest.update((value.size() as u64).to_be_bytes());
    digest.update((value.align() as u64).to_be_bytes());
}
pub fn parquet_hdfs_format_source_requirements()
-> Result<ParquetFormatSourceRequirements, HdfsExecutionError> {
    let source = parquet_hdfs_actual_source_layouts()?;
    let mut digest = Sha256::new();
    digest.update(b"prisena/parquet/hdfs/finite-open-source/v1");
    digest.update(std::env::consts::OS.as_bytes());
    digest.update(std::env::consts::ARCH.as_bytes());
    digest.update(b"same-original-funded-capture/default-empty-request/no-extensions/no-async-range/pthread-equal");
    let budget = ParquetOpenBudget::default();
    for value in [
        budget.subject_retained_bytes,
        budget.footer_bytes,
        budget.schema_fields,
        budget.row_groups,
        budget.column_chunks,
        budget.pages,
        budget.page_header_bytes,
        budget.offset_index_bytes_per_subject,
        budget.offset_index_bytes_per_session,
        PLANNING_BYTES as u64,
        WORKING_BYTES as u64,
        QUARANTINE_BYTES as u64,
        source.ranges.maximum_data_bytes as u64,
        source.admission.index_capacity as u64,
    ] {
        digest.update(value.to_be_bytes());
    }
    for value in [
        source.capture_bounds.materializer_error_context_bytes,
        source.capture_bounds.materializer_error_fields,
        source.capture_bounds.arrow_error_context_bytes,
        source.capture_bounds.hint_fields,
        source.capture_bounds.hint_depth,
        source.capture_bounds.hint_error_context_bytes,
        source.capture_bounds.schema_depth,
        source.capture_bounds.page_scan_block_bytes,
        source.capture_bounds.coalesced_page_scan_bytes,
    ] {
        digest.update((value as u64).to_be_bytes());
    }
    // Stable source order, preserving each complete layout and alignment. No
    // serialized caller count, peer echo, observed allocation or fixture enters.
    for value in [
        source.capture.captured_subject_working,
        source.capture.captured_subject_arc,
        source.capture.allocation_entry,
        source.capture.initial_journal,
        source.capture.capture_loans_working,
        source.capture.capture_retirement_working,
        source.capture.funded_subject_working,
        source.capture.provenance_working,
        source.session.session_arc,
        source.session.node,
        source.session.store_working,
        source.session.state_working,
        source.session.publication_working,
        source.session.refused_working,
        source.session.unpublished_working,
        source.session.alias_working,
        source.admission.root,
        source.admission.state_working,
        source.admission.native_index_cell,
        source.admission.native_index_owner_working,
        source.admission.native_admission_working,
        source.admission.index_record_working,
        source.ranges.state_arc,
        source.ranges.two_slots,
        source.ranges.native_mutex,
        source.ranges.byte_shared,
        source.ranges.construction_control_upper,
        source.ranges.registry_working,
        source.ranges.channel_working,
        source.ranges.quarantine_working,
        source.ranges.pending_publication_working,
        source.ranges.anchor_working,
        source.ranges.reservation_working,
        source.ranges.payments_working,
        source.ranges.format_lease_working,
        source.capture_future,
        source.capture_future_wrapper,
        source.session_alias_drop_working,
    ] {
        layout(&mut digest, value);
    }
    for value in source
        .native_inputs
        .into_iter()
        .chain(source.capture_owners)
        .chain(source.job_capture)
        .chain(source.document)
        .chain(source.session_working)
        .chain(source.range_kernel)
    {
        layout(&mut digest, value);
    }
    digest.update((source.runtime_driver_bytes as u64).to_be_bytes());
    let control_bytes = source
        .range_kernel
        .into_iter()
        .chain([source.capture_future, source.capture_future_wrapper])
        .try_fold(source.runtime_driver_bytes, |n, p| n.checked_add(p.size()))
        .ok_or(HdfsExecutionError::Capacity)?;
    Ok(ParquetFormatSourceRequirements {
        metadata_digest: digest.finalize().into(),
        planning_bytes: PLANNING_BYTES,
        working_bytes: WORKING_BYTES,
        quarantine_bytes: QUARANTINE_BYTES,
        control_bytes,
    })
}
/// Complete readonly factory: runtime's fixed full-source requirements MUST be
/// implemented from actual transport/caller/epoch/codec/task sources. A partial
/// subtotal or default Err stub is not an implementation of that shared seam.
/// A returned profile is still DATA: Core Source8/caller/native gates own use.
pub fn parquet_hdfs_open_resource_profile() -> Result<HdfsOpenResourceProfile, HdfsExecutionError> {
    let format = parquet_hdfs_format_source_requirements()?;
    let runtime = prisena_format_worker_runtime::native_hdfs_open_source_requirements()?;
    if runtime.output_ipc_bytes
        != format
            .planning_bytes
            .checked_add(format.working_bytes)
            .ok_or(HdfsExecutionError::Capacity)?
    {
        return Err(HdfsExecutionError::Authority);
    }
    let control_bytes = runtime
        .control_bytes
        .checked_add(format.control_bytes)
        .ok_or(HdfsExecutionError::Capacity)?;
    let live = format
        .planning_bytes
        .checked_add(format.working_bytes)
        .and_then(|n| n.checked_add(format.quarantine_bytes))
        .and_then(|n| n.checked_add(control_bytes))
        .and_then(|n| n.checked_add(runtime.bootstrap.live_bytes))
        .ok_or(HdfsExecutionError::Capacity)?;
    let ipc = runtime
        .control_ipc_bytes
        .checked_add(format.quarantine_bytes)
        .and_then(|n| n.checked_add(runtime.output_ipc_bytes))
        .and_then(|n| n.checked_add(runtime.bootstrap.ipc_bytes))
        .ok_or(HdfsExecutionError::Capacity)?;
    if live > EXISTING_WORKER_BYTES
        || ipc > EXISTING_WORKER_BYTES
        || runtime.digest == [0; 32]
        || runtime.control_ipc_bytes > control_bytes
        || runtime.output_ipc_bytes == 0
        || runtime.control_ipc_bytes < prisena_format_plugin_contract::reader_range::HEADER_BYTES
    {
        return Err(HdfsExecutionError::Capacity);
    }
    runtime
        .bootstrap
        .validate()
        .map_err(|_| HdfsExecutionError::Capacity)?;
    let mut digest = Sha256::new();
    digest.update(b"prisena/parquet/hdfs/complete-open-profile/v1");
    digest.update(format.metadata_digest);
    digest.update(runtime.digest);
    for value in [
        runtime.bootstrap.live_bytes,
        runtime.bootstrap.ipc_bytes,
        format.planning_bytes,
        format.working_bytes,
        format.quarantine_bytes,
        control_bytes,
        runtime.control_ipc_bytes,
        runtime.output_ipc_bytes,
    ] {
        digest.update((value as u64).to_be_bytes());
    }
    Ok(HdfsOpenResourceProfile {
        bootstrap: runtime.bootstrap,
        metadata_profile_digest: format.metadata_digest,
        execution_profile_digest: digest.finalize().into(),
        planning_bytes: format.planning_bytes,
        working_bytes: format.working_bytes,
        quarantine_bytes: format.quarantine_bytes,
        control_bytes,
        control_ipc_bytes: runtime.control_ipc_bytes,
        output_ipc_bytes: runtime.output_ipc_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_format_source_profile_is_pure_finite_and_keeps_domains_distinct() {
        let one = parquet_hdfs_format_source_requirements().unwrap();
        let two = parquet_hdfs_format_source_requirements().unwrap();
        assert_eq!(one, two);
        assert_ne!(one.metadata_digest, [0; 32]);
        assert_eq!(
            (one.planning_bytes, one.working_bytes, one.quarantine_bytes),
            (16 * 1024 * 1024, 8 * 1024 * 1024, 4 * 1024 * 1024)
        );
        assert!(one.control_bytes > 0);
        assert!(
            one.planning_bytes + one.working_bytes + one.quarantine_bytes + one.control_bytes
                < EXISTING_WORKER_BYTES
        );
        let source = parquet_hdfs_actual_source_layouts().unwrap();
        assert_eq!(source.ranges.two_slots.size() % 2, 0);
        assert!(source.session.session_arc.size() > source.session_working[0].size());
        assert!(
            source.capture.captured_subject_arc.size()
                > source.capture.captured_subject_working.size()
        );
    }
}
