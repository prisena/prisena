//! Private DV execution through the original funded Query read scope only.
//! No path lookup, source factory, reader/runtime, Task or independent ledger.
use super::pk_cache::{self, Work};
use bytes::Bytes;
use prisena_format_worker_runtime::JobExecutionContext;
use prisena_paimon::deletion_vector;
use prisena_plugin_sdk::local_table::query_reads::{
    ExecutionTableReads, QueryTableReads, TableReadClass, TableReadError, TableReadRefusal,
};
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableMemberId};
use std::mem::size_of;

pub(super) const FRAME_BYTES: usize = 65_559;
pub(super) const WORDS: usize = pk_cache::ROWS.div_ceil(64);
pub(super) struct Mask {
    words: [u64; WORDS],
}
impl Mask {
    pub(super) fn empty() -> Self {
        Self { words: [0; WORDS] }
    }
    pub(super) fn words(&self) -> &[u64; WORDS] {
        &self.words
    }
}
pub(super) struct Context<'a> {
    pub input: &'a FrozenTableInput,
    pub reads: &'a ExecutionTableReads,
    pub job: &'a JobExecutionContext,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub member: TableMemberId,
    pub member_length: u64,
    pub offset: u64,
    pub body: u64,
    pub cardinality: u64,
}
#[derive(Debug)]
pub(super) enum Error<E> {
    Interrupted(E),
    Cache(pk_cache::Error<E>),
    Read(TableReadError),
    Invalid(&'static str),
    Limit(&'static str),
    Unsupported(&'static str),
}
fn charge<E>(
    work: &mut Work,
    n: usize,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), Error<E>> {
    work.charge(n, check).map_err(|e| match e {
        pk_cache::Error::Interrupted(e) => Error::Interrupted(e),
        other => Error::Cache(other),
    })
}
/// Full source read owner/error request is separate and already includes the
/// <=65559 buffer. The PkState inline Mask is quoted by size_of<PkState>.
/// Concrete callback/error/return and control overlap is not machine stack/RSS.
pub(super) fn control_bytes<E>() -> usize {
    // One persistent Mask is inside PkState; this extra Mask term covers its
    // constructor/return-value overlap before the paid Box is populated.
    size_of::<Mask>()
        + size_of::<Context<'_>>()
        + size_of::<Frame>()
        + size_of::<Bytes>()
        + size_of::<deletion_vector::Bitmap32<'_>>()
        + size_of::<deletion_vector::SelectedFrame<'_>>()
        + size_of::<Error<E>>()
        + size_of::<[u8; 8]>()
}
pub(super) fn read_storage_bytes() -> Result<usize, TableReadError> {
    QueryTableReads::read_storage_bytes(FRAME_BYTES)
}
fn read<E>(
    context: &Context<'_>,
    member: TableMemberId,
    size: u64,
    start: u64,
    length: usize,
    work: &mut Work,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<Bytes, Error<E>> {
    let end = start
        .checked_add(length as u64)
        .filter(|end| *end <= size)
        .ok_or(Error::Invalid("DV member range"))?;
    if length > FRAME_BYTES {
        return Err(Error::Limit("DV frame bytes"));
    }
    let storage = QueryTableReads::read_storage_bytes(length).map_err(Error::Read)?;
    // Before source buffer zero/read/copy and SDK control construction. This
    // charges deterministic work, not CPU instructions or the source byte bill.
    let steps = length
        .checked_mul(2)
        .and_then(|n| n.checked_add(storage))
        .ok_or(Error::Limit("DV read work"))?;
    charge(work, steps, check)?;
    match context.reads.read_member(
        context.input,
        member,
        start..end,
        TableReadClass::Data,
        storage,
        context.job,
    ) {
        Err(error) if error.refusal() == Some(TableReadRefusal::Closed) => {
            check().map_err(Error::Interrupted)?;
            Err(Error::Read(error))
        }
        other => other.map_err(Error::Read),
    }
}
/// All payload headers, including a declared empty payload, must reach this
/// through the current execution scope. Returned version is an actual byte.
pub(super) fn read_version<E>(
    context: &Context<'_>,
    member: TableMemberId,
    size: u64,
    work: &mut Work,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<u8, Error<E>> {
    let bytes = read(context, member, size, 0, 1, work, check)?;
    let version = *bytes.first().ok_or(Error::Invalid("DV version length"))?;
    if version != 1 {
        return Err(Error::Unsupported("DV index version"));
    }
    Ok(version)
}
fn pure_error<E>(error: deletion_vector::Error<E>) -> Error<E> {
    match error {
        deletion_vector::Error::Interrupted(e) => Error::Interrupted(e),
        deletion_vector::Error::Invalid(s) => Error::Invalid(s),
        deletion_vector::Error::Limit(s) => Error::Limit(s),
        deletion_vector::Error::Unsupported(s) => Error::Unsupported(s),
    }
}
/// Prepaid malformed-safe one-container parser quota. Never multiply the pure
/// default32Mi allowance per file, and never infer scan cost from cardinality.
pub(super) fn parse_work(body: u64) -> Option<u64> {
    body.checked_mul(8)?
        .checked_add(5)?
        .checked_add(4096_u64.max(body / 4))
}
/// Only after actual FILE EOF. No frame/view is stored beside an owning body:
/// prefix Bytes retire before the full read; the view dies before full Bytes;
/// only caller-prepaid fixed mask values survive for cache compaction.
pub(super) fn read_mask<E>(
    context: &Context<'_>,
    frame: Frame,
    actual_version: u8,
    actual_rows: u64,
    mask: &mut Mask,
    work: &mut Work,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), Error<E>> {
    if actual_rows > pk_cache::ROWS as u64 || frame.offset == 0 || frame.cardinality > actual_rows {
        return Err(Error::Invalid("actual DV physical bound"));
    }
    let span = {
        let bytes = read(
            context,
            frame.member,
            frame.member_length,
            frame.offset,
            8,
            work,
            check,
        )?;
        let prefix: &[u8; 8] = bytes
            .as_ref()
            .try_into()
            .map_err(|_| Error::Invalid("DV prefix length"))?;
        charge(work, 32, check)?;
        deletion_vector::inspect_bitmap32_prefix(prefix, frame.body).map_err(|e| match e {
            deletion_vector::Error::Interrupted(e) => match e {},
            deletion_vector::Error::Invalid(s) => Error::Invalid(s),
            deletion_vector::Error::Limit(s) => Error::Limit(s),
            deletion_vector::Error::Unsupported(s) => Error::Unsupported(s),
        })?
    };
    if span > FRAME_BYTES {
        return Err(Error::Limit("DV frame bytes"));
    }
    let bytes = read(
        context,
        frame.member,
        frame.member_length,
        frame.offset,
        span,
        work,
        check,
    )?;
    admit_mask(
        deletion_vector::SelectedFrame {
            stored: &bytes,
            declared_body_bytes: frame.body,
            declared_cardinality: frame.cardinality,
            index_version: actual_version,
            physical_rows: actual_rows,
        },
        mask,
        work,
        check,
    )?;
    drop(bytes);
    Ok(())
}
/// Shared borrowed-frame algorithm; unit setup may supply an independently
/// recorded fixture bound, but only read_mask supplies native funded bytes.
fn admit_mask<E>(
    selected: deletion_vector::SelectedFrame<'_>,
    mask: &mut Mask,
    work: &mut Work,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), Error<E>> {
    if selected.physical_rows > pk_cache::ROWS as u64
        || selected.stored.len() > FRAME_BYTES
        || selected.declared_body_bytes > (FRAME_BYTES - 8) as u64
    {
        return Err(Error::Limit("DV selected frame"));
    }
    let quota = parse_work(selected.declared_body_bytes).ok_or(Error::Limit("DV parse work"))?;
    charge(
        work,
        usize::try_from(quota).map_err(|_| Error::Limit("DV parse work"))?,
        check,
    )?;
    {
        let view = deletion_vector::admit(
            selected,
            deletion_vector::Limits {
                max_stored_bytes: FRAME_BYTES,
                max_containers: 1,
                max_cardinality: selected.physical_rows,
                max_physical_rows: selected.physical_rows,
                max_work_steps: quota,
            },
            &mut *check,
        )
        .map_err(pure_error)?;
        charge(work, WORDS * size_of::<u64>(), check)?;
        mask.words.fill(0);
        for ordinal in 0..selected.physical_rows {
            // Universal pure contains bound: <=128 byte examinations +64
            // comparisons plus scalar mask/control operations. No per-file reset.
            charge(work, 200, check)?;
            if view
                .contains(ordinal)
                .map_err(|_| Error::Invalid("DV membership"))?
            {
                mask.words[ordinal as usize / 64] |= 1_u64 << (ordinal % 64);
            }
        }
        let mut counted = 0_u64;
        for word in &mask.words {
            charge(work, 2, check)?;
            counted += u64::from(word.count_ones());
        }
        if counted != view.cardinality() {
            return Err(Error::Invalid("DV mask cardinality"));
        }
    }
    Ok(())
}
#[cfg(test)]
#[path = "pk_dv_tests.rs"]
mod tests;
