//! Closed native source composition; no RSS/whole-engine or row-authority claim.
//!
//! The ONE original W ledger enforces the sum below.64MiB helper +8MiB alias
//! are contributions to that combined ceiling, not separately enforced global
//! subledgers. Each real constructor/attachment can refuse before allocation.
use super::query::QueryLimits;
use crate::{HudiSession, cow_capture::CowScope};
use prisena_parquet_admission::physical::{PhysicalLimits, RangeLimits};
use prisena_plugin_sdk::local_table::query_reads::{
    QueryReadLimits, QueryTableReads, TableReadError,
};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease};
use std::alloc::Layout;

fn sum(terms: impl IntoIterator<Item = usize>) -> Result<usize, FundingError> {
    terms.into_iter().try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(FundingError::Arithmetic)
    })
}
fn usize_bytes(n: u64) -> Result<usize, FundingError> {
    usize::try_from(n).map_err(|_| FundingError::Arithmetic)
}
/// Source-bound upper for SDK table_read_activity::execution_error's exact
/// two-field Box<FundedActivityError>{TableReadError,PlanningLease}. Public
/// Layouts, both possible field orders, padding included; no private constant.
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
fn io(selected: usize) -> Result<QueryReadLimits, FundingError> {
    if selected == 0 || selected > crate::cow_capture::MAX_SELECTED {
        return Err(FundingError::Capacity);
    }
    let n = u64::try_from(selected).map_err(|_| FundingError::Arithmetic)?;
    let footer = u64::try_from(PhysicalLimits::hudi_v6_cow().footer.max_input_bytes)
        .map_err(|_| FundingError::Arithmetic)?;
    let planning = n
        .checked_mul(footer.checked_add(12).ok_or(FundingError::Arithmetic)?)
        .ok_or(FundingError::Arithmetic)?;
    let scan = n
        .checked_mul(RangeLimits::bounded_columns().max_requested_bytes)
        .ok_or(FundingError::Arithmetic)?;
    // One planning window plus two full scan windows permit an ordinary
    // two-sided self-join. Every execution spends these SAME cumulative limits;
    // additional scans may refuse and never receive a fresh allowance.
    let scans = scan.checked_mul(2).ok_or(FundingError::Arithmetic)?;
    Ok(QueryReadLimits {
        metadata_bytes: planning.checked_mul(3).ok_or(FundingError::Arithmetic)?,
        data_bytes: scans,
        total_bytes: planning
            .checked_add(scans)
            .ok_or(FundingError::Arithmetic)?,
    })
}
/// Pure policy construction over the actual captured recipe/Revision. Caller
/// must not publish its table until real logical-schema admission succeeds.
pub(super) fn for_session(session: &HudiSession) -> Result<QueryLimits, FundingError> {
    let CowScope::Frozen(recipe) = &session.cow else {
        return Err(FundingError::Capacity);
    };
    compose(recipe.selected_members.len(), session.source_revision.len())
}
fn compose(selected: usize, revision_bytes: usize) -> Result<QueryLimits, FundingError> {
    let reads = io(selected)?;
    let helper = usize_bytes(PhysicalLimits::hudi_v6_cow().max_working_bytes)?;
    let alias = super::value_alias::Limits::default().requested_bytes;
    let range = RangeLimits::bounded_columns();
    let request = QueryTableReads::read_storage_bytes(range.max_request_bytes)
        .map_err(|_| FundingError::ControlStorage)?;
    if request
        > range
            .max_request_bytes
            .checked_add(4096)
            .ok_or(FundingError::Arithmetic)?
    {
        return Err(FundingError::ControlStorage);
    }
    // A public zero-length read quote conservatively includes one original
    // source failure plus an unused buffer-owner term. It is NOT an exact
    // private failure Layout, and error clones keep the same original grant.
    let cached_failure =
        QueryTableReads::read_storage_bytes(0).map_err(|_| FundingError::ControlStorage)?;
    let verification =
        QueryTableReads::verification_error_bytes().map_err(|_| FundingError::ControlStorage)?;
    // Same pure input constructor used by actual Open, never a duplicated or
    // broadened Required-listing policy. Required verifications are serialized.
    let listing =
        QueryTableReads::verification_listing_bytes(crate::table_input_limits().directory)
            .map_err(|_| FundingError::ControlStorage)?;
    let planning_bytes = sum([
        super::query::planning_control_quote(revision_bytes)?,
        helper,
        helper,
        request,
        cached_failure,
        verification,
        listing,
        activity_error_upper()?,
        super::logical_schema::planning_bytes().ok_or(FundingError::Arithmetic)?,
    ])?;
    let working_bytes = sum([
        super::scan::working_control_quote()?,
        helper,
        alias,
        request,
        cached_failure,
    ])?;
    Ok(QueryLimits {
        planning_bytes,
        working_bytes,
        reads,
    })
}

/// Finite composition of component calls, not a new source-wide work counter.
/// Successful fresh preparations consume at least12 metadata bytes, so the
/// shared delivered-byte ceiling bounds their count; failing operations and
/// engine rescans additionally obey the actual central Query cancellation/time
/// limit. Per-file64Mi and per-batch bridge caps remain COMPONENT policies.
#[cfg(test)]
#[derive(Debug)]
pub(super) struct Composition {
    pub fresh_member_preparations: u128,
    pub nonempty_batches: u128,
    pub helper_units: u128,
    pub bridge_units: u128,
}
#[cfg(test)]
pub(super) fn composition(limits: &QueryLimits) -> Result<Composition, FundingError> {
    let preparations = u128::from(limits.reads.metadata_bytes / 12);
    let physical = PhysicalLimits::hudi_v6_cow();
    // A nonempty batch has at least one decoded row, even for task batchSize1.
    let batches = preparations
        .checked_mul(u128::from(physical.footer.max_rows))
        .ok_or(FundingError::Arithmetic)?;
    // Prepare + owned schema in planning; prepare + reader in execution. Four
    // full component work windows per preparation is a deliberate upper, not
    // an assertion that one shared64Mi counter spans these independent calls.
    let helper_units = preparations
        .checked_mul(4)
        .and_then(|n| n.checked_mul(physical.max_work_steps as u128))
        .ok_or(FundingError::Arithmetic)?;
    // Actual scan preflight plus attach's own repeated finite bridge preflight.
    let bridge_units = batches
        .checked_mul(2)
        .and_then(|n| n.checked_mul(super::value_alias::Limits::default().work as u128))
        .ok_or(FundingError::Arithmetic)?;
    Ok(Composition {
        fresh_member_preparations: preparations,
        nonempty_batches: batches,
        helper_units,
        bridge_units,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classified_windows_are_finite_shared_and_reject_empty_or_excess_recipes() {
        assert!(io(0).is_err());
        assert!(io(crate::cow_capture::MAX_SELECTED + 1).is_err());
        let limits = compose(crate::cow_capture::MAX_SELECTED, 86).unwrap();
        let footer = PhysicalLimits::hudi_v6_cow().footer.max_input_bytes as u64;
        let planning = crate::cow_capture::MAX_SELECTED as u64 * (footer + 12);
        assert_eq!(limits.reads.metadata_bytes, 3 * planning);
        assert_eq!(
            limits.reads.data_bytes,
            2 * crate::cow_capture::MAX_SELECTED as u64
                * RangeLimits::bounded_columns().max_requested_bytes,
        );
        assert_eq!(limits.reads.total_bytes, planning + limits.reads.data_bytes);
        let terms = composition(&limits).unwrap();
        assert!(
            terms.fresh_member_preparations > 0
                && terms.nonempty_batches >= terms.fresh_member_preparations
        );
        assert!(terms.helper_units > 0 && terms.bridge_units > 0);
    }
    #[test]
    fn activity_error_bound_uses_public_field_layouts_in_either_order() {
        assert!(
            activity_error_upper().unwrap()
                >= std::mem::size_of::<(TableReadError, PlanningLease)>()
        );
        assert!(
            activity_error_upper().unwrap()
                >= std::mem::size_of::<(PlanningLease, TableReadError)>()
        );
    }
}
