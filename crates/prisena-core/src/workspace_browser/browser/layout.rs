//! Passive layout evidence owned by one observation lease. No driver, request,
//! recognition work or source authority is available to this module.
use super::*;
use crate::workspace_browser::evidence::{EvidenceOrder, contains_key, order};
use crate::workspace_browser::projection::Resident;
use prisena_format_plugin_contract::{
    MAX_PATH_COMPONENT_BYTES, MAX_RECOGNITION_MARKERS, MAX_WORKER_PLUGINS, RecognitionMarkerKindV1,
    SourceMode,
};
use prisena_format_plugin_host::{DirectoryLayoutRule, RecognitionCatalog};
use std::collections::HashMap;
use std::mem::size_of;

struct Rule {
    format: String,
    markers: std::ops::Range<usize>,
}
struct Marker {
    kind: RecognitionMarkerKindV1,
    observation: Option<Observed>,
}
struct Observed {
    key: RawKey,
    evidence: ObservationEvidence,
    seen: Option<PassId>,
    present: bool,
}

/// Projection is per lease. Eviction/filtering never touches this bounded
/// evidence; only an admitted observation or an explicit lifecycle fence does.
#[derive(Default)]
pub(crate) struct LayoutEvidence {
    rules: Vec<Rule>,
    markers: Vec<Marker>,
    names: HashMap<Vec<u8>, Vec<usize>>,
    epoch: Option<CapabilityEpoch>,
}

fn eligible(endpoint: EndpointKind) -> bool {
    matches!(
        endpoint,
        EndpointKind::S3GeneralBucket
            | EndpointKind::S3Compatible
            | EndpointKind::Sftp
            | EndpointKind::Ftps
    )
}

fn recognizes_directory(endpoint: EndpointKind, rule: DirectoryLayoutRule<'_>) -> bool {
    matches!(
        endpoint,
        EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
    ) && rule.source_modes.contains(&SourceMode::RemoteProxy)
    // CapturedCopy is a file-only source. Neither SSH nor FTP has a qualified
    // directory source mode, so a directory never gains callability from it.
}

/// Prefix raw keys keep the delimiter in the Driver's canonical identity.
/// Compare a directory marker with that one delimiter, without changing the
/// raw key used for source ranges, evidence or withdrawal. No path cleanup,
/// percent decoding, case folding or Unicode normalization occurs here.
fn marker_component(key: &RawKey) -> Option<&[u8]> {
    if key.facet == BrowserFacet::Prefix {
        key.name
            .bytes()
            .strip_suffix(b"/")
            .filter(|component| !component.is_empty() && !component.contains(&b'/'))
    } else {
        Some(key.name.bytes())
    }
}

impl LayoutEvidence {
    /// Conservative payment before allocating any per-lease rule, index or
    /// evidence storage. Catalog iteration borrows its existing admitted owner.
    fn quote_rules<'a>(
        rules: impl Iterator<Item = DirectoryLayoutRule<'a>> + Clone,
        endpoint: EndpointKind,
    ) -> Option<usize> {
        if !eligible(endpoint) {
            return Some(0);
        }
        let count = rules.clone().count();
        if count > MAX_WORKER_PLUGINS
            || rules.clone().any(|rule| {
                rule.format_id.is_empty()
                    || rule.format_id.len() > MAX_BROWSER_FORMAT_ID_BYTES
                    || rule.markers.is_empty()
                    || rule.markers.len() > MAX_RECOGNITION_MARKERS
            })
        {
            return None;
        }
        // Includes geometric hash/index capacity, duplicate names, original
        // and replacement allocation overlap, every future raw-key observation
        // and format strings. It is a quote, not a new resource allowance.
        Some(
            count
                .saturating_mul(
                    size_of::<Rule>()
                        + MAX_BROWSER_FORMAT_ID_BYTES
                        + MAX_RECOGNITION_MARKERS
                            * (size_of::<Marker>()
                                + size_of::<Observed>()
                                + 3 * (MAX_PATH_COMPONENT_BYTES + 1)
                                + 4 * size_of::<usize>()
                                + 128),
                )
                .saturating_mul(8),
        )
    }

    fn from_rules<'a>(
        rules: impl Iterator<Item = DirectoryLayoutRule<'a>> + Clone,
        endpoint: EndpointKind,
        epoch: CapabilityEpoch,
    ) -> Self {
        if !eligible(endpoint) || Self::quote_rules(rules.clone(), endpoint).is_none() {
            return Self::default();
        }
        let count = rules.clone().count();
        let mut state = Self {
            rules: Vec::with_capacity(count),
            markers: Vec::with_capacity(count * MAX_RECOGNITION_MARKERS),
            names: HashMap::with_capacity(count * MAX_RECOGNITION_MARKERS),
            epoch: Some(epoch),
        };
        for rule in rules.clone() {
            // Eligibility is per format, including another provider's deeper
            // directory rule. Never hint a format already eligible for Open.
            if rules.clone().any(|other| {
                other.format_id == rule.format_id && recognizes_directory(endpoint, other)
            }) || rule.markers.iter().any(|marker| {
                marker.path.is_empty()
                    || marker.path.len() > MAX_PATH_COMPONENT_BYTES
                    || marker.path.contains('/')
            }) {
                continue;
            }
            let first = state.markers.len();
            for marker in rule.markers {
                let index = state.markers.len();
                state.markers.push(Marker {
                    kind: marker.kind,
                    observation: None,
                });
                state
                    .names
                    .entry(marker.path.as_bytes().to_vec())
                    .or_default()
                    .push(index);
            }
            state.rules.push(Rule {
                format: rule.format_id.to_owned(),
                markers: first..state.markers.len(),
            });
        }
        state
            .rules
            .sort_by(|left, right| left.format.cmp(&right.format));
        state
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        self.rules.capacity() * size_of::<Rule>()
            + self.rules.iter().map(|rule| rule.format.capacity()).sum::<usize>()
            + self.markers.capacity() * size_of::<Marker>()
            // Keep replacement/future raw-key backing reserved even before a
            // marker is first observed; later resident growth cannot consume
            // the headroom established by the installation payment.
            + self.markers.capacity() * 2 * (MAX_PATH_COMPONENT_BYTES + 1)
            + self.markers.iter().filter_map(|marker| marker.observation.as_ref())
                .map(|seen| seen.key.name.capacity()).sum::<usize>()
            // Hash table bucket/control overhead conservatively counts two
            // complete entries per reported usable slot, plus backing buffers.
            + self.names.capacity() * (2 * size_of::<(Vec<u8>, Vec<usize>)>() + 2)
            + self.names.iter().map(|(name, indices)| name.capacity() + indices.capacity() * size_of::<usize>()).sum::<usize>()
    }

    pub(crate) fn clear(&mut self, epoch: Option<CapabilityEpoch>) {
        for marker in &mut self.markers {
            marker.observation = None;
        }
        self.epoch = epoch;
    }

    pub(crate) fn seen(&mut self, key: &RawKey, pass: Option<PassId>) {
        let Some(pass) = pass else {
            return;
        };
        let Some(indices) = marker_component(key).and_then(|name| self.names.get(name)) else {
            return;
        };
        for &index in indices {
            if let Some(old) = &mut self.markers[index].observation
                && old.key.facet == key.facet
            {
                old.seen = Some(pass);
            }
        }
    }

    pub(crate) fn observe(&mut self, row: &Resident) {
        if self.epoch != Some(row.evidence.capability_epoch) {
            return;
        }
        let Some(indices) = marker_component(&row.native.key).and_then(|name| self.names.get(name))
        else {
            return;
        };
        for &index in indices {
            let marker = &mut self.markers[index];
            let matches = row.visible
                && !row.uncertain
                && match marker.kind {
                    RecognitionMarkerKindV1::Directory => matches!(
                        (row.native.kind, row.native.key.facet),
                        (BrowserEntryKind::Directory, BrowserFacet::Name)
                            | (BrowserEntryKind::Prefix, BrowserFacet::Prefix)
                    ),
                    RecognitionMarkerKindV1::File => {
                        row.native.kind == BrowserEntryKind::File
                            && matches!(
                                row.native.key.facet,
                                BrowserFacet::Name | BrowserFacet::Object
                            )
                    }
                };
            if let Some(old) = &mut marker.observation {
                if old.key.facet != row.native.key.facet {
                    continue;
                }
                match order(&old.evidence, &row.evidence) {
                    EvidenceOrder::Older | EvidenceOrder::WrongBinding => continue,
                    EvidenceOrder::Concurrent => {
                        old.present = false;
                        old.evidence.interval.start =
                            old.evidence.interval.start.min(row.evidence.interval.start);
                        old.evidence.interval.end =
                            old.evidence.interval.end.max(row.evidence.interval.end);
                        continue;
                    }
                    EvidenceOrder::Same | EvidenceOrder::Newer => {}
                }
            } else if !matches {
                continue;
            }
            marker.observation = Some(Observed {
                key: row.native.key.clone(),
                evidence: row.evidence.clone(),
                seen: row.seen,
                present: matches,
            });
        }
    }

    pub(crate) fn withdraw(
        &mut self,
        key: &RawKey,
        evidence: &ObservationEvidence,
        reason: BrowserRemovalReason,
    ) {
        if !matches!(
            reason,
            BrowserRemovalReason::AbsentInAuthorizedView
                | BrowserRemovalReason::NotObservedInQualifiedRange
                | BrowserRemovalReason::ServerReportedWithdrawal
                | BrowserRemovalReason::DirectoryRebound
        ) {
            return;
        }
        let Some(indices) = marker_component(key).and_then(|name| self.names.get(name)) else {
            return;
        };
        for &index in indices {
            if let Some(old) = &mut self.markers[index].observation
                && old.key.facet == key.facet
                && order(&old.evidence, evidence) == EvidenceOrder::Newer
            {
                old.present = false;
                old.evidence = evidence.clone();
            }
        }
    }

    /// Called only where Reconcile has already accepted this scope's negative
    /// membership basis. Also handles markers evicted from ordinary residency.
    pub(crate) fn withdraw_scope(
        &mut self,
        pass: &EnumerationPass,
        scope: &NativeScope,
        interval: ObservationInterval,
        epoch: CapabilityEpoch,
    ) {
        if pass.capability_epoch != epoch {
            return;
        }
        for marker in &mut self.markers {
            let Some(old) = &mut marker.observation else {
                continue;
            };
            if old.seen != Some(pass.id)
                && old.evidence.directory_epoch == pass.directory.directory_epoch
                && old.evidence.capability_epoch == epoch
                && old.evidence.native_sequence.0 <= pass.baseline_cut.0
                && old.evidence.interval.precedes(interval)
                && contains_key(scope, &old.key)
            {
                old.present = false;
                old.evidence.interval = interval;
            }
        }
    }

    pub(crate) fn publication_quote(&self) -> usize {
        let native = self
            .rules
            .len()
            .saturating_mul(size_of::<BrowserFormatCandidate>() + MAX_BROWSER_FORMAT_ID_BYTES);
        let encoded = self.rules.len().saturating_mul(
            MAX_BROWSER_FORMAT_ID_BYTES
                .saturating_mul(6)
                .saturating_add(128),
        );
        // Four retained views plus construction/event/patch copies and spare
        // capacity fit the native factor; JSON has independent worst-case
        // escaping/key headroom for concurrently retained encoded envelopes.
        native
            .saturating_mul(16)
            .saturating_add(encoded.saturating_mul(4))
    }

    /// Caller has prepaid the result and its retained/encoded copies. Sorted
    /// rules produce unique formats without allocating a second set.
    pub(crate) fn hint(&self) -> Option<BrowserLayoutHint> {
        let mut formats = Vec::with_capacity(self.rules.len().min(MAX_BROWSER_CANDIDATES));
        for rule in &self.rules {
            if !rule.markers.clone().all(|index| {
                self.markers[index]
                    .observation
                    .as_ref()
                    .is_some_and(|seen| seen.present)
            }) {
                continue;
            }
            if formats
                .last()
                .is_some_and(|last: &BrowserFormatCandidate| last.format_id == rule.format)
            {
                continue;
            }
            if formats.len() == MAX_BROWSER_CANDIDATES {
                return None;
            }
            formats.push(BrowserFormatCandidate {
                format_id: rule.format.clone(),
                callability: BrowserQualificationState::Unsupported,
            });
        }
        if formats.is_empty() {
            None
        } else {
            BrowserLayoutHint::try_new(formats).ok()
        }
    }

    #[cfg(test)]
    pub(crate) fn test_rules(
        rules: &[DirectoryLayoutRule<'_>],
        endpoint: EndpointKind,
        epoch: CapabilityEpoch,
    ) -> Self {
        Self::from_rules(rules.iter().copied(), endpoint, epoch)
    }
}

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    /// Offline metadata refresh. Only this setter may install per-lease rules,
    /// after payment; an optional hint failure never schedules source work.
    pub(crate) fn set_layout_catalog(&mut self, catalog: Option<&RecognitionCatalog>) -> bool {
        let version = catalog.map(RecognitionCatalog::rule_version);
        self.install_layout_rules(
            version,
            catalog
                .into_iter()
                .flat_map(RecognitionCatalog::directory_layout_rules),
        )
    }

    fn install_layout_rules<'a>(
        &mut self,
        version: Option<[u8; 32]>,
        rules: impl Iterator<Item = DirectoryLayoutRule<'a>> + Clone,
    ) -> bool {
        if self.layout_version == version && (!self.layout_dirty || version.is_none()) {
            self.layout_dirty = false;
            return false;
        }
        let changed_version = self.layout_version != version;
        self.layout_version = version;
        self.layout_dirty = false;
        let mut changed = false;
        for i in 0..self.leases.len() {
            if self.leases[i].released {
                continue;
            }
            if !changed_version && self.leases[i].projection.layout.epoch.is_some() {
                continue;
            }
            // Retire the old rule cohort before any fallible replacement. Old
            // ACK/snapshot copies remain in Delivery and retain their payment.
            self.leases[i].projection.layout = LayoutEvidence::default();
            if version.is_some() {
                let endpoint = self.leases[i].traits.endpoint;
                if let Some(quote) = LayoutEvidence::quote_rules(rules.clone(), endpoint)
                    && quote > 0
                    && self.fund_lease(i, quote).is_ok()
                {
                    let lease = &mut self.leases[i];
                    lease.projection.layout =
                        LayoutEvidence::from_rules(rules.clone(), endpoint, lease.traits.epoch);
                    for row in &lease.projection.rows {
                        lease.projection.layout.observe(row);
                    }
                }
            }
            changed = true;
            if let Err(error) = self.publish(i) {
                self.leases[i].delivery.report_capacity(error);
            }
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn test_set_layout_rules(
        &mut self,
        version: [u8; 32],
        rules: &[DirectoryLayoutRule<'_>],
    ) -> bool {
        self.install_layout_rules(Some(version), rules.iter().copied())
    }
}
