//! Full original-funded metadata/arena capture. The source-neutral leaf never
//! creates a Job/Source, runtime, Task, account, Reader or completion receipt.
use super::{
    CaptureAllocations, CaptureFundingError, CaptureProvenance, FundedParquetSubject,
    ParquetCaptureFunding, Result, arc_layout,
};
use super::{
    arena_pages::capture_pages,
    arena_summaries::capture_summaries,
    covered_subject::finish_capture,
    inspection_limits::inspection_limits,
    materializer,
    overview::{CaptureSession, overview},
    read::CaptureReader,
};
use crate::{
    FileStamp, ParquetOpenBudget, ParquetRandomAccess, ParquetStructureArena, ParquetSubject,
    measure_subject_retained_bytes,
};
use std::alloc::Layout;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

struct WorkingFooter<L> {
    bytes: Vec<u8>,
    _loan: L,
}
async fn footer<R: ParquetRandomAccess + ?Sized, C: ParquetCaptureFunding>(
    reader: &CaptureReader<'_, R>,
    policy: &ParquetOpenBudget,
    funding: &C,
) -> Result<(u64, WorkingFooter<C::Loan>), C> {
    if reader.len() < 8 {
        return Err(CaptureFundingError::Invalid("file-too-short"));
    }
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    let tail = reader
        .read_range(reader.len() - 8..reader.len())
        .await
        .map_err(|_| CaptureFundingError::SourceRead)?;
    if tail.len() != 8 || &tail[4..] != b"PAR1" {
        return Err(CaptureFundingError::Invalid("footer-magic"));
    }
    let bytes = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) as usize;
    drop(tail);
    let total = u64::try_from(bytes)
        .ok()
        .and_then(|n| n.checked_add(8))
        .filter(|n| *n <= reader.len() && *n <= policy.footer_bytes)
        .ok_or(CaptureFundingError::Invalid("footer-size-limit"))?;
    let loan = funding
        .reserve_working(Layout::array::<u8>(bytes).map_err(|_| CaptureFundingError::Layout)?)
        .map_err(CaptureFundingError::Owner)?;
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes)
        .map_err(|_| CaptureFundingError::Allocation)?;
    // Complete exact capacity was funded before initialize; no growth here.
    while buffer.len() < bytes {
        funding.check_live().map_err(CaptureFundingError::Owner)?;
        buffer.resize(buffer.len().saturating_add(64 * 1024).min(bytes), 0);
    }
    let mut buffer = WorkingFooter {
        bytes: buffer,
        _loan: loan,
    };
    let start = reader.len() - total;
    let mut done = 0usize;
    while done < bytes {
        funding.check_live().map_err(CaptureFundingError::Owner)?;
        let next = done
            .saturating_add(crate::REMOTE_METADATA_RANGE_BYTES as usize)
            .min(bytes);
        let body = reader
            .read_range(start + done as u64..start + next as u64)
            .await
            .map_err(|_| CaptureFundingError::SourceRead)?;
        if body.len() != next - done {
            return Err(CaptureFundingError::Invalid("footer-short-range"));
        }
        funding.check_live().map_err(CaptureFundingError::Owner)?;
        buffer.bytes[done..next].copy_from_slice(&body);
        done = next;
    }
    Ok((total, buffer))
}

/// Capture under an ACTUAL original account supplied by the composing caller.
/// Passing a funding trait is not source authority. The native caller must bind
/// the selected source/pin/feature/error/complete-caller cohort before calling,
/// use the registered original blocking producer, and independently finish the
/// Reader/final Host/current-source/reap gates BEFORE publishing a Session.
///
/// Returned values expose borrowed evidence only; no naked legacy Subject,
/// metadata/Schema/Field Arc, Bytes or reader escapes. Capture/metadata/JSON
/// semantic bounds remain unchanged; actual source resource refusal is separate.
pub async fn capture_from_random_access<
    R: ParquetRandomAccess + ?Sized,
    C: ParquetCaptureFunding,
>(
    reader: &R,
    source: CaptureProvenance<'_>,
    session_number: u64,
    policy: &ParquetOpenBudget,
    funding: &C,
) -> Result<FundedParquetSubject<C::Loan>, C> {
    capture_impl(
        reader,
        source,
        CaptureSession::Generated(session_number),
        policy,
        funding,
    )
    .await
}
/// Capture the native runtime's actual Session correlation before sealing. This
/// ID creates no Source, Job, epoch, account or allocation permission. The real
/// composing caller independently authenticates it and its original funding.
pub async fn capture_for_session_from_random_access<
    R: ParquetRandomAccess + ?Sized,
    C: ParquetCaptureFunding,
>(
    reader: &R,
    source: CaptureProvenance<'_>,
    session_id: &str,
    policy: &ParquetOpenBudget,
    funding: &C,
) -> Result<FundedParquetSubject<C::Loan>, C> {
    capture_impl(
        reader,
        source,
        CaptureSession::Native(session_id),
        policy,
        funding,
    )
    .await
}
async fn capture_impl<R: ParquetRandomAccess + ?Sized, C: ParquetCaptureFunding>(
    reader: &R,
    source: CaptureProvenance<'_>,
    session: CaptureSession<'_>,
    policy: &ParquetOpenBudget,
    funding: &C,
) -> Result<FundedParquetSubject<C::Loan>, C> {
    if !session.valid() {
        return Err(CaptureFundingError::Invalid("native-session-id"));
    }
    // Validate policy/provenance BEFORE any source request. This creates no
    // owned provenance String or replacement metadata/Task resource context.
    inspection_limits(policy).map_err(|_| CaptureFundingError::Invalid("open-policy"))?;
    if !source.valid() {
        return Err(CaptureFundingError::Invalid("provenance"));
    }
    let counted = CaptureReader::new(reader);
    // Journal declared before every constructed value: failure/unwind drops
    // those actual values before their original payload/control loans.
    let mut journal = CaptureAllocations::new(funding);
    let (footer_size, input) = footer(&counted, policy, funding).await?;
    let (metadata, error_working) =
        materializer::decode(&input.bytes, policy, funding, &mut journal)?;
    // `decode` destroys every real ParquetError before returning either the
    // owned metadata or its inline static failure. The formatting workspace
    // owns no metadata alias. Retire it at that actual boundary, before Arrow's
    // independently paid error/conversion work; retained metadata P stays live.
    drop(error_working);
    let arrow = super::arrow_capture::construct(metadata.clone(), funding, &mut journal)?;
    // Public metadata is owned; borrowed SchemaElement/Thrift scratch is gone.
    drop(input); // actual footer backing frees before its WORK/VALUES loan
    let (row_groups, column_chunks) = capture_summaries(&metadata, &mut journal)?;
    let column_storage =
        super::column_storage::capture(&metadata, &column_chunks, funding, &mut journal)?;
    let data_end = counted
        .len()
        .checked_sub(footer_size)
        .ok_or(CaptureFundingError::Invalid("footer-size-limit"))?;
    let inventories =
        capture_pages(&metadata, data_end, &counted, policy, funding, &mut journal).await?;
    let structure = ParquetStructureArena {
        row_groups,
        column_chunks,
        page_inventories: inventories,
    };
    let path = std::path::PathBuf::from(journal.string(source.source_path)?);
    // Legacy semantic metric is deliberately only a POLICY check, never this
    // path's heap invoice. Every constructor above was already prior-paid.
    let semantic = measure_subject_retained_bytes(footer_size, &path, &structure)
        .map_err(|_| CaptureFundingError::Invalid("retained-semantic-measure"))?;
    if semantic > policy.subject_retained_bytes {
        return Err(CaptureFundingError::Invalid("subject-retained-limit"));
    }
    let overview = overview(
        &metadata,
        counted.len(),
        footer_size,
        source,
        session,
        &mut journal,
    )?;
    journal.retained(
        arc_layout::<ParquetStructureArena>().map_err(|_| CaptureFundingError::Layout)?,
    )?;
    journal.retained(arc_layout::<AtomicBool>().map_err(|_| CaptureFundingError::Layout)?)?;
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    let subject = ParquetSubject {
        path,
        stamp: FileStamp {
            bytes: counted.len(),
            modified_nanos: 0,
        },
        object_witness: None,
        file: None,
        metadata,
        structure: Arc::new(structure),
        footer_bytes: footer_size,
        retained_bytes: semantic,
        metadata_source_read_bytes: counted
            .source_bytes()
            .map_err(|_| CaptureFundingError::Invalid("source-counter"))?,
        offset_index_retained_bytes: 0,
        live_reads_invalid: Arc::new(AtomicBool::new(false)),
    };
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    finish_capture(subject, overview, arrow, column_storage, journal)
}
