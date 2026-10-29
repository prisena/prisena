//! The stage-two seam and its reference consumers.
//!
//! `BrowserUnderTest` is what WP2's core implements so the stage-two property
//! suite can drive it with wire commands and read wire events. `SimWebView`
//! is a reference consumer that applies those events by the contract's
//! delivery rules (`validate_patch_base`, `validate_status_target`, snapshot
//! transactions) and reports violations; it also plays a slow consumer by
//! simply not being called. `ReceiptWindow` is the bounded replay ledger the
//! B10 rules describe. `ReferenceBrowser` is a deliberately minimal oracle —
//! one retained window per lease, no pins, patches, reconciliation or
//! scheduling — that only proves the seam is drivable. It is not a core.

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::time::Duration;

use crate::workspace_browser::contract::{
    AckDecision, AckRefusal, CompletenessBasis, DeliveryWatermark, DirectoryBinding, NativeEntry,
    NativeOwner, RequestSequenceDecision, StatusDeliveryState, StatusRefusal, Tick,
    classify_request_sequence, validate_ack, validate_patch_base, validate_status_target,
};
use crate::workspace_browser::wire::{
    BrowserAckRequest, BrowserAdvanceIntent, BrowserAdvanceRequest, BrowserCalibrationMode,
    BrowserCommandReceipt, BrowserCommandRefusal, BrowserCompletenessBasis, BrowserCoverage,
    BrowserCoverageScope, BrowserDirectoryRef, BrowserDisplayId, BrowserEntry, BrowserEvent,
    BrowserEventBody, BrowserFreshness, BrowserFreshnessState, BrowserLeaseId, BrowserLimitReason,
    BrowserName, BrowserNavigation, BrowserObserveRequest, BrowserProgress, BrowserProjectionMode,
    BrowserReceiptOutcome, BrowserRecognition, BrowserReleaseRequest, BrowserRelocation,
    BrowserResetReason, BrowserResetRequest, BrowserResetRequired, BrowserRootId, BrowserRootState,
    BrowserSnapshot, BrowserSnapshotId, BrowserSnapshotWindow, BrowserTraversal, BrowserViewRef,
    BrowserViewStatus, BrowserViewVersion, MAX_BROWSER_SEQUENCE,
};

use super::clock::SimClock;
use super::driver::SimContinuation;
use super::env::SimEnv;
use super::run::{OperationRun, RunPlan};
use super::source::SimSource;

/// Work a browser could not finish because it waits on the harness.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Quiescence {
    /// Operations neither settled nor quarantined (parked on holds, clock or consumer).
    pub pending_operations: usize,
}

/// Retained state the properties compare against input size and policy (B01).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct BrowserFootprint {
    pub leases: usize,
    pub resident_entries: usize,
    pub pinned_entries: usize,
    pub directories: usize,
    pub cursors: usize,
    pub retained_bytes: u64,
    pub unacknowledged_events: usize,
}

/// The harness view of a browser under test (WP2's core in stage two).
///
/// Commands take wire roots and return the receipt a Host facade would;
/// `owner` is the native calling context (Window and document epoch), never
/// request data. `drive` runs accepted native work (preparation, batches,
/// probes, settlement, delivery) until it settles or parks on the harness:
/// a hold, the clock, or an unacknowledged consumer. `take_events` drains
/// that owner's bounded event channel in order. The browser shares the
/// harness `SimClock`, `SimEnv` accounts and Drivers it was built with.
pub(crate) trait BrowserUnderTest {
    fn clock(&self) -> &SimClock;
    fn observe(
        &mut self,
        owner: &NativeOwner,
        request: BrowserObserveRequest,
    ) -> BrowserCommandReceipt;
    fn advance(
        &mut self,
        owner: &NativeOwner,
        request: BrowserAdvanceRequest,
    ) -> BrowserCommandReceipt;
    fn release(
        &mut self,
        owner: &NativeOwner,
        request: BrowserReleaseRequest,
    ) -> BrowserCommandReceipt;
    fn ack(&mut self, owner: &NativeOwner, request: BrowserAckRequest) -> BrowserCommandReceipt;
    fn reset(&mut self, owner: &NativeOwner, request: BrowserResetRequest)
    -> BrowserCommandReceipt;
    /// Document replacement or Window retirement: every lease of `owner`
    /// retires and later commands from it return OwnerEpochGone.
    fn retire_owner(&mut self, owner: &NativeOwner);
    fn drive(&mut self) -> impl Future<Output = Quiescence>;
    fn take_events(&mut self, owner: &NativeOwner) -> Vec<BrowserEvent>;
    fn footprint(&self) -> BrowserFootprint;

    /// Moves the shared clock; the browser observes it at its next check.
    fn advance_clock(&mut self, by: Duration) -> Tick {
        self.clock().advance(by)
    }
}

/// What a receipt window says about an incoming command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Admission {
    /// A new, next-in-order command: execute it, then `record`.
    Accept,
    /// Replay or refusal; the command must not execute.
    Answer(BrowserCommandReceipt),
}

/// Bounded receipts plus a constant-space high-water mark for one owner
/// document (complete design §9, B10). Evicted sequences expire; they are
/// never re-executed.
#[derive(Clone, Debug)]
pub(crate) struct ReceiptWindow {
    capacity: usize,
    high_water: u64,
    retained: VecDeque<(u64, String, BrowserCommandReceipt)>,
}

impl ReceiptWindow {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            high_water: 0,
            retained: VecDeque::new(),
        }
    }

    pub(crate) fn high_water(&self) -> u64 {
        self.high_water
    }

    pub(crate) fn retained(&self) -> usize {
        self.retained.len()
    }

    /// `canonical` is the complete request including its command kind.
    pub(crate) fn admit(&self, sequence: u64, canonical: &str) -> Admission {
        if sequence == 0 {
            return Admission::Answer(BrowserCommandReceipt::for_request(
                0,
                BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::InvalidRequest,
                },
            ));
        }
        let retained = self
            .retained
            .iter()
            .find(|(retained, _, _)| *retained == sequence);
        let decision = classify_request_sequence(
            self.high_water,
            sequence,
            retained.map(|(_, payload, _)| payload == canonical),
        );
        match (decision, retained) {
            (RequestSequenceDecision::Accept, _) => Admission::Accept,
            (RequestSequenceDecision::Replay, Some((_, _, receipt))) => {
                Admission::Answer(receipt.clone())
            }
            (decision, _) => Admission::Answer(BrowserCommandReceipt::for_request(
                sequence,
                BrowserReceiptOutcome::Refused {
                    refusal: decision
                        .refusal()
                        .unwrap_or(BrowserCommandRefusal::InvalidRequest),
                },
            )),
        }
    }

    /// Records an accepted command's receipt; it occupies its sequence even
    /// when the command itself was refused.
    pub(crate) fn record(
        &mut self,
        sequence: u64,
        canonical: String,
        receipt: BrowserCommandReceipt,
    ) {
        self.high_water = self.high_water.max(sequence);
        self.retained.push_back((sequence, canonical, receipt));
        while self.retained.len() > self.capacity {
            self.retained.pop_front();
        }
    }
}

/// A delivery-rule breach the reference consumer refused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ConsumerViolation {
    ForeignLease,
    EpochStart { epoch: u64, sequence: u64 },
    SequenceGap { expected: u64, got: u64 },
    PatchBase { base: u64, applied: u64 },
    StatusTarget(StatusRefusal),
    SnapshotOutsideTransaction,
    SnapshotOrder,
    SnapshotTotals,
    WindowIdentity,
}

#[derive(Debug)]
struct Staging {
    id: BrowserSnapshotId,
    total_rows: u32,
    chunks: u32,
    next: u32,
    rows: Vec<BrowserEntry>,
    status: BrowserViewStatus,
}

/// The reference WebView consumer of one lease.
#[derive(Debug)]
pub(crate) struct SimWebView {
    lease: BrowserLeaseId,
    epoch: u64,
    applied: u64,
    committed: Option<BrowserViewVersion>,
    staging: Option<Staging>,
    window: Vec<BrowserEntry>,
    status: Option<BrowserViewStatus>,
    acknowledgeable: Option<u64>,
    acknowledged: u64,
    reset: Option<BrowserResetRequired>,
    stale: usize,
}

fn unique_ids(entries: &[BrowserEntry]) -> bool {
    let mut seen = HashSet::new();
    entries
        .iter()
        .all(|entry| seen.insert(entry.display_id.0.as_str()))
}

impl SimWebView {
    pub(crate) fn new(view: &BrowserViewRef) -> Self {
        Self {
            lease: view.lease.clone(),
            epoch: view.epoch,
            applied: 0,
            committed: None,
            staging: None,
            window: Vec::new(),
            status: None,
            acknowledgeable: None,
            acknowledged: 0,
            reset: None,
            stale: 0,
        }
    }

    pub(crate) fn view(&self) -> BrowserViewRef {
        BrowserViewRef {
            lease: self.lease.clone(),
            epoch: self.epoch,
        }
    }

    pub(crate) fn window(&self) -> &[BrowserEntry] {
        &self.window
    }

    pub(crate) fn status(&self) -> Option<&BrowserViewStatus> {
        self.status.as_ref()
    }

    pub(crate) fn committed(&self) -> Option<BrowserViewVersion> {
        self.committed
    }

    pub(crate) fn applied(&self) -> u64 {
        self.applied
    }

    pub(crate) fn in_snapshot(&self) -> bool {
        self.staging.is_some()
    }

    pub(crate) fn reset_latched(&self) -> Option<&BrowserResetRequired> {
        self.reset.as_ref()
    }

    /// Old-epoch events dropped after a reset.
    pub(crate) fn stale_events(&self) -> usize {
        self.stale
    }

    fn commit(&mut self, sequence: u64) {
        self.committed = Some(BrowserViewVersion {
            epoch: self.epoch,
            sequence,
        });
        self.acknowledgeable = Some(sequence);
    }

    /// Applies one event or refuses it without changing the projection.
    pub(crate) fn apply(&mut self, event: &BrowserEvent) -> Result<(), ConsumerViolation> {
        if event.lease != self.lease {
            return Err(ConsumerViolation::ForeignLease);
        }
        if event.epoch < self.epoch {
            self.stale += 1;
            return Ok(());
        }
        if event.epoch > self.epoch {
            if event.sequence != 1 {
                return Err(ConsumerViolation::EpochStart {
                    epoch: event.epoch,
                    sequence: event.sequence,
                });
            }
            // A new epoch replaces the window; the old view stays committed
            // (and its Status valid) until the new snapshot commits.
            self.epoch = event.epoch;
            self.applied = 0;
            self.staging = None;
            self.acknowledgeable = None;
            self.acknowledged = 0;
            self.reset = None;
        }
        if self.applied.checked_add(1) != Some(event.sequence) {
            return Err(ConsumerViolation::SequenceGap {
                expected: self.applied.saturating_add(1),
                got: event.sequence,
            });
        }
        match &event.body {
            BrowserEventBody::Snapshot { snapshot } => {
                self.apply_snapshot(snapshot, event.sequence)?
            }
            BrowserEventBody::Patch { patch } => {
                if !validate_patch_base(
                    self.epoch,
                    self.applied,
                    event.epoch,
                    patch.base_sequence,
                    event.sequence,
                ) {
                    return Err(ConsumerViolation::PatchBase {
                        base: patch.base_sequence,
                        applied: self.applied,
                    });
                }
                if self.staging.is_some() {
                    return Err(ConsumerViolation::SnapshotOutsideTransaction);
                }
                let mut window = self.window.clone();
                window.retain(|entry| {
                    !patch
                        .removals
                        .iter()
                        .any(|removal| removal.display_id == entry.display_id)
                });
                for upsert in &patch.upserts {
                    match window
                        .iter_mut()
                        .find(|entry| entry.display_id == upsert.display_id)
                    {
                        Some(entry) => *entry = upsert.clone(),
                        None => window.push(upsert.clone()),
                    }
                }
                let mut ordered = Vec::with_capacity(patch.order.len());
                for id in &patch.order {
                    let entry = window
                        .iter()
                        .find(|entry| &entry.display_id == id)
                        .ok_or(ConsumerViolation::WindowIdentity)?;
                    ordered.push(entry.clone());
                }
                if ordered.len() != window.len() || !unique_ids(&ordered) {
                    return Err(ConsumerViolation::WindowIdentity);
                }
                self.window = ordered;
                self.status = Some(patch.status.clone());
                self.commit(event.sequence);
            }
            BrowserEventBody::Status { status } => {
                validate_status_target(
                    StatusDeliveryState {
                        stream_epoch: self.epoch,
                        last_event: self.applied,
                        committed_view: self.committed,
                    },
                    event.epoch,
                    event.sequence,
                    status.committed_view,
                )
                .map_err(ConsumerViolation::StatusTarget)?;
                self.status = Some(status.state.clone());
            }
            BrowserEventBody::ResetRequired { reset } => {
                // Latched once; repeated requests are not queued.
                self.reset.get_or_insert_with(|| reset.clone());
            }
        }
        self.applied = event.sequence;
        Ok(())
    }

    fn apply_snapshot(
        &mut self,
        snapshot: &BrowserSnapshot,
        sequence: u64,
    ) -> Result<(), ConsumerViolation> {
        match snapshot {
            BrowserSnapshot::Complete { window } => {
                if self.staging.is_some() {
                    return Err(ConsumerViolation::SnapshotOutsideTransaction);
                }
                if !unique_ids(&window.entries) {
                    return Err(ConsumerViolation::WindowIdentity);
                }
                self.window = window.entries.clone();
                self.status = Some(window.status.clone());
                self.commit(sequence);
            }
            BrowserSnapshot::Begin {
                snapshot_id,
                total_rows,
                chunks,
                status,
                ..
            } => {
                if self.staging.is_some() {
                    return Err(ConsumerViolation::SnapshotOutsideTransaction);
                }
                self.staging = Some(Staging {
                    id: snapshot_id.clone(),
                    total_rows: *total_rows,
                    chunks: *chunks,
                    next: 0,
                    rows: Vec::new(),
                    status: status.clone(),
                });
            }
            BrowserSnapshot::Chunk {
                snapshot_id,
                ordinal,
                entries,
            } => {
                let staging = self
                    .staging
                    .as_mut()
                    .filter(|staging| &staging.id == snapshot_id)
                    .ok_or(ConsumerViolation::SnapshotOutsideTransaction)?;
                if *ordinal != staging.next || staging.next >= staging.chunks {
                    return Err(ConsumerViolation::SnapshotOrder);
                }
                if staging.rows.len() + entries.len() > staging.total_rows as usize {
                    return Err(ConsumerViolation::SnapshotTotals);
                }
                staging.next += 1;
                staging.rows.extend(entries.iter().cloned());
            }
            BrowserSnapshot::End { snapshot_id } => {
                let staging = self
                    .staging
                    .take()
                    .filter(|staging| &staging.id == snapshot_id)
                    .ok_or(ConsumerViolation::SnapshotOutsideTransaction)?;
                if staging.next != staging.chunks
                    || staging.rows.len() != staging.total_rows as usize
                {
                    return Err(ConsumerViolation::SnapshotTotals);
                }
                if !unique_ids(&staging.rows) {
                    return Err(ConsumerViolation::WindowIdentity);
                }
                self.window = staging.rows;
                self.status = Some(staging.status);
                self.commit(sequence);
            }
            BrowserSnapshot::Aborted { snapshot_id, .. } => {
                self.staging
                    .take()
                    .filter(|staging| &staging.id == snapshot_id)
                    .ok_or(ConsumerViolation::SnapshotOutsideTransaction)?;
            }
        }
        Ok(())
    }

    /// The ACK the reducer would send after applying the latest boundary.
    pub(crate) fn ack(&mut self, request_sequence: u64) -> Option<BrowserAckRequest> {
        let sequence = self
            .acknowledgeable
            .filter(|sequence| *sequence > self.acknowledged)?;
        self.acknowledged = sequence;
        Some(BrowserAckRequest {
            request_sequence,
            view: self.view(),
            sequence,
        })
    }

    pub(crate) fn reset_request(
        &self,
        request_sequence: u64,
        reason: BrowserResetReason,
    ) -> BrowserResetRequest {
        BrowserResetRequest {
            request_sequence,
            view: self.view(),
            last_applied_sequence: self.applied,
            reason,
            reset_id: self.reset.as_ref().map(|reset| reset.reset_id.clone()),
        }
    }
}

/// Maps a native completeness basis onto its wire form for a queried directory.
pub(crate) fn wire_basis(basis: CompletenessBasis) -> BrowserCompletenessBasis {
    match basis {
        CompletenessBasis::Qualified { profile, .. } => BrowserCompletenessBasis::Qualified {
            profile,
            scope: BrowserCoverageScope::QueriedDirectory,
        },
        CompletenessBasis::ServerReported => BrowserCompletenessBasis::ServerReported,
        CompletenessBasis::KnownTruncated => BrowserCompletenessBasis::KnownTruncated,
        CompletenessBasis::Unknown => BrowserCompletenessBasis::Unknown,
    }
}

/// A wire row for a native entry: lossy display, complete raw hex.
pub(crate) fn wire_entry(display_id: String, entry: &NativeEntry) -> BrowserEntry {
    let raw = entry.key.name.bytes();
    BrowserEntry {
        display_id: BrowserDisplayId(display_id),
        projection_anchor: None,
        name: BrowserName {
            display: String::from_utf8_lossy(raw).into_owned(),
            raw_hex: hex::encode(raw),
        },
        facet: entry.key.facet,
        kind: entry.kind,
        observation_generation: 1,
        directory_binding_epoch: None,
        size: entry.size,
        modified: entry.modified.clone(),
        etag: entry.etag.clone(),
        recognition: BrowserRecognition::Unknown,
    }
}

/// One Root the reference browser serves.
pub(crate) struct ReferenceRoot {
    pub id: BrowserRootId,
    pub source: SimSource,
}

struct ReferenceLease {
    owner: NativeOwner,
    id: BrowserLeaseId,
    root: usize,
    binding: DirectoryBinding,
    window_rows: usize,
    delivery: DeliveryWatermark,
    boundaries: Vec<u64>,
    window: Vec<BrowserEntry>,
    status: Option<BrowserViewStatus>,
    listed: bool,
}

struct OwnerState {
    owner: NativeOwner,
    retired: bool,
    receipts: ReceiptWindow,
}

/// Minimal oracle implementing `BrowserUnderTest` (see the module docs).
pub(crate) struct ReferenceBrowser {
    env: SimEnv,
    roots: Vec<ReferenceRoot>,
    owners: Vec<OwnerState>,
    leases: Vec<ReferenceLease>,
    events: Vec<(NativeOwner, BrowserEvent)>,
    next_lease: u64,
    receipt_capacity: usize,
}

fn canonical<T: serde::Serialize>(kind: &str, request: &T) -> String {
    format!(
        "{kind}:{}",
        serde_json::to_string(request).unwrap_or_default()
    )
}

impl ReferenceBrowser {
    pub(crate) fn new(env: &SimEnv, roots: Vec<ReferenceRoot>, receipt_capacity: usize) -> Self {
        Self {
            env: env.clone(),
            roots,
            owners: Vec::new(),
            leases: Vec::new(),
            events: Vec::new(),
            next_lease: 0,
            receipt_capacity,
        }
    }

    fn owner_state(&mut self, owner: &NativeOwner) -> &mut OwnerState {
        let index = match self.owners.iter().position(|state| state.owner == *owner) {
            Some(index) => index,
            None => {
                self.owners.push(OwnerState {
                    owner: owner.clone(),
                    retired: false,
                    receipts: ReceiptWindow::new(self.receipt_capacity),
                });
                self.owners.len() - 1
            }
        };
        &mut self.owners[index]
    }

    /// Owner validity first, then the sequence window.
    fn admit(
        &mut self,
        owner: &NativeOwner,
        sequence: u64,
        canonical: &str,
    ) -> Option<BrowserCommandReceipt> {
        if sequence > MAX_BROWSER_SEQUENCE {
            return Some(BrowserCommandReceipt::SequenceExhausted {});
        }
        let state = self.owner_state(owner);
        if state.retired {
            return Some(BrowserCommandReceipt::for_request(
                sequence,
                BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::OwnerEpochGone,
                },
            ));
        }
        match state.receipts.admit(sequence, canonical) {
            Admission::Accept => None,
            Admission::Answer(receipt) => Some(receipt),
        }
    }

    fn settle(
        &mut self,
        owner: &NativeOwner,
        sequence: u64,
        canonical: String,
        outcome: BrowserReceiptOutcome,
    ) -> BrowserCommandReceipt {
        let receipt = BrowserCommandReceipt::for_request(sequence, outcome);
        self.owner_state(owner)
            .receipts
            .record(sequence, canonical, receipt.clone());
        receipt
    }

    fn lease_index(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<usize, BrowserCommandRefusal> {
        let index = self
            .leases
            .iter()
            .position(|lease| lease.id == view.lease)
            .ok_or(BrowserCommandRefusal::UnknownLease)?;
        let lease = &self.leases[index];
        if lease.owner != *owner {
            return Err(BrowserCommandRefusal::WrongOwner);
        }
        if lease.delivery.epoch != view.epoch {
            return Err(BrowserCommandRefusal::StaleViewEpoch);
        }
        Ok(index)
    }

    fn open(
        &mut self,
        owner: &NativeOwner,
        request: &BrowserObserveRequest,
    ) -> Result<BrowserViewRef, BrowserCommandRefusal> {
        request.validate()?;
        if request.existing.is_some() || request.directory != BrowserDirectoryRef::Root {
            return Err(BrowserCommandRefusal::UnsupportedProjection);
        }
        let root = self
            .roots
            .iter()
            .position(|root| root.id == request.root)
            .ok_or(BrowserCommandRefusal::InvalidRequest)?;
        self.next_lease += 1;
        let id = BrowserLeaseId(format!("lease-{}", self.next_lease));
        let binding = self.roots[root]
            .source
            .driver
            .binding(owner.clone(), &request.root.0, &[]);
        self.leases.push(ReferenceLease {
            owner: owner.clone(),
            id: id.clone(),
            root,
            binding,
            window_rows: request.window_rows as usize,
            delivery: DeliveryWatermark {
                epoch: 1,
                last_sent: 0,
                acknowledged: 0,
                last_acknowledgeable: 0,
            },
            boundaries: Vec::new(),
            window: Vec::new(),
            status: None,
            listed: false,
        });
        Ok(BrowserViewRef {
            lease: id,
            epoch: 1,
        })
    }

    /// Sends the retained window as one Complete snapshot (an atomic boundary).
    fn send_window(&mut self, index: usize) {
        let lease = &mut self.leases[index];
        let Some(status) = lease.status.clone() else {
            return;
        };
        let sequence = lease.delivery.last_sent + 1;
        lease.delivery.last_sent = sequence;
        lease.delivery.last_acknowledgeable = sequence;
        lease.boundaries.push(sequence);
        let event = BrowserEvent {
            lease: lease.id.clone(),
            epoch: lease.delivery.epoch,
            sequence,
            body: BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete {
                    window: BrowserSnapshotWindow {
                        entries: lease.window.clone(),
                        status,
                    },
                },
            },
        };
        self.events.push((lease.owner.clone(), event));
    }

    fn status_of(
        &self,
        root: usize,
        run: &OperationRun<SimContinuation>,
        observed: u64,
    ) -> BrowserViewStatus {
        let profile = self.roots[root].source.driver.profile();
        let traits = run.traits.clone().unwrap_or_else(|| profile.traits.clone());
        let end = run.end();
        let traversal = match end.and_then(|end| end.completed_basis()) {
            Some(basis) => BrowserTraversal::CompletedTraversal {
                basis: wire_basis(basis),
            },
            None => BrowserTraversal::Partial {
                reason: run
                    .failure()
                    .and_then(|failure| failure.limiting_axis)
                    .unwrap_or(BrowserLimitReason::SourceFailure),
                restart_required: true,
            },
        };
        let omissions = end.map(|end| end.omissions).unwrap_or_default();
        BrowserViewStatus {
            root: BrowserRootState::Active,
            coverage: BrowserCoverage {
                scope: BrowserCoverageScope::QueriedDirectory,
                traversal,
                progress: BrowserProgress::Available,
                observed_entries: observed,
                unrepresentable_entries: omissions.unrepresentable,
                client_skipped_entries: omissions.client_skipped,
                server_skipped_entries: omissions.server_skipped,
            },
            freshness: BrowserFreshness {
                state: BrowserFreshnessState::Observed,
                last_calibration: None,
                lease_acquisition: profile.acquisition,
                calibration_mode: BrowserCalibrationMode::ExplicitAndManualOnly,
            },
            navigation: BrowserNavigation {
                mode: BrowserProjectionMode::ResidentWindow,
                relocation: BrowserRelocation::RetainedOnly,
                comparator: profile.comparator(),
                capability_epoch: traits.epoch.0,
                qualification: traits.enumeration.qualification.clone(),
                next: None,
                anchor: None,
            },
        }
    }
}

impl BrowserUnderTest for ReferenceBrowser {
    fn clock(&self) -> &SimClock {
        self.env.clock()
    }

    fn observe(
        &mut self,
        owner: &NativeOwner,
        request: BrowserObserveRequest,
    ) -> BrowserCommandReceipt {
        let canonical = canonical("observe", &request);
        if let Some(receipt) = self.admit(owner, request.request_sequence, &canonical) {
            return receipt;
        }
        let outcome = match self.open(owner, &request) {
            Ok(view) => BrowserReceiptOutcome::Observed { view },
            Err(refusal) => BrowserReceiptOutcome::Refused { refusal },
        };
        self.settle(owner, request.request_sequence, canonical, outcome)
    }

    fn advance(
        &mut self,
        owner: &NativeOwner,
        request: BrowserAdvanceRequest,
    ) -> BrowserCommandReceipt {
        let canonical = canonical("advance", &request);
        if let Some(receipt) = self.admit(owner, request.request_sequence, &canonical) {
            return receipt;
        }
        // One retained window: no cursor or anchor is ever issued.
        let refusal = match request
            .validate()
            .and_then(|()| self.lease_index(owner, &request.view))
        {
            Err(refusal) => refusal,
            Ok(_) => match request.intent {
                BrowserAdvanceIntent::Next { .. } => BrowserCommandRefusal::InvalidCursor,
                BrowserAdvanceIntent::AtAnchor { .. } => BrowserCommandRefusal::AnchorEvicted {
                    relocation: BrowserRelocation::RetainedOnly,
                },
            },
        };
        self.settle(
            owner,
            request.request_sequence,
            canonical,
            BrowserReceiptOutcome::Refused { refusal },
        )
    }

    fn release(
        &mut self,
        owner: &NativeOwner,
        request: BrowserReleaseRequest,
    ) -> BrowserCommandReceipt {
        let canonical = canonical("release", &request);
        if let Some(receipt) = self.admit(owner, request.request_sequence, &canonical) {
            return receipt;
        }
        let outcome = match request
            .validate()
            .and_then(|()| self.lease_index(owner, &request.view))
        {
            Ok(index) => {
                self.leases.remove(index);
                BrowserReceiptOutcome::Released
            }
            Err(refusal) => BrowserReceiptOutcome::Refused { refusal },
        };
        self.settle(owner, request.request_sequence, canonical, outcome)
    }

    fn ack(&mut self, owner: &NativeOwner, request: BrowserAckRequest) -> BrowserCommandReceipt {
        let canonical = canonical("ack", &request);
        if let Some(receipt) = self.admit(owner, request.request_sequence, &canonical) {
            return receipt;
        }
        let outcome = match request
            .validate()
            .and_then(|()| self.lease_index(owner, &request.view))
        {
            Err(refusal) => BrowserReceiptOutcome::Refused { refusal },
            Ok(index) => {
                let lease = &mut self.leases[index];
                match validate_ack(
                    lease.delivery,
                    request.view.epoch,
                    request.sequence,
                    &lease.boundaries,
                ) {
                    AckDecision::AdvanceTo(sequence) => {
                        lease.delivery.acknowledged = sequence;
                        lease.boundaries.retain(|boundary| *boundary > sequence);
                        BrowserReceiptOutcome::Acknowledged {
                            view: request.view.clone(),
                            sequence,
                        }
                    }
                    AckDecision::Duplicate => BrowserReceiptOutcome::Acknowledged {
                        view: request.view.clone(),
                        sequence: request.sequence,
                    },
                    AckDecision::Refuse(refusal) => BrowserReceiptOutcome::Refused {
                        refusal: match refusal {
                            AckRefusal::BeyondLastSent => BrowserCommandRefusal::AckBeyondLastSent,
                            AckRefusal::IncompleteSnapshot => {
                                BrowserCommandRefusal::SnapshotIncomplete
                            }
                            AckRefusal::EpochMismatch => BrowserCommandRefusal::StaleViewEpoch,
                            AckRefusal::InvalidWatermark => BrowserCommandRefusal::InvalidRequest,
                        },
                    },
                }
            }
        };
        self.settle(owner, request.request_sequence, canonical, outcome)
    }

    fn reset(
        &mut self,
        owner: &NativeOwner,
        request: BrowserResetRequest,
    ) -> BrowserCommandReceipt {
        let canonical = canonical("reset", &request);
        if let Some(receipt) = self.admit(owner, request.request_sequence, &canonical) {
            return receipt;
        }
        let outcome = match request
            .validate()
            .and_then(|()| self.lease_index(owner, &request.view))
        {
            Err(refusal) => BrowserReceiptOutcome::Refused { refusal },
            Ok(index) => {
                // A projection reset re-sends the retained window in a new
                // epoch; it does not restart the listing.
                let lease = &mut self.leases[index];
                let epoch = lease.delivery.epoch + 1;
                lease.delivery = DeliveryWatermark {
                    epoch,
                    last_sent: 0,
                    acknowledged: 0,
                    last_acknowledgeable: 0,
                };
                lease.boundaries.clear();
                let view = BrowserViewRef {
                    lease: lease.id.clone(),
                    epoch,
                };
                self.send_window(index);
                BrowserReceiptOutcome::ResetAccepted { view }
            }
        };
        self.settle(owner, request.request_sequence, canonical, outcome)
    }

    fn retire_owner(&mut self, owner: &NativeOwner) {
        self.owner_state(owner).retired = true;
        self.leases.retain(|lease| lease.owner != *owner);
        self.events.retain(|(target, _)| target != owner);
    }

    async fn drive(&mut self) -> Quiescence {
        let pending: Vec<usize> = (0..self.leases.len())
            .filter(|index| !self.leases[*index].listed)
            .collect();
        for index in pending {
            let (root, binding, rows) = {
                let lease = &self.leases[index];
                (lease.root, lease.binding.clone(), lease.window_rows)
            };
            let source = self.roots[root].source.clone();
            let run = source.list(&binding, &RunPlan::listing(rows)).await;
            let observed = run.entries().count() as u64;
            let window: Vec<BrowserEntry> = run
                .entries()
                .take(rows)
                .enumerate()
                .map(|(row, entry)| wire_entry(format!("e{row}"), entry))
                .collect();
            let status = self.status_of(root, &run, observed);
            let lease = &mut self.leases[index];
            lease.window = window;
            lease.status = Some(status);
            lease.listed = true;
            self.send_window(index);
        }
        Quiescence::default()
    }

    fn take_events(&mut self, owner: &NativeOwner) -> Vec<BrowserEvent> {
        let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.events)
            .into_iter()
            .partition(|(target, _)| target == owner);
        self.events = kept;
        taken.into_iter().map(|(_, event)| event).collect()
    }

    fn footprint(&self) -> BrowserFootprint {
        BrowserFootprint {
            leases: self.leases.len(),
            resident_entries: self.leases.iter().map(|lease| lease.window.len()).sum(),
            pinned_entries: 0,
            directories: self.leases.len(),
            cursors: 0,
            retained_bytes: self
                .leases
                .iter()
                .flat_map(|lease| lease.window.iter())
                .map(|entry| entry.name.raw_hex.len() as u64 / 2)
                .sum(),
            unacknowledged_events: self
                .leases
                .iter()
                .map(|lease| (lease.delivery.last_sent - lease.delivery.acknowledged) as usize)
                .sum(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::sim::env::sim_owner;
    use crate::workspace_browser::sim::exec::block_on;
    use crate::workspace_browser::sim::namespace::LookupBehavior;
    use crate::workspace_browser::sim::profile::{SimSourceProfile, StreamFlavor};
    use crate::workspace_browser::wire::{
        BrowserActivationIntent, BrowserFreshnessDemand, BrowserInterest, BrowserPatch,
        BrowserPins, BrowserQuery, BrowserSort, BrowserStatus, BrowserViewCursor,
    };

    fn observe(sequence: u64, rows: u32) -> BrowserObserveRequest {
        BrowserObserveRequest {
            request_sequence: sequence,
            existing: None,
            root: BrowserRootId("root".into()),
            directory: BrowserDirectoryRef::Root,
            interest: BrowserInterest::VisibleDirectory,
            activation: BrowserActivationIntent::ActivateForBrowsing,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::CachedAllowed,
            window_rows: rows,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        }
    }

    fn outcome(receipt: &BrowserCommandReceipt) -> &BrowserReceiptOutcome {
        match receipt {
            BrowserCommandReceipt::Sequenced { outcome, .. } => outcome,
            BrowserCommandReceipt::SequenceExhausted {} => panic!("unexpected exhaustion"),
        }
    }

    fn refusal(receipt: &BrowserCommandReceipt) -> BrowserCommandRefusal {
        match outcome(receipt) {
            BrowserReceiptOutcome::Refused { refusal } => refusal.clone(),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn browser(entries: usize, capacity: usize) -> (SimEnv, ReferenceBrowser) {
        let env = SimEnv::new(41);
        let source = SimSource::new(
            &env,
            SimSourceProfile::non_resumable_stream(StreamFlavor::Local),
            LookupBehavior::ByteExact,
        );
        source
            .namespace
            .populate_files(
                &[],
                (0..entries as u32).map(|index| index.to_be_bytes().to_vec()),
                1,
            )
            .unwrap();
        let roots = vec![ReferenceRoot {
            id: BrowserRootId("root".into()),
            source,
        }];
        (env.clone(), ReferenceBrowser::new(&env, roots, capacity))
    }

    #[test]
    fn the_reference_browser_drives_the_seam_end_to_end() {
        let (env, mut browser) = browser(300, 8);
        let owner = sim_owner(1, 1);
        let receipt = browser.observe(&owner, observe(1, 10));
        let BrowserReceiptOutcome::Observed { view } = outcome(&receipt).clone() else {
            panic!("observed");
        };
        // Identical retry replays; a different payload or skipped sequence refuses.
        assert_eq!(browser.observe(&owner, observe(1, 10)), receipt);
        assert_eq!(
            refusal(&browser.observe(&owner, observe(1, 11))),
            BrowserCommandRefusal::PayloadConflict
        );
        assert_eq!(
            refusal(&browser.observe(&owner, observe(3, 10))),
            BrowserCommandRefusal::SequenceOutOfOrder {
                expected_sequence: 2
            }
        );
        assert_eq!(
            browser.observe(&owner, observe(MAX_BROWSER_SEQUENCE + 1, 10)),
            BrowserCommandReceipt::SequenceExhausted {}
        );
        assert_eq!(
            block_on(browser.drive(), env.clock()),
            Quiescence::default()
        );
        let mut webview = SimWebView::new(&view);
        let events = browser.take_events(&owner);
        assert_eq!(events.len(), 1);
        for event in &events {
            webview.apply(event).unwrap();
        }
        assert_eq!(webview.window().len(), 10);
        let status = webview.status().unwrap();
        assert_eq!(status.coverage.observed_entries, 300);
        assert_eq!(
            status.coverage.traversal,
            BrowserTraversal::CompletedTraversal {
                basis: BrowserCompletenessBasis::ServerReported
            }
        );
        // Memory follows the window, not the directory (B01's shape).
        assert_eq!(browser.footprint().resident_entries, 10);
        let beyond = BrowserAckRequest {
            request_sequence: 2,
            view: view.clone(),
            sequence: 5,
        };
        assert_eq!(
            refusal(&browser.ack(&owner, beyond)),
            BrowserCommandRefusal::AckBeyondLastSent
        );
        let ack = webview
            .ack(3)
            .expect("the applied snapshot is acknowledgeable");
        assert!(matches!(
            outcome(&browser.ack(&owner, ack)),
            BrowserReceiptOutcome::Acknowledged { sequence: 1, .. }
        ));
        assert_eq!(browser.footprint().unacknowledged_events, 0);
        // Reset replaces the window in a new epoch without re-listing.
        let admitted = env.authority().operations().len();
        let reset = webview.reset_request(4, BrowserResetReason::SlowConsumer);
        let BrowserReceiptOutcome::ResetAccepted { view: reset_view } =
            outcome(&browser.reset(&owner, reset)).clone()
        else {
            panic!("reset accepted");
        };
        assert_eq!(reset_view.epoch, 2);
        for event in browser.take_events(&owner) {
            webview.apply(&event).unwrap();
        }
        assert_eq!(webview.view(), reset_view);
        assert_eq!(webview.window().len(), 10);
        assert_eq!(env.authority().operations().len(), admitted);
        let stale = BrowserAckRequest {
            request_sequence: 5,
            view: view.clone(),
            sequence: 1,
        };
        assert_eq!(
            refusal(&browser.ack(&owner, stale)),
            BrowserCommandRefusal::StaleViewEpoch
        );
        let other = sim_owner(2, 1);
        let release = BrowserReleaseRequest {
            request_sequence: 1,
            view: reset_view.clone(),
        };
        assert_eq!(
            refusal(&browser.release(&other, release)),
            BrowserCommandRefusal::WrongOwner
        );
        let advance = BrowserAdvanceRequest {
            request_sequence: 6,
            view: reset_view.clone(),
            intent: BrowserAdvanceIntent::Next {
                cursor: BrowserViewCursor("none".into()),
            },
        };
        assert_eq!(
            refusal(&browser.advance(&owner, advance)),
            BrowserCommandRefusal::InvalidCursor
        );
        // Document replacement retires every lease of the old document.
        browser.retire_owner(&owner);
        assert_eq!(
            refusal(&browser.observe(&owner, observe(7, 10))),
            BrowserCommandRefusal::OwnerEpochGone
        );
        assert_eq!(browser.footprint().leases, 0);
        let reloaded = sim_owner(1, 2);
        assert!(matches!(
            outcome(&browser.observe(&reloaded, observe(1, 10))),
            BrowserReceiptOutcome::Observed { .. }
        ));
    }

    #[test]
    fn evicted_receipts_expire_instead_of_recreating_leases() {
        let (_env, mut browser) = browser(3, 2);
        let owner = sim_owner(1, 1);
        for sequence in 1..=4 {
            assert!(matches!(
                outcome(&browser.observe(&owner, observe(sequence, 5))),
                BrowserReceiptOutcome::Observed { .. }
            ));
        }
        assert_eq!(browser.footprint().leases, 4);
        assert_eq!(
            refusal(&browser.observe(&owner, observe(1, 5))),
            BrowserCommandRefusal::RetryWindowExpired
        );
        assert_eq!(browser.footprint().leases, 4, "no lease is recreated");
    }

    fn status_body(
        committed: Option<BrowserViewVersion>,
        template: &BrowserViewStatus,
    ) -> BrowserEventBody {
        BrowserEventBody::Status {
            status: BrowserStatus {
                committed_view: committed,
                state: template.clone(),
            },
        }
    }

    #[test]
    fn the_reference_consumer_refuses_gaps_bad_bases_stale_status_and_partial_snapshots() {
        let (env, mut browser) = browser(4, 8);
        let owner = sim_owner(1, 1);
        let BrowserReceiptOutcome::Observed { view } =
            outcome(&browser.observe(&owner, observe(1, 10))).clone()
        else {
            panic!("observed");
        };
        block_on(browser.drive(), env.clock());
        let snapshot = browser.take_events(&owner).remove(0);
        let BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { window },
        } = &snapshot.body
        else {
            panic!("complete snapshot");
        };
        let status = window.status.clone();
        let event = |sequence: u64, body: BrowserEventBody| BrowserEvent {
            lease: view.lease.clone(),
            epoch: 1,
            sequence,
            body,
        };
        let mut webview = SimWebView::new(&view);
        assert_eq!(
            webview.apply(&event(2, status_body(None, &status))),
            Err(ConsumerViolation::SequenceGap {
                expected: 1,
                got: 2
            })
        );
        webview.apply(&snapshot).unwrap();
        let committed = webview.committed();
        assert_eq!(
            webview.apply(&event(2, status_body(None, &status))),
            Err(ConsumerViolation::StatusTarget(
                StatusRefusal::WrongCommittedView
            ))
        );
        webview
            .apply(&event(2, status_body(committed, &status)))
            .unwrap();
        let order: Vec<BrowserDisplayId> = window
            .entries
            .iter()
            .map(|entry| entry.display_id.clone())
            .collect();
        let patch = |base: u64| BrowserEventBody::Patch {
            patch: BrowserPatch {
                base_sequence: base,
                upserts: vec![],
                removals: vec![],
                order: order.clone(),
                status: status.clone(),
            },
        };
        assert_eq!(
            webview.apply(&event(3, patch(1))),
            Err(ConsumerViolation::PatchBase {
                base: 1,
                applied: 2
            })
        );
        webview.apply(&event(3, patch(2))).unwrap();
        // A segmented snapshot offers no ACK until End commits it.
        let id = BrowserSnapshotId("s1".into());
        let begin = BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Begin {
                snapshot_id: id.clone(),
                total_rows: window.entries.len() as u32,
                total_encoded_bytes: 0,
                chunks: 2,
                status: status.clone(),
            },
        };
        assert!(webview.ack(10).is_some(), "the patch is a boundary");
        webview.apply(&event(4, begin)).unwrap();
        let (first, second) = window.entries.split_at(2);
        let chunk = |ordinal: u32, entries: &[BrowserEntry]| BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Chunk {
                snapshot_id: id.clone(),
                ordinal,
                entries: entries.to_vec(),
            },
        };
        webview.apply(&event(5, chunk(0, first))).unwrap();
        assert!(webview.in_snapshot());
        assert!(webview.ack(11).is_none(), "no ACK mid-snapshot");
        assert_eq!(
            webview.apply(&event(6, chunk(2, second))),
            Err(ConsumerViolation::SnapshotOrder)
        );
        webview.apply(&event(6, chunk(1, second))).unwrap();
        let end = BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::End { snapshot_id: id },
        };
        webview.apply(&event(7, end)).unwrap();
        assert_eq!(webview.ack(12).map(|ack| ack.sequence), Some(7));
        assert_eq!(webview.window().len(), window.entries.len());
    }
}
