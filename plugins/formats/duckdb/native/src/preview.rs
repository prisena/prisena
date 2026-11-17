//! A selected stored table's bounded live window. SQL stays private to the
//! leaf; this path creates no Query runtime or replacement Query allowance.
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use datafusion::arrow::record_batch::RecordBatch;
use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
use prisena_duckdb::{OperationControl, ScanAccount, ScanCursor, ScanLimits, ScanValueRetirement};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{Breadcrumb, MAX_ROWS_WINDOW};
use prisena_plugin_sdk::document_support::{RowsWindow, encode_rows_frame_from_iter};
use serde::{Deserialize, Serialize};

use super::{DuckDbSession, capture_failure, document, leaf_failure};

fn row_failure(error: prisena_duckdb::Error) -> AdapterFailure {
    if error.code == prisena_duckdb::ErrorCode::DeadlineExceeded {
        AdapterFailure::new("duckdbDeadlineExceeded", "duckdb-rows")
    } else {
        leaf_failure(error)
    }
}

const DEADLINE_MILLIS: u64 = 30_000;
// The source's managed buffers have their separate exact cumulative account.
// This component covers bounded window/header/IPC construction overlap; opaque
// Arrow and encoder bookkeeping retains the documented framework boundary.
const FRAME_WORKING_BYTES: u64 = 32 * 1024 * 1024;
const NOTES: [&str; 2] = [
    "Stored base-table rows in native scan order; no ordering is promised.",
    "The whole row count is unknown unless seeking this window reaches end of input. Selected cells over the native 4 KiB allowance fail explicitly.",
];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    pub table: u32,
}
pub(super) struct Window {
    pub offset: u64,
    pub limit: u64,
    pub payload_bytes: u64,
}

// This owner is outside every cursor/encoder consumer on success, failure and
// unwind. A broken retirement invariant retains its original payment instead
// of making unpaid alias/control storage reusable. It retains no source.
struct Values(Option<ScanValueRetirement>);
impl Values {
    fn retire(&mut self) -> Result<(), AdapterFailure> {
        if let Some(value) = &self.0 {
            value.retire().map_err(row_failure)?;
        }
        drop(self.0.take());
        Ok(())
    }
}
impl Drop for Values {
    fn drop(&mut self) {
        if self.retire().is_err()
            && let Some(value) = self.0.take()
        {
            std::mem::forget(value);
        }
    }
}

/// Callers supply the real current Job/source fences. Tests may substitute
/// finite witnesses; that does not qualify submitted-Job/Host admission.
pub(super) fn read_window(
    session: &DuckDbSession,
    request: PreviewRequest,
    window: Window,
    before: &dyn Fn() -> Result<(), AdapterFailure>,
    after: &dyn Fn() -> Result<(), AdapterFailure>,
) -> Result<Vec<u8>, AdapterFailure> {
    let Window {
        offset,
        limit,
        payload_bytes,
    } = window;
    if limit == 0 || limit > MAX_ROWS_WINDOW {
        return Err(AdapterFailure::new("invalidWindow", "duckdb-preview"));
    }
    let catalog = session.database.catalog();
    let table = catalog
        .tables()
        .nth(request.table as usize)
        .ok_or_else(|| {
            AdapterFailure::new("invalidRequest", "duckdb-table").with_static_developer_detail(
                "The requested Preview table is outside the retained DuckDB catalog",
            )
        })?;
    // Allocation-free whole-table policy also refuses views and generated SQL.
    table.scan_schema_bytes().map_err(row_failure)?;
    let columns = table.columns().len();
    if columns > 64 {
        return Err(AdapterFailure::new("unsupportedRows", "duckdb-columns"));
    }
    let limits = ScanLimits {
        batch_rows: limit as usize,
        ..ScanLimits::default()
    };
    let leaf_bytes = limits.working_bytes().map_err(row_failure)? as u64;
    let runtime = CaptureRuntime::new(
        "duckdb-preview-managed-v1",
        CaptureLimits {
            retained_bytes: 1,
            accounted_high_water_bytes: leaf_bytes + FRAME_WORKING_BYTES,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 2,
            deadline_millis: DEADLINE_MILLIS,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .map_err(capture_failure)?;
    let _frame_work = runtime
        .reserve(ResourceDelta::default().working_bytes(FRAME_WORKING_BYTES))
        .map_err(capture_failure)?;
    let original_work = runtime
        .reserve(ResourceDelta::default().working_bytes(leaf_bytes))
        .map_err(capture_failure)?;
    let (account, retirement) = ScanAccount::new(limits, original_work).map_err(row_failure)?;
    let mut values = Values(Some(retirement));
    let deadline = Instant::now() + Duration::from_millis(DEADLINE_MILLIS);
    let cancelled = AtomicBool::new(false);
    let cause = RefCell::new(None);
    let check = || {
        before()
            .and_then(|()| session.source.ensure_unchanged())
            .and_then(|()| runtime.check_live().map_err(capture_failure))
            .map_err(|error| {
                *cause.borrow_mut() = Some(error);
                prisena_duckdb::Error::new(
                    prisena_duckdb::ErrorCode::Cancelled,
                    "preview-checkpoint",
                )
            })
    };
    let control = OperationControl {
        deadline,
        cancelled: &cancelled,
        checkpoint: Some(&check),
    };
    let explain = |error| {
        cause
            .borrow_mut()
            .take()
            .unwrap_or_else(|| row_failure(error))
    };
    // All ordinal storage is bounded and prepared before the native cursor.
    let mut projection = [0usize; 64];
    for (index, ordinal) in projection[..columns].iter_mut().enumerate() {
        *ordinal = index;
    }
    let outcome = (|| {
        let mut cursor = session
            .database
            .scan(table.id(), &projection[..columns], account, &control)
            .map_err(&explain)?;
        let schema = cursor.schema().map_err(&explain)?;
        let scope = [
            Breadcrumb::with_icon(document::label(table.schema()), "schema"),
            Breadcrumb::with_icon(document::label(table.name()), "dataFile"),
        ];
        let notes = NOTES.map(str::to_owned);
        let (first, actual_offset, total) =
            seek(&mut cursor, offset, &control).map_err(&explain)?;
        let mut first = first;
        let mut remaining = limit as usize;
        let mut ended = total.is_some();
        let batches = std::iter::from_fn(|| {
            if ended || remaining == 0 {
                return None;
            }
            let batch = match first.take() {
                Some(batch) => Some(batch),
                None => match cursor.next_batch(&control) {
                    Ok(batch) => batch,
                    Err(error) => {
                        ended = true;
                        return Some(Err(explain(error)));
                    }
                },
            };
            let Some(batch) = batch else {
                ended = true;
                return None;
            };
            let take = remaining.min(batch.num_rows());
            remaining -= take;
            Some(Ok(batch.slice(0, take)))
        });
        let frame = encode_rows_frame_from_iter(
            schema,
            batches,
            RowsWindow {
                offset: actual_offset,
                limit,
                total,
                scope: &scope,
                unavailable: None,
                total_columns: columns as u64,
                annotations: &[],
                notes: &notes,
                warnings: &[],
            },
            payload_bytes,
        )?;
        cursor.close().map_err(&explain)?;
        drop(cursor);
        // Revalidate after encoding, before publishing even a fully built frame.
        session.database.check_source(&control).map_err(&explain)?;
        session.source.ensure_unchanged()?;
        after()?;
        Ok(frame)
    })();
    // The closed output is bytes only. Every Arrow/schema/native consumer above
    // has gone before the original managed allowance can retire.
    let retired = values.retire();
    match outcome {
        Err(error) => Err(error),
        Ok(frame) => retired.map(|()| frame),
    }
}

fn seek(
    cursor: &mut ScanCursor,
    offset: u64,
    control: &OperationControl<'_>,
) -> prisena_duckdb::Result<(Option<RecordBatch>, u64, Option<u64>)> {
    let mut scanned = 0u64;
    loop {
        let Some(batch) = cursor.next_batch(control)? else {
            return Ok((None, scanned, Some(scanned)));
        };
        let next = scanned
            .checked_add(batch.num_rows() as u64)
            .ok_or_else(|| {
                prisena_duckdb::Error::new(
                    prisena_duckdb::ErrorCode::CounterOverflow,
                    "preview-offset",
                )
            })?;
        if offset < next {
            let skipped = (offset - scanned) as usize;
            return Ok((
                Some(batch.slice(skipped, batch.num_rows() - skipped)),
                offset,
                None,
            ));
        }
        scanned = next;
    }
}
