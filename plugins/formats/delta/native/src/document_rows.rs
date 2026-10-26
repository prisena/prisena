//! Prior-paid additions to the existing retained Document, and allocation-free
//! transfer of its already paid encoded Vec into the actual Open receiver.
use super::row_source::RowSources;
use prisena_capture::{CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_delta::DeltaInspection;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterPayload, JobExecutionContext, OpenResultPermit, PayloadMemoryError,
};
use prisena_model::document::{
    Block, BlockTool, DocumentOverviewV1, InspectionDocumentV1, OperationRef,
};
use std::{alloc::Layout, mem::size_of, sync::Arc};

const ROW_COVERAGE: &str = "Open captured the bounded metadata recipe and holds the eligible active data and DV descriptors. Preview and read-only SQL decode rows only when requested and revalidate this same source. No snapshot row total is inferred from metadata. Historical CDF rows are unavailable in this local plugin. Table-member Page detail, Bytes and physical Preview are unavailable; this does not remove captured log/checkpoint byte windows or logical table Preview and SQL. The held-file footer action reads declarations only from already held active Add members.";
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
/// New columns, the overview's subsequent clone, actual blocks reallocation,
/// replacement coverage String and Rows-owned literals each have named storage.
/// Original metadata Document requests keep their existing original Open bill.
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
    let new_blocks = if admitted && first.blocks.len() == first.blocks.capacity() {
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
    let warning = rows.refusal();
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
    let warning_clones = warning.map_or(Ok(0), |reason| {
        reason.len().checked_mul(2).ok_or_else(failure)
    })?;
    let bytes = sum([
        columns_bytes,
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
        if admitted {
            ROW_COVERAGE.len() + "First rows".len() + "delta.preview".len() + "preview".len()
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
        let first = document.pages.first_mut().ok_or_else(failure)?;
        first.blocks.try_reserve_exact(1).map_err(|_| failure())?;
        for block in &mut first.blocks {
            if let Block::Warnings { items, scope, .. } = block {
                if scope.as_deref() == Some("Replay coverage") {
                    // Existing single-element Vec remains; only this actual
                    // replacement String is newly paid, not a guessed delta.
                    if items.len() != 1 {
                        return Err(failure());
                    }
                    items[0] = ROW_COVERAGE.to_owned();
                }
            }
        }
        first.blocks.push(Block::Rows {
            title: Some("First rows".to_owned()),
            operation: OperationRef::new("delta.preview"),
            columns_hint: None,
            tool: Some(BlockTool::Preview),
            icon: Some("preview".to_owned()),
            tone: None,
            provenance: None,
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
