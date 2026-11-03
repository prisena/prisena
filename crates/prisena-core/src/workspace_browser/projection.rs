//! Bounded resident identity, pins and negative witnesses. No history index.
use super::contract::*;
use super::evidence::{EvidenceOrder, order, wire_name};
use super::policy::{Policy, after, directory_epoch, failure, limited, next_id};
use super::wire::*;
use std::collections::VecDeque;
use std::mem::size_of;

#[derive(Clone)]
struct IdentityWitness {
    identity: NativeObjectIdentity,
    evidence: ObservationEvidence,
}

pub(crate) struct Resident {
    pub native: NativeEntry,
    pub wire: BrowserEntry,
    pub evidence: ObservationEvidence,
    pub pinned: bool,
    explicit_pin: bool,
    child_pins: usize,
    pub visible: bool,
    pub uncertain: bool,
    /// Membership in a Pass is independent of accepting an attribute update.
    /// A rejected/uncertain positive still cannot be inferred absent by that Pass.
    pub seen: Option<PassId>,
    pub removal: Option<BrowserRemovalReason>,
    identity_witness: Option<IdentityWitness>,
    known_kind: BrowserEntryKind,
}
impl Resident {
    pub fn needs_recognition(&self) -> bool {
        matches!(self.wire.recognition, BrowserRecognition::Unknown)
            && self.visible
            && !self.uncertain
    }
    /// Missing metadata does not erase the last identity of this incarnation.
    pub fn expected_directory_identity(&self) -> Option<NativeObjectIdentity> {
        self.identity_witness
            .as_ref()
            .map(|witness| witness.identity.clone())
    }
}

struct Negative {
    key: ResidentKey,
    evidence: ObservationEvidence,
    expires: Tick,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Applied {
    Inserted,
    Updated,
    Ignored,
    Uncertain,
}
pub(crate) struct WindowPage {
    pub entries: Vec<BrowserEntry>,
    pub previous: Option<BrowserDisplayId>,
    pub next: Option<BrowserDisplayId>,
    pub recognition_pending: bool,
}
pub(crate) struct Projection {
    pub(crate) layout: super::browser::layout::LayoutEvidence,
    raw_ordered: bool,
    #[cfg(test)]
    sort_runs: std::sync::atomic::AtomicUsize,
    pub directory: DirectoryBinding,
    pub rows: VecDeque<Resident>,
    negatives: Vec<Negative>,
    /// Retiring a negative witness never reopens the door to old positives.
    /// This conservative interval floor is constant-space, not a history map.
    positive_floor: Option<Tick>,
    capability: Option<CapabilityEpoch>,
    policy: Policy,
}
fn identity_bytes(identity: &Option<NativeObjectIdentity>) -> usize {
    match identity {
        Some(NativeObjectIdentity::ConnectionScoped { value, .. }) => value.capacity(),
        _ => 0,
    }
}
/// The same file by every observed fact that would show a content change:
/// kind, identity, size, modification time (required) and ETag.
fn unchanged_file(old: &NativeEntry, new: &NativeEntry) -> bool {
    old.kind == BrowserEntryKind::File
        && new.kind == BrowserEntryKind::File
        && new.modified.is_some()
        && old.modified == new.modified
        && old.size == new.size
        && old.etag == new.etag
        && old.identity == new.identity
}

pub(crate) fn native_bytes(entry: &NativeEntry) -> usize {
    size_of::<NativeEntry>()
        .saturating_add(entry.key.name.capacity())
        .saturating_add(identity_bytes(&entry.identity))
        .saturating_add(entry.etag.as_ref().map_or(0, String::capacity))
}
pub(crate) fn row_bytes(row: &Resident) -> usize {
    size_of::<Resident>()
        .saturating_add(native_bytes(&row.native))
        .saturating_add(row.wire.name.display.capacity())
        .saturating_add(row.wire.name.raw_hex.capacity())
        .saturating_add(row.wire.display_id.0.capacity())
        .saturating_add(
            row.wire
                .projection_anchor
                .as_ref()
                .map_or(0, |a| a.0.capacity()),
        )
        .saturating_add(row.wire.etag.as_ref().map_or(0, String::capacity))
        .saturating_add(match &row.wire.recognition {
            BrowserRecognition::Candidates { candidates } => {
                candidates.capacity() * size_of::<BrowserFormatCandidate>()
                    + candidates
                        .iter()
                        .map(|c| c.format_id.capacity())
                        .sum::<usize>()
            }
            BrowserRecognition::Unavailable { issue } => issue.message.capacity(),
            _ => 0,
        })
        .saturating_add(row.identity_witness.as_ref().map_or(
            0,
            |witness| match &witness.identity {
                NativeObjectIdentity::ConnectionScoped { value, .. } => value.capacity(),
                _ => 0,
            },
        ))
}
impl Projection {
    pub fn new(directory: DirectoryBinding, policy: Policy) -> Self {
        Self {
            layout: Default::default(),
            raw_ordered: true,
            #[cfg(test)]
            sort_runs: std::sync::atomic::AtomicUsize::new(0),
            directory,
            rows: VecDeque::new(),
            negatives: Vec::new(),
            positive_floor: None,
            capability: None,
            policy,
        }
    }
    pub fn bytes(&self) -> usize {
        self.rows
            .iter()
            .map(row_bytes)
            .sum::<usize>()
            .saturating_add(
                self.rows.capacity().saturating_sub(self.rows.len()) * size_of::<Resident>(),
            )
    }
    /// Keep old evidence as stale evidence. Only an explicitly adopted epoch
    /// may replace it; never relabel an old row as observed in the new epoch.
    pub fn change_capability(&mut self, epoch: CapabilityEpoch) {
        self.layout.clear(Some(epoch));
        self.capability = Some(epoch);
        self.negatives.clear();
        self.positive_floor = None;
        for row in &mut self.rows {
            row.uncertain = true;
            row.wire.recognition = BrowserRecognition::Unknown;
        }
    }
    pub fn retained_bytes(&self) -> usize {
        self.bytes()
            .saturating_add(self.negative_bytes())
            .saturating_add(self.layout.retained_bytes())
    }
    pub fn container_growth_quote(&self) -> usize {
        self.rows
            .capacity()
            .saturating_mul(size_of::<Resident>())
            .saturating_mul(2)
            .saturating_add(
                self.negatives
                    .capacity()
                    .saturating_mul(size_of::<Negative>()),
            )
    }
    pub fn window_quote(&self, rows: usize) -> usize {
        let max_row = self
            .rows
            .iter()
            .filter(|r| r.visible)
            .map(row_bytes)
            .max()
            .unwrap_or(0);
        max_row
            .saturating_mul(rows.min(self.rows.iter().filter(|r| r.visible).count()))
            .min(self.policy.projection.ui_window.bytes)
    }
    pub fn find(&self, key: &RawKey) -> Option<&Resident> {
        self.rows
            .iter()
            .find(|row| row.native.key.name == key.name && row.native.key.facet == key.facet)
    }
    pub fn by_id(&self, id: &BrowserDisplayId) -> Option<&Resident> {
        self.rows.iter().find(|row| row.wire.display_id == *id)
    }
    pub fn pin(&mut self, pins: &BrowserPins) -> Result<(), BrowserCommandRefusal> {
        let ids = pins
            .focus
            .iter()
            .chain(pins.selected.iter())
            .chain(pins.expanded.iter());
        if ids.clone().any(|id| self.by_id(id).is_none()) {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        let selected =
            |r: &Resident| r.child_pins > 0 || ids.clone().any(|id| *id == r.wire.display_id);
        let count = self.rows.iter().filter(|r| selected(r)).count();
        let bytes = self
            .rows
            .iter()
            .filter(|r| selected(r))
            .map(row_bytes)
            .sum::<usize>();
        if count > self.policy.projection.pinned.count
            || bytes > self.policy.projection.pinned.bytes
        {
            return Err(BrowserCommandRefusal::PinLimit);
        }
        for row in &mut self.rows {
            row.pinned = selected(row);
            row.explicit_pin = ids.clone().any(|id| *id == row.wire.display_id);
        }
        Ok(())
    }
    pub fn retain_child(&mut self, display: &BrowserDisplayId) -> Result<(), BrowserFailure> {
        let index = self
            .rows
            .iter()
            .position(|r| r.wire.display_id == *display)
            .ok_or_else(|| failure(BrowserErrorCode::ContinuationInvalid))?;
        let row = &self.rows[index];
        if !row.pinned
            && (self.rows.iter().filter(|r| r.pinned).count()
                >= self.policy.projection.pinned.count
                || self
                    .rows
                    .iter()
                    .filter(|r| r.pinned)
                    .map(row_bytes)
                    .sum::<usize>()
                    .saturating_add(row_bytes(row))
                    > self.policy.projection.pinned.bytes)
        {
            return Err(limited(BrowserLimitReason::PinCapacity));
        }
        self.rows[index].child_pins = self.rows[index]
            .child_pins
            .checked_add(1)
            .ok_or_else(|| limited(BrowserLimitReason::PinCapacity))?;
        self.rows[index].pinned = true;
        Ok(())
    }
    pub fn release_child(&mut self, display: &BrowserDisplayId) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.wire.display_id == *display) {
            row.child_pins = row.child_pins.saturating_sub(1);
            row.pinned = row.explicit_pin || row.child_pins > 0;
        }
    }
    pub fn apply(
        &mut self,
        entry: NativeEntry,
        evidence: ObservationEvidence,
        pass: Option<PassId>,
        now: Tick,
    ) -> Result<Applied, BrowserFailure> {
        self.apply_reclaiming(entry, evidence, pass, now, None)
    }
    /// A live window only reclaims already browsed rows. Unread rows and the
    /// current window are not silently replaced by the tail of a later batch.
    pub fn apply_reclaiming(
        &mut self,
        entry: NativeEntry,
        mut evidence: ObservationEvidence,
        pass: Option<PassId>,
        now: Tick,
        reclaimable: Option<&[BrowserDisplayId]>,
    ) -> Result<Applied, BrowserFailure> {
        self.expire_negatives(now);
        if self
            .capability
            .is_some_and(|epoch| epoch != evidence.capability_epoch)
        {
            return Err(failure(BrowserErrorCode::ContinuationInvalid));
        }
        self.capability.get_or_insert(evidence.capability_epoch);
        if evidence.directory_epoch != self.directory.directory_epoch
            || evidence.interval.start > evidence.interval.end
            || entry.key.name.bytes().len() > self.policy.locators.raw_name_bytes
            || native_bytes(&entry) > self.policy.projection.native_batch.bytes
            || entry.etag.as_ref().is_some_and(|s| {
                s.len()
                    > self
                        .policy
                        .locators
                        .metadata_bytes
                        .min(MAX_BROWSER_TEXT_BYTES)
            })
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        let key = ResidentKey::of(self.directory.directory_epoch, &entry);
        self.layout.seen(&entry.key, pass);
        let index = self
            .rows
            .iter()
            .position(|r| r.native.key.name == key.name && r.native.key.facet == key.facet);
        let capability_changed = index
            .is_some_and(|i| self.rows[i].evidence.capability_epoch != evidence.capability_epoch);
        if let Some(index) = index {
            let row = &mut self.rows[index];
            if let Some(pass) = pass {
                row.seen = Some(pass);
            }
        }
        if let Some(negative) = self.negatives.iter().find(|negative| negative.key == key) {
            match order(&negative.evidence, &evidence) {
                EvidenceOrder::Newer => {}
                EvidenceOrder::Older | EvidenceOrder::Same => return Ok(Applied::Ignored),
                _ => return Ok(Applied::Uncertain),
            }
        } else if self
            .positive_floor
            .is_some_and(|floor| evidence.interval.start <= floor)
        {
            return Ok(Applied::Uncertain);
        }
        if let Some(index) = index.filter(|_| !capability_changed) {
            let row = &mut self.rows[index];
            if evidence
                .entry_generation
                .is_some_and(|generation| Some(generation) != row.evidence.entry_generation)
            {
                return Ok(Applied::Ignored);
            }
            match order(&row.evidence, &evidence) {
                EvidenceOrder::Older => return Ok(Applied::Ignored),
                EvidenceOrder::Same => {
                    return Ok(Applied::Ignored);
                }
                EvidenceOrder::Concurrent | EvidenceOrder::WrongBinding => {
                    row.uncertain = true;
                    self.layout.observe(row);
                    return Ok(Applied::Uncertain);
                }
                EvidenceOrder::Newer => {}
            }
        }
        let generation = next_id()?;
        let id = if let Some(i) = index {
            self.rows[i].wire.display_id.clone()
        } else {
            BrowserDisplayId(format!("entry-{generation}"))
        };
        let mut child = index.and_then(|i| self.rows[i].wire.directory_binding_epoch);
        let changed = capability_changed
            || index.is_some_and(|i| {
                let old = &self.rows[i];
                (old.known_kind != entry.kind
                    && old.known_kind != BrowserEntryKind::Unknown
                    && entry.kind != BrowserEntryKind::Unknown)
                    || old.identity_witness.as_ref().is_some_and(|witness| {
                        witness.evidence.interval.precedes(evidence.interval)
                            && match (&witness.identity, &entry.identity) {
                                (
                                    a @ NativeObjectIdentity::Local { .. },
                                    Some(b @ NativeObjectIdentity::Local { .. }),
                                )
                                | (
                                    a @ NativeObjectIdentity::Hdfs { .. },
                                    Some(b @ NativeObjectIdentity::Hdfs { .. }),
                                ) => a != b,
                                (
                                    NativeObjectIdentity::ConnectionScoped {
                                        incarnation: a,
                                        value: av,
                                    },
                                    Some(NativeObjectIdentity::ConnectionScoped {
                                        incarnation: b,
                                        value: bv,
                                    }),
                                ) => a == b && av != bv,
                                _ => false,
                            }
                    })
            });
        if changed {
            child = None;
        }
        if matches!(
            entry.kind,
            BrowserEntryKind::Directory | BrowserEntryKind::Prefix
        ) && child.is_none()
        {
            child = Some(directory_epoch()?.get());
        }
        if !matches!(
            entry.kind,
            BrowserEntryKind::Directory | BrowserEntryKind::Prefix | BrowserEntryKind::Unknown
        ) {
            child = None;
        }
        evidence.entry_generation = Some(ObservationGeneration(generation));
        // Missing optional metadata retains a witness only within the same
        // incarnation. A confirmed replacement ends the old witness's scope.
        let identity_witness = entry.identity.as_ref().map_or_else(
            || {
                if changed {
                    None
                } else {
                    index.and_then(|i| self.rows[i].identity_witness.clone())
                }
            },
            |identity| {
                Some(IdentityWitness {
                    identity: identity.clone(),
                    evidence: evidence.clone(),
                })
            },
        );
        let known_kind = if entry.kind == BrowserEntryKind::Unknown {
            if changed {
                BrowserEntryKind::Unknown
            } else {
                index.map_or(BrowserEntryKind::Unknown, |i| self.rows[i].known_kind)
            }
        } else {
            entry.kind
        };
        let uncertain = entry.kind == BrowserEntryKind::Unknown
            || (entry.identity.is_none() && identity_witness.is_some());
        // A re-observation of an unchanged file keeps its settled recognition
        // (WP-P review F1, card C4(c)). A calibration, dirty rescan or watch
        // rebaseline used to rebuild the row as Unknown, so the Explorer lost
        // the format mark and Open until recognition ran again. Only files,
        // only Candidates/NotTarget, and only when every observed fact that
        // shows a content change is present and equal; a capability change, a
        // replacement or a transient Unavailable is recognized again.
        let recognition = index
            .filter(|_| !changed)
            .map(|i| &self.rows[i])
            .filter(|old| unchanged_file(&old.native, &entry))
            .map(|old| &old.wire.recognition)
            .filter(|recognition| {
                matches!(
                    recognition,
                    BrowserRecognition::Candidates { .. } | BrowserRecognition::NotTarget
                )
            })
            .cloned()
            .unwrap_or(BrowserRecognition::Unknown);
        let wire = BrowserEntry {
            display_id: id.clone(),
            projection_anchor: (entry.key.comparator != BrowserComparator::NoGlobalOrder)
                .then(|| BrowserProjectionAnchor(id.0.clone())),
            name: wire_name(&entry.key.name),
            facet: entry.key.facet,
            kind: entry.kind,
            observation_generation: generation,
            directory_binding_epoch: child,
            size: entry.size,
            modified: entry.modified.clone(),
            etag: entry.etag.clone(),
            recognition,
        };
        let row = Resident {
            native: entry,
            wire,
            evidence,
            pinned: index.is_some_and(|i| self.rows[i].pinned),
            explicit_pin: index.is_some_and(|i| self.rows[i].explicit_pin),
            child_pins: index.map_or(0, |i| self.rows[i].child_pins),
            visible: true,
            uncertain,
            seen: pass.or_else(|| index.and_then(|i| self.rows[i].seen)),
            removal: None,
            identity_witness,
            known_kind,
        };
        let new_bytes = row_bytes(&row);
        if new_bytes > self.policy.projection.resident.bytes {
            return Err(limited(BrowserLimitReason::ResidentCapacity));
        }
        if row.pinned
            && self
                .rows
                .iter()
                .filter(|r| r.pinned)
                .map(row_bytes)
                .sum::<usize>()
                .saturating_sub(index.map_or(0, |i| row_bytes(&self.rows[i])))
                .saturating_add(new_bytes)
                > self.policy.projection.pinned.bytes
        {
            return Err(limited(BrowserLimitReason::PinCapacity));
        }
        if let Some(index) = index {
            if self
                .bytes()
                .saturating_sub(row_bytes(&self.rows[index]))
                .saturating_add(new_bytes)
                > self.policy.projection.resident.bytes
            {
                return Err(limited(BrowserLimitReason::ResidentCapacity));
            }
            self.layout.observe(&row);
            self.rows[index] = row;
        } else {
            while self.rows.len() >= self.policy.projection.resident.count
                || self.bytes().saturating_add(new_bytes) > self.policy.projection.resident.bytes
            {
                let Some(index) = self.rows.iter().position(|row| {
                    !row.pinned
                        && (!row.visible
                            || reclaimable.is_none_or(|ids| ids.contains(&row.wire.display_id)))
                }) else {
                    return Err(limited(BrowserLimitReason::ResidentCapacity));
                };
                self.rows.remove(index);
            }
            self.rows
                .try_reserve_exact(1)
                .map_err(|_| limited(BrowserLimitReason::Bytes))?;
            self.layout.observe(&row);
            if self.raw_ordered
                && row.native.key.comparator == BrowserComparator::Utf8UnsignedBytes
                && matches!(
                    row.native.key.facet,
                    BrowserFacet::Object | BrowserFacet::Prefix
                )
            {
                let at = self
                    .rows
                    .partition_point(|r| r.native.key.name.bytes() <= row.native.key.name.bytes());
                self.rows.insert(at, row);
            } else {
                self.raw_ordered &= self
                    .rows
                    .back()
                    .is_none_or(|r| r.native.key.name.bytes() <= row.native.key.name.bytes());
                self.rows.push_back(row);
            }
        }
        self.negatives.retain(|negative| negative.key != key);
        Ok(if index.is_some() {
            Applied::Updated
        } else {
            Applied::Inserted
        })
    }
    pub fn withdraw(
        &mut self,
        key: &RawKey,
        evidence: ObservationEvidence,
        reason: BrowserRemovalReason,
        now: Tick,
    ) -> Result<bool, BrowserFailure> {
        let Some(index) = self
            .rows
            .iter()
            .position(|r| r.native.key.name == key.name && r.native.key.facet == key.facet)
        else {
            return Ok(false);
        };
        let row = &self.rows[index];
        let new_capability_mirror = self.capability == Some(evidence.capability_epoch)
            && row.evidence.directory_epoch == evidence.directory_epoch
            && row.evidence.capability_epoch != evidence.capability_epoch
            && matches!(
                reason,
                BrowserRemovalReason::ServerReportedWithdrawal
                    | BrowserRemovalReason::NotObservedInQualifiedRange
            );
        if row.evidence.entry_generation != evidence.entry_generation
            || (!new_capability_mirror && order(&row.evidence, &evidence) != EvidenceOrder::Newer)
        {
            return Ok(false);
        }
        let negative = Negative {
            key: ResidentKey::of(self.directory.directory_epoch, &row.native),
            evidence: evidence.clone(),
            expires: after(now, self.policy.queues.negative_ttl),
        };
        let bytes = size_of::<Negative>() + negative.key.name.bytes().len();
        if self.policy.queues.negative_cache.count == 0
            || bytes > self.policy.queues.negative_cache.bytes
        {
            // A constant floor is a conservative alternative to storing a name.
            self.positive_floor =
                Some(self.positive_floor.map_or(evidence.interval.end, |floor| {
                    floor.max(evidence.interval.end)
                }));
        } else {
            while !self.negatives.is_empty()
                && (self.negatives.len() >= self.policy.queues.negative_cache.count
                    || self.negative_bytes().saturating_add(bytes)
                        > self.policy.queues.negative_cache.bytes)
            {
                self.retire_negative(0);
            }
            // Removed slots are reusable; shed their empty allocation before
            // paying the replacement, otherwise a tight byte cap can never fit.
            if self.negatives.is_empty() {
                self.negatives = Vec::new();
            }
            self.negatives
                .try_reserve_exact(1)
                .map_err(|_| limited(BrowserLimitReason::Bytes))?;
            self.negatives.push(negative);
        }
        let row = &mut self.rows[index];
        self.layout.withdraw(key, &evidence, reason);
        row.visible = false;
        row.removal = Some(reason);
        row.evidence = evidence;
        Ok(true)
    }
    fn negative_bytes(&self) -> usize {
        self.negatives.capacity() * size_of::<Negative>()
            + self
                .negatives
                .iter()
                .map(|n| n.key.name.capacity())
                .sum::<usize>()
    }
    fn retire_negative(&mut self, index: usize) {
        let n = self.negatives.remove(index);
        self.positive_floor = Some(
            self.positive_floor
                .map_or(n.evidence.interval.end, |floor| {
                    floor.max(n.evidence.interval.end)
                }),
        );
    }
    fn expire_negatives(&mut self, now: Tick) {
        while let Some(index) = self.negatives.iter().position(|n| now >= n.expires) {
            self.retire_negative(index);
        }
    }
    pub fn window(&self, rows: usize, query: &BrowserQuery) -> Vec<BrowserEntry> {
        self.window_at(rows, query, None)
    }
    pub fn window_at(
        &self,
        rows: usize,
        query: &BrowserQuery,
        anchor: Option<&BrowserDisplayId>,
    ) -> Vec<BrowserEntry> {
        self.window_page(rows, query, anchor).entries
    }
    fn ordered_rows(&self, query: &BrowserQuery) -> Vec<&Resident> {
        self.ordered_rows_and_unknown_pins(query).0
    }
    fn ordered_rows_and_unknown_pins(&self, query: &BrowserQuery) -> (Vec<&Resident>, bool) {
        let mut unknown_pins = false;
        let mut visible: Vec<_> = self
            .rows
            .iter()
            .filter(|r| {
                // Reuse the publication's resident traversal. Pins outside a
                // name-filtered window must still schedule recognition.
                unknown_pins |= r.pinned && r.needs_recognition();
                r.visible
                    && query
                        .name_filter
                        .as_ref()
                        .is_none_or(|filter| r.wire.name.display.contains(filter))
            })
            .collect();
        if query.sort == BrowserSort::NameWithinRetainedWindow
            || visible.first().is_some_and(|r| {
                r.native.key.comparator == BrowserComparator::Utf8UnsignedBytes
                    && matches!(
                        r.native.key.facet,
                        BrowserFacet::Object | BrowserFacet::Prefix
                    )
            })
        {
            let compare = |a: &&Resident, b: &&Resident| {
                a.native
                    .key
                    .comparator
                    .compare(a.native.key.name.bytes(), b.native.key.name.bytes())
                    .unwrap_or_else(|| a.native.key.name.bytes().cmp(b.native.key.name.bytes()))
            };
            if !visible.is_sorted_by(|a, b| compare(a, b) != std::cmp::Ordering::Greater) {
                #[cfg(test)]
                self.sort_runs
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                visible.sort_by(compare);
            }
        }
        (visible, unknown_pins)
    }
    #[cfg(test)]
    pub fn sorting_runs(&self) -> usize {
        self.sort_runs.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn window_page(
        &self,
        rows: usize,
        query: &BrowserQuery,
        start: Option<&BrowserDisplayId>,
    ) -> WindowPage {
        let (visible, unknown_pins) = self.ordered_rows_and_unknown_pins(query);
        let start = start
            .and_then(|id| visible.iter().position(|r| r.wire.display_id == *id))
            .unwrap_or(0);
        WindowPage {
            recognition_pending: unknown_pins
                || visible
                    .iter()
                    .skip(start)
                    .take(rows)
                    .any(|row| row.needs_recognition()),
            previous: (start > 0)
                .then(|| visible[start.saturating_sub(rows)].wire.display_id.clone()),
            next: visible
                .get(start.saturating_add(rows))
                .map(|r| r.wire.display_id.clone()),
            entries: visible
                .into_iter()
                .skip(start)
                .take(rows)
                .map(|r| r.wire.clone())
                .collect(),
        }
    }
    pub fn after(
        &self,
        boundary: &BrowserDisplayId,
        query: &BrowserQuery,
    ) -> Option<BrowserDisplayId> {
        let visible = self.ordered_rows(query);
        let position = visible
            .iter()
            .position(|r| r.wire.display_id == *boundary)?;
        visible.get(position + 1).map(|r| r.wire.display_id.clone())
    }
    pub fn before_window(
        &self,
        start: Option<&BrowserDisplayId>,
        query: &BrowserQuery,
    ) -> Vec<BrowserDisplayId> {
        let visible = self.ordered_rows(query);
        let position = start
            .and_then(|id| visible.iter().position(|r| r.wire.display_id == *id))
            .unwrap_or(0);
        visible
            .into_iter()
            .take(position)
            .map(|r| r.wire.display_id.clone())
            .collect()
    }
    pub fn removal(&self, id: &BrowserDisplayId, query: &BrowserQuery) -> BrowserRemovalReason {
        self.by_id(id)
            .map_or(BrowserRemovalReason::WindowEvicted, |row| {
                row.removal.unwrap_or_else(|| {
                    if query
                        .name_filter
                        .as_ref()
                        .is_some_and(|filter| !row.wire.name.display.contains(filter))
                    {
                        BrowserRemovalReason::Filtered
                    } else {
                        BrowserRemovalReason::WindowEvicted
                    }
                })
            })
    }
    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.rows.len(),
            self.rows.iter().filter(|r| r.pinned).count(),
            self.negatives.len(),
        )
    }
}
