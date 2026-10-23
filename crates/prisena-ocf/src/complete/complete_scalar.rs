//! Private first successful complete proof: FlatDirectScalarsV1 ONLY.
//! No manifest/list profile, format/source authority, official parser or free
//! future materialization is implied. Token/error must outlive emitted aliases.
use super::admission::{Cause, Control, Error, OwnedCheck, capture_stage};
use super::flat_costs::{self, BATCH, Costs, ROWS};
use super::flat_family::{FamilyId, validate};
use crate::{OcfOpenBudget, OcfReadBudget};
use arrow_array::RecordBatch;
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    pub family: FamilyId,
    pub batch_rows: usize,
    pub max_rows: usize,
    pub value_layout_bytes: usize,
    pub null_codec_only: bool,
    pub max_source_bytes: usize,
    pub max_value_bytes: usize,
    pub max_decode_values_per_block: usize,
    pub max_batch_accounted_bytes: usize,
}
pub(crate) struct CompleteScalarOcf<P, O> {
    pub profile: Profile,
    scan: super::record_scan::Completed<P, O>,
    pub costs: Costs,
}
type ScalarResult<C, O> = Result<
    CompleteScalarOcf<<C as Control>::Permit, O>,
    Error<<C as Control>::Error, <C as Control>::Permit>,
>;
// FnMut is synchronous. Visitor-owned new copies require their own SAME-ledger
// permits; aliases of module-emitted Arrow data are covered by this row permit
// for ALL batches, not only the current batch. Caller keeps token/error alive
// until EVERY such alias is dropped. No Session or global owner retains it.
pub(crate) fn complete<C: Control, O, V>(
    source: Arc<[u8]>,
    source_owner: O,
    open: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    visitor: V,
) -> ScalarResult<C, O>
where
    V: FnMut(&RecordBatch, &mut C) -> Result<(), Cause<C::Error>>,
{
    let mut captured = capture_stage(source, source_owner, open, control, Arc::clone(&owned))?;
    let family = match validate(captured.inspection(), || {
        super::admission::checkpoint(control, &owned)
    }) {
        Ok(f) => f,
        Err(e) => return Err(captured.fail(e)),
    };
    let costs = match flat_costs::calculate::<C::Error>(captured.inspection(), &family) {
        Ok(c) => c,
        Err(_) => {
            return Err(captured.fail(Cause::Unsupported(
                "flat constructor layout overflow/cohort",
            )));
        }
    };
    if let Err(cause) = super::admission::checkpoint(control, &owned) {
        return Err(captured.fail(cause));
    }
    match control.reserve_working(costs.total as u64) {
        Ok(p) => captured.guards.row = Some(p),
        Err(e) => return Err(captured.fail(Cause::Resource(e))),
    };
    let budget = OcfReadBudget {
        max_source_bytes: 1024 * 1024,
        max_stored_block_bytes: 1024 * 1024,
        max_decoded_block_bytes: 1024 * 1024,
        max_records_per_block: ROWS,
        max_collection_items: 0,
        max_value_bytes: 64 * 1024,
        max_decode_values: 262144,
        max_batch_bytes: 2 * 1024 * 1024,
        max_expanded_schema_bytes: 32 * 1024,
        max_rows: ROWS,
        batch_size: BATCH,
    };
    let scan = super::record_scan::all(captured, family.len, budget, control, owned, visitor)?;
    Ok(CompleteScalarOcf {
        profile: Profile {
            family: family.family,
            batch_rows: BATCH,
            max_rows: ROWS,
            value_layout_bytes: std::mem::size_of::<serde_json::Value>(),
            null_codec_only: true,
            max_source_bytes: 1024 * 1024,
            max_value_bytes: 64 * 1024,
            max_decode_values_per_block: 262144,
            max_batch_accounted_bytes: 2 * 1024 * 1024,
        },
        scan,
        costs,
    })
}

impl<P, O> CompleteScalarOcf<P, O> {
    pub(crate) fn observation(&self) -> super::record_scan::Observation {
        self.scan.observation()
    }
    pub(crate) fn inspection(&self) -> &crate::OcfInspection {
        self.scan.inspection()
    }
    pub(crate) fn matches_source(&self, source: &Arc<[u8]>) -> bool {
        self.scan.matches_source(source)
    }
}

#[cfg(test)]
pub(crate) use super::record_scan::instrumentation;
