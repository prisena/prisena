//! Original-P contribution only. Final W bytes/read allowances come from the
//! real MOR producer quote; never copy the COW decoder/alias total or guess an
//! engine/Tokio layout. The actual Task pool admits P+sum(live W) together.
use super::{mor_plan, ranges::ReadError};
use crate::HudiSession;
use prisena_hudi::{log_framing::ranges, mor_parquet_declarations};
use prisena_parquet_admission::physical::PhysicalLimits;
use prisena_plugin_sdk::{
    local_table::query_reads::{QueryTableReads, TableReadError},
    query_funding::{FundingError, PlanningLease},
};
use std::alloc::Layout;
#[derive(Clone, Copy, Debug)]
pub(super) struct Planning {
    pub bytes: usize,
    pub metadata_reads: u64,
}
fn sum(a: usize, b: usize) -> Result<usize, FundingError> {
    a.checked_add(b).ok_or(FundingError::Arithmetic)
}
fn activity_error_upper() -> Result<usize, FundingError> {
    let a = Layout::new::<TableReadError>()
        .extend(Layout::new::<PlanningLease>())
        .map_err(|_| FundingError::ControlStorage)?
        .0
        .pad_to_align()
        .size();
    let b = Layout::new::<PlanningLease>()
        .extend(Layout::new::<TableReadError>())
        .map_err(|_| FundingError::ControlStorage)?
        .0
        .pad_to_align()
        .size();
    Ok(a.max(b))
}
/// `native_control_bytes` must be the caller's ACTUAL common factory/future/
/// Guard/ReadState quote, derived from real function items/public Layouts. This
/// private numeric composition creates no account/source/Task or permission.
pub(super) fn planning(
    session: &HudiSession,
    native_control_bytes: usize,
) -> Result<Planning, FundingError> {
    let candidate = session.mor.as_ref().ok_or(FundingError::Capacity)?;
    let groups = candidate.origins.len();
    if groups == 0 || groups > mor_parquet_declarations::MAX_SLICES {
        return Err(FundingError::Capacity);
    }
    let mut bytes = native_control_bytes;
    bytes = sum(
        bytes,
        mor_plan::slots_quote(candidate).ok_or(FundingError::Capacity)?,
    )?;
    bytes = sum(
        bytes,
        mor_plan::transient_quote(candidate, session.timeline.entries.len())
            .ok_or(FundingError::Capacity)?,
    )?;
    let limits = ranges::Limits::default();
    let mut logs = 0usize;
    let mut log_extents = 0usize;
    for held in &candidate.held {
        if held.kind != prisena_hudi::commit::mor::WrittenMemberKind::Log {
            continue;
        }
        logs += 1;
        let extent = usize::try_from(held.observed.length).map_err(|_| FundingError::Arithmetic)?;
        log_extents = sum(log_extents, extent)?;
        let quote = ranges::storage_quote(extent, &limits).map_err(|_| FundingError::Capacity)?;
        bytes = sum(bytes, quote.peak_requested_bytes)?;
    }
    if logs > ranges::MAX_FILES || log_extents > ranges::MAX_TOTAL_EXTENT {
        return Err(FundingError::Capacity);
    }
    let helper = usize::try_from(PhysicalLimits::hudi_v6_cow().max_working_bytes)
        .map_err(|_| FundingError::Arithmetic)?;
    // First real schema value may coexist with a fresh base/log preparation and
    // its schema. These are conservative finite helper components, not RSS.
    bytes = sum(
        bytes,
        helper.checked_mul(2).ok_or(FundingError::Arithmetic)?,
    )?;
    bytes = sum(
        bytes,
        super::logical_schema::planning_bytes().ok_or(FundingError::Arithmetic)?,
    )?;
    let commit = prisena_hudi::commit::mor::storage_quote::<ReadError>(
        crate::timeline_capture::MAX_PAYLOAD_BYTES,
        &mor_plan::declaration_limits(),
    )
    .map_err(|_| FundingError::Capacity)?;
    bytes = sum(bytes, commit.peak_requested_bytes)?;
    for contribution in [
        QueryTableReads::read_storage_bytes(64 * 1024).map_err(|_| FundingError::ControlStorage)?,
        QueryTableReads::read_storage_bytes(0).map_err(|_| FundingError::ControlStorage)?,
        QueryTableReads::verification_error_bytes().map_err(|_| FundingError::ControlStorage)?,
        QueryTableReads::verification_listing_bytes(crate::table_input_limits().directory)
            .map_err(|_| FundingError::ControlStorage)?,
        activity_error_upper()?,
    ] {
        bytes = sum(bytes, contribution)?;
    }
    let footer = PhysicalLimits::hudi_v6_cow().footer.max_input_bytes as u64;
    // P reads only all actual base footers and at most one embedded Parquet per
    // captured group. Delete bodies remain unread; all log range reads share ONE
    // Usage and its conservative requested-byte cap (not claimed actual delivery).
    let footers = u64::try_from(groups)
        .map_err(|_| FundingError::Arithmetic)?
        .checked_mul(2)
        .and_then(|n| n.checked_mul(footer.checked_add(12)?))
        .ok_or(FundingError::Arithmetic)?;
    let metadata_reads = footers
        .checked_add(ranges::MAX_METADATA_BYTES as u64)
        .ok_or(FundingError::Arithmetic)?;
    Ok(Planning {
        bytes,
        metadata_reads,
    })
}
