//! Prior-paid additions to the existing retained Document, and allocation-free
//! transfer of its already paid encoded Vec into the actual Open receiver.
use super::row_source::RowSources;
use prisena_capture::{CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_delta::DeltaInspection;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterPayload, JobExecutionContext, OpenResultPermit, PayloadMemoryError,
};
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, DocumentOverviewV1, DocumentQueryTableV1,
    InspectionDocumentV1, KeyValueRow, LinkTarget, OperationRef, Value,
};
use std::{alloc::Layout, mem::size_of, sync::Arc};

const ROWS_TITLE: &str = "Logical table rows";
const PREVIEW_DATA: &str = "Preview data";
const PREVIEW_ICON: &str = "preview";
/// The rows refusal is a fact of the table, so it draws the table's mark.
const TABLE_ICON: &str = "deltaTable";
const PREVIEW_FUNCTION: &str = "delta.preview";
const REFUSED: &str = "Outside the finite row profile: ";
fn failure() -> AdapterFailure {
    super::budget_failure(
        "document-rows",
        "Delta row Document storage exceeds its original Open admission.",
    )
}
fn sum(values: impl IntoIterator<Item = usize>) -> Result<u64, AdapterFailure> {
    values
        .into_iter()
        .try_fold(0usize, usize::checked_add)
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(failure)
}
/// New columns and metadata tables, the overview's subsequent clone, actual
/// blocks and actions reallocation, the Rows block and its Preview data read,
/// or the refused rows' reason, each have named storage. Original metadata
/// Document requests keep their existing original Open bill.
pub(super) fn install(
    inspection: &DeltaInspection,
    rows: &RowSources,
    overview: &mut DocumentOverviewV1,
    document: &mut InspectionDocumentV1,
    runtime: &CaptureRuntime,
    row_live: bool,
) -> Result<CaptureReservation, AdapterFailure> {
    let admitted = row_live && rows.admitted();
    let first = document.pages.first().ok_or_else(failure)?;
    let columns = if admitted {
        inspection
            .metadata
            .schema
            .nodes
            .len()
            .checked_sub(1)
            .ok_or_else(failure)?
    } else {
        0
    };
    let names = if admitted {
        inspection
            .metadata
            .schema
            .nodes
            .iter()
            .skip(1)
            .try_fold(0usize, |n, node| n.checked_add(node.name.len()))
            .ok_or_else(failure)?
    } else {
        0
    };
    let warning = rows.refusal();
    // Admitted rows add the landing page's Rows block and its Preview data
    // read; refused rows add their reason to the Properties Tool. Either is
    // one new block.
    let refused = if admitted { None } else { warning };
    let new_blocks =
        if (admitted || refused.is_some()) && first.blocks.len() == first.blocks.capacity() {
            first
                .blocks
                .len()
                .checked_add(1)
                .and_then(|n| n.checked_mul(size_of::<Block>()))
                .ok_or_else(failure)?
        } else {
            0
        };
    let footer_member = match rows {
        RowSources::Bound(bound) if admitted => bound.adds.first().map(|add| add.active_index),
        _ => None,
    };
    let footer_navigation = if footer_member.is_some() {
        crate::checked_rows::footer_inspection::navigation_bytes(
            &overview.source_revision,
            &first.actions,
            first.actions.capacity(),
        )?
    } else {
        0
    };
    let new_actions = usize::from(admitted) + usize::from(footer_member.is_some());
    let actions_vec = if first.actions.len() + new_actions > first.actions.capacity() {
        (first.actions.len() + new_actions)
            .checked_mul(size_of::<Value>())
            .ok_or_else(failure)?
    } else {
        0
    };
    let refusal_block = refused.map_or(0, |reason| {
        "Rows".len()
            + size_of::<KeyValueRow>()
            + "Preview".len()
            + REFUSED.len()
            + reason.len()
            + TABLE_ICON.len()
    });
    let warning_vec =
        if warning.is_some() && overview.warnings.len() == overview.warnings.capacity() {
            overview
                .warnings
                .len()
                .checked_add(1)
                .and_then(|n| n.checked_mul(size_of::<String>()))
                .ok_or_else(failure)?
        } else {
            0
        };
    let columns_bytes = columns
        .checked_mul(size_of::<String>())
        .and_then(|n| n.checked_add(names))
        .and_then(|n| n.checked_mul(2))
        .ok_or_else(failure)?;
    // The metadata tables a row-admitted Query registers (ADR-0234), named as
    // completion offers them, in the overview and its clone.
    let tables_bytes = if admitted {
        crate::metadata_tables::describe_all_bytes()
            .and_then(|n| {
                n.checked_add(
                    crate::metadata_tables::TABLE_COUNT * size_of::<DocumentQueryTableV1>(),
                )
            })
            .and_then(|n| n.checked_mul(2))
            .ok_or_else(failure)?
    } else {
        0
    };
    let warning_clones = warning.map_or(Ok(0), |reason| {
        reason.len().checked_mul(2).ok_or_else(failure)
    })?;
    let bytes = sum([
        columns_bytes,
        tables_bytes,
        footer_navigation,
        new_blocks,
        warning_vec,
        warning_clones,
        if warning.is_some() {
            overview
                .warnings
                .len()
                .checked_add(1)
                .and_then(|n| n.checked_mul(size_of::<String>()))
                .ok_or_else(failure)?
        } else {
            0
        },
        actions_vec,
        refusal_block,
        if admitted {
            ROWS_TITLE.len()
                + PREVIEW_DATA.len()
                + 2 * PREVIEW_FUNCTION.len()
                + 2 * PREVIEW_ICON.len()
        } else {
            0
        },
    ])?;
    let payment = runtime
        .reserve(ResourceDelta::default().working_bytes(bytes))
        .map_err(super::capture_failure)?;
    if let Some(reason) = warning {
        overview
            .warnings
            .try_reserve_exact(1)
            .map_err(|_| failure())?;
        overview.warnings.push(reason.to_owned());
    }
    if admitted {
        overview
            .query_columns
            .try_reserve_exact(columns)
            .map_err(|_| failure())?;
        for node in inspection.metadata.schema.nodes.iter().skip(1) {
            overview.query_columns.push(node.name.clone());
        }
        overview
            .query_tables
            .try_reserve_exact(crate::metadata_tables::TABLE_COUNT)
            .map_err(|_| failure())?;
        overview
            .query_tables
            .extend(crate::metadata_tables::describe_all());
        let first = document.pages.first_mut().ok_or_else(failure)?;
        first.blocks.try_reserve_exact(1).map_err(|_| failure())?;
        first
            .actions
            .try_reserve_exact(new_actions)
            .map_err(|_| failure())?;
        // The landing page's first read, as Parquet's is.
        first.actions.insert(
            0,
            Value::icon_link(
                PREVIEW_DATA,
                LinkTarget::rows(OperationRef::new(PREVIEW_FUNCTION)),
                PREVIEW_ICON,
            ),
        );
        first.blocks.push(Block::Rows {
            title: Some(ROWS_TITLE.to_owned()),
            operation: OperationRef::new(PREVIEW_FUNCTION),
            columns_hint: None,
            tool: None,
            icon: Some(PREVIEW_ICON.to_owned()),
            tone: None,
            provenance: None,
        });
    } else if let Some(reason) = refused {
        let first = document.pages.first_mut().ok_or_else(failure)?;
        first.blocks.try_reserve_exact(1).map_err(|_| failure())?;
        first.blocks.push(Block::KeyValues {
            title: Some("Rows".to_owned()),
            rows: vec![KeyValueRow::new(
                "Preview",
                Value::absent(format!("{REFUSED}{reason}")),
            )],
            layout: None,
            tool: Some(BlockTool::Properties),
            icon: Some(TABLE_ICON.to_owned()),
            tone: None,
            provenance: Some(BlockProvenance::DecoderNative),
        });
    }
    if let Some(active) = footer_member {
        let first = document.pages.first_mut().ok_or_else(failure)?;
        first.actions.try_reserve_exact(1).map_err(|_| failure())?;
        first
            .actions
            .push(crate::checked_rows::footer_inspection::navigation(
                u32::try_from(active).map_err(|_| failure())?,
                &overview.source_revision,
            )?);
    }
    Ok(payment)
}
struct OpenPayload {
    // Vec storage drops before the original pure receiver permit.
    bytes: Vec<u8>,
    _permit: OpenResultPermit,
}
impl AsRef<[u8]> for OpenPayload {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
/// Original Open W already paid for this Vec before construction. Reserve its
/// receiver capacity and actual new Arc control BEFORE allocation/move; only
/// afterwards may that original working payment drain at publication. No copy,
/// first-payment-after-allocation, capture seal reuse or source alias occurs.
pub(super) fn receiver_failure(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        _ => failure(),
    }
}
pub(super) fn receive(
    bytes: Vec<u8>,
    context: &JobExecutionContext,
) -> Result<AdapterPayload, AdapterFailure> {
    let receiver = context
        .open_result_receiver()
        .ok_or_else(|| AdapterFailure::new("openResultReceiverRequired", "delta-document"))?;
    let owner = Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(Layout::new::<OpenPayload>())
        .map_err(|_| failure())?
        .0
        .pad_to_align()
        .size();
    let amount = sum([bytes.capacity(), owner])?;
    let permit = receiver.reserve(amount).map_err(receiver_failure)?;
    receiver
        .validate_permit(&permit)
        .map_err(receiver_failure)?;
    receiver.checkpoint().map_err(receiver_failure)?;
    Ok(AdapterPayload::from_shared_owner(Arc::new(OpenPayload {
        bytes,
        _permit: permit,
    })))
}
