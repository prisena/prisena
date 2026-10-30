//! Evidence order is a partial order; arrival order is never source order.
use super::contract::*;
use super::wire::*;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EvidenceOrder {
    Newer,
    Older,
    Same,
    Concurrent,
    WrongBinding,
}
pub(crate) fn order(current: &ObservationEvidence, next: &ObservationEvidence) -> EvidenceOrder {
    if current.directory_epoch != next.directory_epoch
        || current.capability_epoch != next.capability_epoch
    {
        EvidenceOrder::WrongBinding
    } else if current.interval == next.interval
        && current.native_sequence == next.native_sequence
        && next
            .entry_generation
            .is_none_or(|g| current.entry_generation == Some(g))
    {
        EvidenceOrder::Same
    } else if current.interval.precedes(next.interval) {
        EvidenceOrder::Newer
    } else if next.interval.precedes(current.interval) {
        EvidenceOrder::Older
    } else {
        EvidenceOrder::Concurrent
    }
}
pub(crate) fn contains_key(scope: &NativeScope, key: &RawKey) -> bool {
    match scope {
        NativeScope::Directory => true,
        NativeScope::NameBinding { key: expected } => key == expected,
        NativeScope::NameBindings { keys } => keys.contains(key),
        NativeScope::KeyRange { after, through } => {
            let compare = |bound: &RawKey| {
                if key.comparator != bound.comparator
                    || (key.facet != bound.facet && !s3_key_pair(key, bound))
                {
                    None
                } else {
                    key.comparator.compare(key.name.bytes(), bound.name.bytes())
                }
            };
            after
                .as_ref()
                .is_none_or(|bound| compare(bound) == Some(Ordering::Greater))
                && through.as_ref().is_none_or(|bound| {
                    matches!(compare(bound), Some(Ordering::Less | Ordering::Equal))
                })
        }
    }
}
pub(crate) fn scope_contains(outer: &NativeScope, inner: &NativeScope) -> bool {
    if outer == inner || matches!(outer, NativeScope::Directory) {
        return true;
    }
    match inner {
        NativeScope::NameBinding { key } => contains_key(outer, key),
        NativeScope::NameBindings { keys } => keys.iter().all(|key| contains_key(outer, key)),
        NativeScope::KeyRange { after, through } => match outer {
            NativeScope::KeyRange {
                after: lower,
                through: upper,
            } => {
                let comparable = |a: &RawKey, b: &RawKey| {
                    a.comparator == b.comparator && (a.facet == b.facet || s3_key_pair(a, b))
                };
                lower.as_ref().is_none_or(|lower| {
                    after.as_ref().is_some_and(|after| {
                        comparable(lower, after)
                            && matches!(
                                lower
                                    .comparator
                                    .compare(lower.name.bytes(), after.name.bytes()),
                                Some(Ordering::Less | Ordering::Equal)
                            )
                    })
                }) && upper.as_ref().is_none_or(|upper| {
                    through.as_ref().is_some_and(|through| {
                        comparable(upper, through)
                            && matches!(
                                upper
                                    .comparator
                                    .compare(through.name.bytes(), upper.name.bytes()),
                                Some(Ordering::Less | Ordering::Equal)
                            )
                    })
                })
            }
            _ => false,
        },
        _ => false, // no invented interval inclusions for different comparators/facets
    }
}
fn s3_key_pair(a: &RawKey, b: &RawKey) -> bool {
    // S3 StartAfter/through compare complete raw names across object/prefix
    // facets. Resident identity still includes the facet; it is never merged.
    a.comparator == BrowserComparator::Utf8UnsignedBytes
        && matches!(a.facet, BrowserFacet::Object | BrowserFacet::Prefix)
        && matches!(b.facet, BrowserFacet::Object | BrowserFacet::Prefix)
}
pub(crate) fn wire_name(name: &RawName) -> BrowserName {
    BrowserName {
        display: String::from_utf8_lossy(name.bytes()).into_owned(),
        raw_hex: hex::encode(name.bytes()),
    }
}
pub(crate) fn wire_scope(scope: &NativeScope) -> BrowserCoverageScope {
    match scope {
        NativeScope::Directory => BrowserCoverageScope::QueriedDirectory,
        NativeScope::KeyRange { after, through } => BrowserCoverageScope::KeyRange {
            comparator: after
                .as_ref()
                .or(through.as_ref())
                .map_or(BrowserComparator::NoGlobalOrder, |key| key.comparator),
            after: after.as_ref().map(|key| BrowserKeyBoundary {
                name: wire_name(&key.name),
                facet: key.facet,
            }),
            through: through.as_ref().map(|key| BrowserKeyBoundary {
                name: wire_name(&key.name),
                facet: key.facet,
            }),
        },
        _ => BrowserCoverageScope::RetainedWindow,
    }
}
pub(crate) fn wire_basis(basis: &CompletenessBasis) -> BrowserCompletenessBasis {
    match basis {
        CompletenessBasis::Qualified { profile, scope } => BrowserCompletenessBasis::Qualified {
            profile: profile.clone(),
            scope: wire_scope(scope),
        },
        CompletenessBasis::ServerReported => BrowserCompletenessBasis::ServerReported,
        CompletenessBasis::KnownTruncated => BrowserCompletenessBasis::KnownTruncated,
        CompletenessBasis::Unknown => BrowserCompletenessBasis::Unknown,
    }
}
