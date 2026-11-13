//! Original-funded SAME-footer59.3 metadata construction.
//! Source/pin/feature/caller qualification remains a native admission duty;
//! these prices are requested source uppers, not measured success/RSS bounds.
use super::{CaptureAllocations, CaptureFundingError, ParquetCaptureFunding, Result};
use super::{
    inspection_limits::inspection_limits, metadata_layouts::metadata_layouts,
    schema_layouts::schema_layouts,
};
use crate::ParquetOpenBudget;
use datafusion::parquet::file::metadata::{ParquetMetaData, ParquetMetaDataReader};
use prisena_parquet_admission::{
    FooterError, FooterSchemaStats, FooterStats, preflight_footer_inspection,
};
use std::alloc::Layout;
use std::sync::Arc;

// Sum of the exact selected constructor-source prefixes (not a heap peak):
// schema/types49507 + metadata/thrift74910 + metadata/mod60358 + parser11820 +
// parquet_thrift41589 + parquet_macros26084 + basic84472 + errors6923 +
// data_type42451. The source inventory/digest MUST be requalified on upgrade.
// This deliberately covers static literals/derived enum/field labels with a
// full-source upper, not an arbitrary guessed memory allowance.
const FIXED_ERROR_SOURCE_CONTEXT: usize = 398_114;
const MAX_ERROR_FORMAT_FIELDS: usize = 3;

fn error_workspace(
    stats: &FooterStats,
    schema: &FooterSchemaStats,
    page_header_bytes: u64,
) -> std::result::Result<Layout, CaptureFundingError<std::convert::Infallible>> {
    // Selected errors format scalars, schema names or one LogicalType; none
    // prints an arbitrary recursive metadata object. UTF8 Debug escapes at
    // most6bytes/input byte;20 covers a signed64-bit scalar. Include all footer
    // binary text/path/header bytes rather than guessing the active branch.
    let source = stats
        .binary_bytes
        .checked_add(schema.leaf_path_name_bytes)
        .and_then(|n| n.checked_add(usize::try_from(page_header_bytes).ok()?))
        .ok_or(CaptureFundingError::Layout)?;
    let argument = source
        .checked_mul(6)
        .and_then(|n| n.checked_add(20))
        .and_then(|n| n.checked_add(FIXED_ERROR_SOURCE_CONTEXT))
        .ok_or(CaptureFundingError::Layout)?;
    let message = argument
        .checked_mul(MAX_ERROR_FORMAT_FIELDS)
        .and_then(|n| n.checked_add(FIXED_ERROR_SOURCE_CONTEXT))
        .ok_or(CaptureFundingError::Layout)?;
    // fmt::format initially reserves <=2*literal bytes. Selected RawVec growth
    // is geometric; old+new requested backing overlaps <=3*the output upper.
    // decode_metadata directly propagates one ParquetError, not String wrappers.
    // The eager FIXED_LEN_DECIMAL checked_mul.ok_or error also runs under this
    // same workspace even on success. Native maps the error to a fixed code
    // while this original loan is live; no unowned String escapes this module.
    Layout::array::<u8>(message.checked_mul(3).ok_or(CaptureFundingError::Layout)?)
        .map_err(|_| CaptureFundingError::Layout)
}
fn plan_error<E>(error: CaptureFundingError<std::convert::Infallible>) -> CaptureFundingError<E> {
    match error {
        CaptureFundingError::Owner(value) => match value {},
        CaptureFundingError::Layout => CaptureFundingError::Layout,
        CaptureFundingError::Allocation => CaptureFundingError::Allocation,
        CaptureFundingError::Capacity => CaptureFundingError::Capacity,
        CaptureFundingError::Format => CaptureFundingError::Format,
        CaptureFundingError::Invalid(value) => CaptureFundingError::Invalid(value),
        CaptureFundingError::SourceRead => CaptureFundingError::SourceRead,
    }
}
pub(super) fn decode<C: ParquetCaptureFunding>(
    footer: &[u8],
    policy: &ParquetOpenBudget,
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<(Arc<ParquetMetaData>, C::Loan), C> {
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    let limits = inspection_limits(policy).map_err(plan_error)?;
    let (stats, schema, metadata) = preflight_footer_inspection(footer, &limits, || {
        funding.check_live()
    })
    .map_err(|error| match error {
        FooterError::Interrupted(owner) => CaptureFundingError::Owner(owner),
        _ => CaptureFundingError::Invalid("metadata-preflight"),
    })?;
    let schema_plan = schema_layouts(&schema).map_err(plan_error)?;
    let metadata_plan = metadata_layouts(&metadata).map_err(plan_error)?;
    let error = error_workspace(&stats, &schema, policy.page_header_bytes).map_err(plan_error)?;
    let error_loan = funding
        .reserve_working(error)
        .map_err(CaptureFundingError::Owner)?;
    let mut working: [Option<C::Loan>; 4] = std::array::from_fn(|_| None);
    for (slot, layout) in working.iter_mut().zip(schema_plan.working) {
        if layout.size() > 0 {
            *slot = Some(
                funding
                    .reserve_working(layout)
                    .map_err(CaptureFundingError::Owner)?,
            );
        }
    }
    for layout in schema_plan
        .retained
        .into_iter()
        .chain(metadata_plan.retained)
    {
        journal.retained(layout)?;
    }
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    // Exact same immutable footer, fixed default options: inline PES mask,
    // no external schema, no encryption, no PageIndex loader or hidden I/O.
    // On failure the original owned error is destroyed while working is live.
    let metadata = ParquetMetaDataReader::decode_metadata(footer)
        .map_err(|_| CaptureFundingError::Invalid("metadata-constructor"))?;
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    let metadata = Arc::new(metadata); // exact Arc layout already in metadata plan
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    drop(working);
    Ok((metadata, error_loan))
}

pub(super) fn fixed_source_bounds() -> [usize; 2] {
    [FIXED_ERROR_SOURCE_CONTEXT, MAX_ERROR_FORMAT_FIELDS]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn error_control_is_a_source_bound_and_checks_all_arithmetic_before_allocation() {
        let stats = FooterStats {
            binary_bytes: 1_000,
            ..FooterStats::default()
        };
        let schema = FooterSchemaStats {
            leaf_path_name_bytes: 2_000,
            ..FooterSchemaStats::default()
        };
        let value = error_workspace(&stats, &schema, 64 * 1024).unwrap();
        assert!(value.size() > FIXED_ERROR_SOURCE_CONTEXT);
        assert_eq!(value.align(), 1);
        let oversized = FooterStats {
            binary_bytes: usize::MAX,
            ..FooterStats::default()
        };
        assert!(error_workspace(&oversized, &schema, 64 * 1024).is_err());
    }
}
