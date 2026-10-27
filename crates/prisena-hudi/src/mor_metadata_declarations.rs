//! METADATA-only mixed type5/type1 planning declarations. All bodies are unread
//! and unvalidated here. No source, payload, version3, Parquet envelope, schema,
//! record, snapshot or original C/P/W authority is created.
use super::{Base, CoreCandidate, Error, FrameView, HeaderView, InputView, Limits, Meter};
use crate::{
    log_framing::{
        BlockType,
        ranges::{HeaderView as CapturedHeader, OwnedMetadata},
    },
    timeline::{InstantDeclaration, TimelineProfile},
};
use std::{mem::size_of, ops::Range};
#[derive(Clone, Copy, Debug)]
pub struct Log<'a> {
    pub source_ordinal: usize,
    pub basename: &'a str,
    pub metadata: &'a OwnedMetadata,
}
#[derive(Clone, Copy, Debug)]
pub struct Slice<'a> {
    pub partition: &'a str,
    pub base: Option<Base<'a>>,
    pub logs: &'a [Log<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub profile: TimelineProfile,
    pub instants: &'a [InstantDeclaration<'a>],
    pub slices: &'a [Slice<'a>],
}
/// Ordinary header roles. The Delete TABLE header is never the dedicated
/// HoodieDeleteRecordList writer schema, and is never a fallback for Data.
#[derive(Clone, Copy, Debug)]
pub enum Kind<'a> {
    Parquet {
        writer_header: CapturedHeader<'a>,
    },
    DedicatedDelete {
        table_header: Option<CapturedHeader<'a>>,
    },
}
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub slice: usize,
    pub source_ordinal: usize,
    pub frame_ordinal: usize,
    pub base_instant: &'a str,
    pub block_instant: &'a str,
    pub kind: Kind<'a>,
    pub instant_header: CapturedHeader<'a>,
    /// Actual protocol-derived original file offsets. NO body bytes/Frame/Span.
    pub declared_content_range: Range<usize>,
}
/// log_bytes in the shared private accounting is exposed explicitly as DECLARED
/// extent here. Actual requested/delivered Metadata belongs to ranges::Usage and
/// the SDK source account. No Data/read/payment success is inferred from size.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Stats<'a> {
    pub latest_completed: &'a str,
    pub completed_instants: usize,
    pub pending_instants: usize,
    pub slices: usize,
    pub logs: usize,
    pub frames: usize,
    pub declared_log_extent_bytes: usize,
    pub text_bytes: usize,
    pub schema_bytes: usize,
    pub candidate_blocks: usize,
    pub pending_blocks: usize,
    pub future_blocks: usize,
    pub validation_work: usize,
    pub visit_work: usize,
    pub actual_work: usize,
}
impl<'a> From<super::Stats<'a>> for Stats<'a> {
    fn from(s: super::Stats<'a>) -> Self {
        Self {
            latest_completed: s.latest_completed,
            completed_instants: s.completed_instants,
            pending_instants: s.pending_instants,
            slices: s.slices,
            logs: s.logs,
            frames: s.frames,
            declared_log_extent_bytes: s.log_bytes,
            text_bytes: s.text_bytes,
            schema_bytes: s.schema_bytes,
            candidate_blocks: s.candidate_blocks,
            pending_blocks: s.pending_blocks,
            future_blocks: s.future_blocks,
            validation_work: s.validation_work,
            visit_work: s.visit_work,
            actual_work: s.actual_work,
        }
    }
}
/// Semantic module constructors request no heap. Excludes ALL retained range
/// Vec capacities, source/SDK callback overlaps, input/visitor/E and actual P/W.
pub fn storage_quote(l: &Limits) -> Result<super::StorageQuote, Error<std::convert::Infallible>> {
    if !l.narrow() {
        return Err(Error::Policy);
    }
    Ok(super::StorageQuote {
        requested_heap_bytes: 0,
        inline_candidate_bytes: size_of::<Candidate<'static>>(),
        inline_stats_bytes: size_of::<Stats<'static>>(),
        per_call_work_ceiling: l.work,
    })
}
fn candidate<'a, E>(c: CoreCandidate<'a>) -> Result<Candidate<'a>, Error<E>> {
    let FrameView::Meta(frame) = c.frame else {
        return Err(super::refuse(
            super::Refusal::FrameCoverage,
            Some(c.slice),
            None,
            Some(c.frame_ordinal),
        ));
    };
    let HeaderView::Meta(instant_header) = c.instant_header else {
        return Err(super::refuse(
            super::Refusal::FrameCoverage,
            Some(c.slice),
            None,
            Some(c.frame_ordinal),
        ));
    };
    let header = match c.schema {
        Some(s) => match s.raw {
            HeaderView::Meta(h) => Some(h),
            _ => {
                return Err(super::refuse(
                    super::Refusal::FrameCoverage,
                    Some(c.slice),
                    None,
                    Some(c.frame_ordinal),
                ));
            }
        },
        None => None,
    };
    let kind = match frame.block_type() {
        BlockType::ParquetData => Kind::Parquet {
            writer_header: header.ok_or_else(|| {
                super::refuse(
                    super::Refusal::MissingSchema,
                    Some(c.slice),
                    None,
                    Some(c.frame_ordinal),
                )
            })?,
        },
        BlockType::Delete => Kind::DedicatedDelete {
            table_header: header,
        },
        _ => {
            return Err(super::refuse(
                super::Refusal::BlockType,
                Some(c.slice),
                None,
                Some(c.frame_ordinal),
            ));
        }
    };
    Ok(Candidate {
        slice: c.slice,
        source_ordinal: c.source_ordinal,
        frame_ordinal: c.frame_ordinal,
        base_instant: c.base_instant,
        block_instant: c.block_instant,
        kind,
        instant_header,
        declared_content_range: frame.content_range(),
    })
}
pub fn measure<'a, E>(
    input: &Input<'a>,
    l: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Stats<'a>, Error<E>> {
    if !l.narrow() {
        return Err(Error::Policy);
    }
    let mut m = Meter {
        used: 0,
        cap: l.work,
        check: checkpoint,
    };
    (m.check)().map_err(Error::Interrupted)?;
    let mut s = super::pass_view(InputView::Meta(input), l, &mut m, false, &mut |_| Ok(()))?;
    s.validation_work = m.used;
    s.visit_work = super::add(
        s.validation_work.checked_mul(2).ok_or(Error::Arithmetic)?,
        s.candidate_blocks,
    )?;
    s.actual_work = m.used;
    Ok(s.into())
}
/// Validate ALL slices and every future/pending frame profile before first
/// callback; preadmit measured replay plus dispatch using the SAME work meter.
/// Per-slice <=1 eligible block counts BOTH kinds; same-slice Data+Delete and
/// all multiple candidates refuse. W must re-run full framing/source/profile/
/// header/schema/body/version3 or checked Parquet/records/typed-delete admission.
pub fn visit<'a, E>(
    input: &Input<'a>,
    l: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Candidate<'a>) -> Result<(), E>,
) -> Result<Stats<'a>, Error<E>> {
    if !l.narrow() {
        return Err(Error::Policy);
    }
    let mut m = Meter {
        used: 0,
        cap: l.work,
        check: checkpoint,
    };
    (m.check)().map_err(Error::Interrupted)?;
    let first = super::pass_view(InputView::Meta(input), l, &mut m, false, &mut |_| Ok(()))?;
    let validation = m.used;
    let needed = super::add(validation, first.candidate_blocks)?;
    super::bound(super::add(m.used, needed)?, l.work, super::Axis::Work)?;
    let mut second = super::pass_view(InputView::Meta(input), l, &mut m, true, &mut |c| {
        let c = candidate(c)?;
        visitor(c).map_err(Error::Visitor)
    })?;
    second.validation_work = validation;
    second.visit_work = m.used;
    second.actual_work = m.used;
    Ok(second.into())
}
#[cfg(test)]
#[path = "mor_metadata_declarations_tests.rs"]
mod tests;
