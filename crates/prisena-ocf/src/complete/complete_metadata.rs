//! Neutral nested complete OCF proof; domain Header/row semantics are supplied
//! by a caller. This module knows no Iceberg schema names, IDs or normalization.
use super::admission::{Cause, Control, Error, OwnedCheck, capture_stage};
use super::metadata_costs::{self, BATCH, BATCH_BYTES, Costs};
use super::metadata_family::{FamilyId, validate};
use crate::{OcfInspection, OcfOpenBudget, OcfReadBudget};
use arrow_array::RecordBatch;
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressionProfile {
    NullOnly,
    #[cfg(feature = "complete-native-deflate")]
    NativeZlibRsDeflateV1 {
        blocks: usize,
        total_decoded: usize,
        max_decoded: usize,
        calls: usize,
    },
}
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub compression: CompressionProfile,
    pub family: FamilyId,
    pub batch_rows: usize,
    pub max_source_bytes: usize,
    pub max_records: usize,
    pub max_collection_items_per_block: usize,
    pub max_values_per_block: usize,
    pub max_batch_bytes: usize,
    pub max_value_bytes: usize,
    pub expanded_nodes: usize,
    pub expanded_attributes: usize,
    pub value_layout_bytes: usize,
}
pub(crate) struct CompleteMetadataOcf<P, O> {
    pub profile: Profile,
    pub costs: Costs,
    scan: super::record_scan::Completed<P, O>,
}
impl<P, O> CompleteMetadataOcf<P, O> {
    pub(crate) fn observation(&self) -> super::record_scan::Observation {
        self.scan.observation()
    }
    pub(crate) fn inspection(&self) -> &OcfInspection {
        self.scan.inspection()
    }
    pub(crate) fn matches_source(&self, source: &Arc<[u8]>) -> bool {
        self.scan.matches_source(source)
    }
}
type MetadataResult<C, O> = Result<
    CompleteMetadataOcf<<C as Control>::Permit, O>,
    Error<<C as Control>::Error, <C as Control>::Permit>,
>;
struct Callbacks<H, V> {
    header: H,
    visitor: V,
}
// Policy/visitor code creates no free allowance: caller-owned copies, parsed
// domain structures and errors require covering owners in THIS SAME ledger.
// All aliases of module-emitted Arrow buffers require this token/error alive.
// A later official materializer over the SAME bytes requires fresh admission;
// this proof creates no future-Job source or reparse permission.
pub(crate) fn complete<C: Control, O, H, V>(
    source: Arc<[u8]>,
    owner: O,
    open: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    header: H,
    visitor: V,
) -> MetadataResult<C, O>
where
    H: FnMut(&OcfInspection, &mut C) -> Result<(), Cause<C::Error>>,
    V: FnMut(&RecordBatch, &mut C) -> Result<(), Cause<C::Error>>,
{
    complete_inner(
        source,
        owner,
        open,
        control,
        owned,
        Callbacks { header, visitor },
        false,
    )
}
#[cfg(feature = "complete-native-deflate")]
pub(crate) fn complete_native<C: Control, O, H, V>(
    source: Arc<[u8]>,
    owner: O,
    open: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    header: H,
    visitor: V,
) -> MetadataResult<C, O>
where
    H: FnMut(&OcfInspection, &mut C) -> Result<(), Cause<C::Error>>,
    V: FnMut(&RecordBatch, &mut C) -> Result<(), Cause<C::Error>>,
{
    complete_inner(
        source,
        owner,
        open,
        control,
        owned,
        Callbacks { header, visitor },
        true,
    )
}
fn complete_inner<C: Control, O, H, V>(
    source: Arc<[u8]>,
    owner: O,
    open: &OcfOpenBudget,
    control: &mut C,
    owned: OwnedCheck<C::Error>,
    callbacks: Callbacks<H, V>,
    native: bool,
) -> MetadataResult<C, O>
where
    H: FnMut(&OcfInspection, &mut C) -> Result<(), Cause<C::Error>>,
    V: FnMut(&RecordBatch, &mut C) -> Result<(), Cause<C::Error>>,
{
    let Callbacks {
        mut header,
        visitor,
    } = callbacks;
    #[cfg(not(feature = "complete-native-deflate"))]
    if native {
        return capture_stage(source, owner, open, control, owned).map_or_else(Err, |c| {
            Err(c.fail(Cause::Unsupported("native codec cohort unavailable")))
        });
    }
    #[cfg(feature = "complete-native-deflate")]
    let mut capture = if native {
        super::admission::capture_native_stage(source, owner, open, control, Arc::clone(&owned))?
    } else {
        capture_stage(source, owner, open, control, Arc::clone(&owned))?
    };
    #[cfg(not(feature = "complete-native-deflate"))]
    let mut capture = capture_stage(source, owner, open, control, Arc::clone(&owned))?;
    #[cfg(feature = "complete-native-deflate")]
    let compression = match capture.codec_receipt {
        Some(r) => CompressionProfile::NativeZlibRsDeflateV1 {
            blocks: r.blocks,
            total_decoded: r.total_decoded,
            max_decoded: r.max_decoded,
            calls: r.calls,
        },
        None => CompressionProfile::NullOnly,
    };
    #[cfg(not(feature = "complete-native-deflate"))]
    let compression = CompressionProfile::NullOnly;
    let family = match validate(capture.inspection(), || {
        super::admission::checkpoint(control, &owned)
    }) {
        Ok(f) => f,
        Err(e) => return Err(capture.fail(e)),
    };
    // Capture scratch also paid validate's sequential second Value tree.
    // On success both parses, name maps, sets and traversal scratch have dropped;
    // the returned inspection graph has its separate resident payment. Retire
    // only this original temporary permit before caller/reader constructors.
    drop(capture.guards.schema_temporary.take());
    if let Err(e) = header(capture.inspection(), control) {
        return Err(capture.fail(e));
    }
    let costs = match metadata_costs::calculate::<C::Error>(capture.inspection(), &family) {
        Ok(c) => c,
        Err(_) => {
            return Err(capture.fail(Cause::Unsupported(
                "metadata constructor layout/cohort overflow",
            )));
        }
    };
    if let Err(cause) = super::admission::checkpoint(control, &owned) {
        return Err(capture.fail(cause));
    }
    match control.reserve_working(costs.total as u64) {
        Ok(p) => capture.guards.row = Some(p),
        Err(e) => return Err(capture.fail(Cause::Resource(e))),
    }
    let read = OcfReadBudget {
        max_source_bytes: 1024 * 1024,
        max_stored_block_bytes: 1024 * 1024,
        max_decoded_block_bytes: 1024 * 1024,
        max_records_per_block: 4096,
        max_collection_items: 65536,
        max_value_bytes: 64 * 1024,
        max_decode_values: 2_000_000,
        max_batch_bytes: BATCH_BYTES,
        max_expanded_schema_bytes: 64 * 1024,
        max_rows: 4096,
        batch_size: BATCH,
    };
    let scan = super::record_scan::all(capture, family.root_fields, read, control, owned, visitor)?;
    Ok(CompleteMetadataOcf {
        profile: Profile {
            compression,
            family: family.family,
            batch_rows: BATCH,
            max_source_bytes: 1024 * 1024,
            max_records: 4096,
            max_collection_items_per_block: 65536,
            max_values_per_block: 2_000_000,
            max_batch_bytes: BATCH_BYTES,
            max_value_bytes: 64 * 1024,
            expanded_nodes: family.expanded_nodes,
            expanded_attributes: family.expanded_attributes,
            value_layout_bytes: std::mem::size_of::<serde_json::Value>(),
        },
        costs,
        scan,
    })
}
