//! Disjoint ordinary-Open source candidates over ONE original input/runtime.
//! No MOR rows, snapshot, framing/physical/schema admission or Query P/W exists.
use crate::{
    cow_capture::{self, CapturedCow, CowScope, CowWorking},
    timeline_capture::ActiveTimeline,
};
use cow_capture::mor::{self, CapturedMor, FrozenMorCandidate, MorWorking};
use prisena_capture::CaptureRuntime;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_hudi::PropertiesInspection;
use prisena_plugin_sdk::local_table::{TableInputCapture, TableMemberId};

pub(crate) enum Working {
    Cow { _original: CowWorking },
    Mor { _original: MorWorking },
}
pub(crate) struct CapturedSources {
    // Actual payloads MUST drop before their original working guard on every
    // construction/document/publication Err or unwind before retained handoff.
    pub cow: CowScope,
    pub mor: Option<FrozenMorCandidate>,
    #[cfg(test)]
    pub _after_payloads: crate::drop_observers::AfterPayloads,
    pub working: Working,
}
fn from_cow(value: CapturedCow) -> CapturedSources {
    CapturedSources {
        cow: value.scope,
        mor: None,
        #[cfg(test)]
        _after_payloads: crate::drop_observers::AfterPayloads::construction(),
        working: Working::Cow {
            _original: value.working,
        },
    }
}
fn from_mor(value: CapturedMor) -> CapturedSources {
    CapturedSources {
        cow: CowScope::MetadataOnly {
            reason: "MOR candidate capture does not admit a COW base-member recipe",
            observed_digest: None,
        },
        mor: Some(value.candidate),
        #[cfg(test)]
        _after_payloads: crate::drop_observers::AfterPayloads::construction(),
        working: Working::Mor {
            _original: value.working,
        },
    }
}
/// The real Open reserves this maximum alongside its existing overlapping
/// parser/document/SDK/binding costs. Only ONE branch can run; no second account.
pub(crate) fn high_water_quote() -> Result<u64, AdapterFailure> {
    Ok(cow_capture::high_water_quote()?.max(mor::high_water_quote()?))
}
pub(crate) fn captured_heap(cow: &CowScope, mor: Option<&FrozenMorCandidate>) -> Option<usize> {
    cow.heap_bytes()?
        .checked_add(mor.map_or(Some(0), FrozenMorCandidate::heap_bytes)?)
}
/// A refusal only, never row authority. The closed Query binder supplies its
/// ACTUAL retained Session candidate after owner/source binding checks. COW's
/// independent original schema/physical/P/W path still runs when None.
pub(crate) fn refuse_mor_rows(
    candidate: Option<&FrozenMorCandidate>,
) -> Result<(), AdapterFailure> {
    if candidate.is_some() {
        Err(AdapterFailure::new(
            "hudiMorRowsUnavailable",
            "captured-members-only",
        ))
    } else {
        Ok(())
    }
}
/// Ordinary references selected by the one closed Open call site. This is not
/// a proof/permission token; MOR independently reobserves the literal member ID.
pub(crate) struct PropertiesEvidence<'a> {
    pub member: TableMemberId,
    pub bytes: &'a [u8],
    pub inspection: &'a PropertiesInspection,
}
/// Eligibility is a bounded declaration choice before candidate capture starts,
/// not a validation/source/row token. All three lookups use the existing decoded
/// properties only. Other versions/layouts retain the original metadata path.
fn eligible_mor(inspection: &PropertiesInspection) -> bool {
    matches!(
        (
            inspection.get("hoodie.table.version"),
            inspection.get("hoodie.timeline.layout.version"),
            inspection.get("hoodie.table.type"),
        ),
        (Some("6"), Some("1"), Some("MERGE_ON_READ"))
    )
}
pub(crate) fn capture(
    input: &mut TableInputCapture,
    properties: PropertiesEvidence<'_>,
    timeline: &ActiveTimeline,
    runtime: &CaptureRuntime,
    caller: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    observer: &mut dyn FnMut(cow_capture::CaptureStage),
) -> Result<CapturedSources, AdapterFailure> {
    // Only eligible finite v6/layout1 MOR attempts candidate capture. Once that
    // attempt starts, every error aborts it; no base-only/raw fallback survives.
    if eligible_mor(properties.inspection) {
        mor::capture(
            input,
            properties.member,
            timeline,
            runtime,
            caller,
            observer,
        )
        .map(from_mor)
    } else {
        // Preserve the original COW call, including raw metadata for other MOR
        // versions/layouts and unsupported/missing declarations. For those
        // declarations, its checks return MetadataOnly before Tree/member I/O;
        // this is a pre-attempt choice, never a fallback after a MOR error.
        cow_capture::capture(
            input,
            properties.bytes,
            properties.inspection,
            timeline,
            runtime,
            caller,
            observer,
        )
        .map(from_cow)
    }
}

#[cfg(test)]
#[path = "source_capture_tests.rs"]
mod tests;
