//! ACK-baseline delivery. One bounded transaction is outstanding per lease;
//! changes during it coalesce into a single latest target, never patch chains.
use super::contract::*;
use super::policy::{Policy, encoded_size, limited, next_id};
use super::wire::*;
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone)]
struct View {
    entries: Vec<BrowserEntry>,
    status: BrowserViewStatus,
    removals: Vec<BrowserRemoval>,
}
struct Sent {
    sequence: u64,
    view: Arc<View>,
}
struct Snapshot {
    id: BrowserSnapshotId,
    view: Arc<View>,
    chunks: usize,
    bytes: usize,
    next: usize,
    begun: bool,
}
pub(crate) struct Delivery {
    pub view: BrowserViewRef,
    pub watermark: DeliveryWatermark,
    pub committed: Option<BrowserViewVersion>,
    acknowledged: Option<Arc<View>>,
    target: Option<Arc<View>>,
    sent: Option<Sent>,
    snapshot: Option<Snapshot>,
    latch: Option<BrowserResetRequired>,
    control_sent: bool,
    abort: Option<BrowserSnapshotId>,
    capacity: Option<BrowserFailure>,
    policy: Policy,
}
fn view_bytes(entries: &[BrowserEntry]) -> usize {
    std::mem::size_of_val(entries)
        + entries
            .iter()
            .map(|e| {
                e.name.display.capacity()
                    + e.name.raw_hex.capacity()
                    + e.display_id.0.capacity()
                    + e.projection_anchor.as_ref().map_or(0, |a| a.0.capacity())
                    + e.etag.as_ref().map_or(0, String::capacity)
            })
            .sum::<usize>()
}
impl Delivery {
    /// Native window records already owned by delivery retain the meaning of
    /// a sent cursor while a newer target is being built. No history map and
    /// no provider continuation is reconstructed from the opaque reference.
    fn retained_views(&self) -> impl Iterator<Item = &View> {
        self.acknowledged
            .iter()
            .map(Arc::as_ref)
            .chain(self.sent.iter().map(|sent| sent.view.as_ref()))
            .chain(self.snapshot.iter().map(|snapshot| snapshot.view.as_ref()))
            .chain(self.target.iter().map(Arc::as_ref))
    }
    pub fn next_boundary(&self, cursor: &BrowserViewCursor) -> Option<BrowserDisplayId> {
        self.retained_views()
            .find(|view| view.status.navigation.next.as_ref() == Some(cursor))
            .and_then(|view| view.entries.last())
            .map(|entry| entry.display_id.clone())
    }
    pub fn retains_back_anchor(&self, anchor: &BrowserProjectionAnchor) -> bool {
        self.retained_views()
            .any(|view| view.status.navigation.anchor.as_ref() == Some(anchor))
    }
    pub fn new(view: BrowserViewRef, policy: Policy) -> Self {
        Self {
            watermark: DeliveryWatermark {
                epoch: view.epoch,
                last_sent: 0,
                acknowledged: 0,
                last_acknowledgeable: 0,
            },
            view,
            committed: None,
            acknowledged: None,
            target: None,
            sent: None,
            snapshot: None,
            latch: None,
            control_sent: false,
            abort: None,
            capacity: None,
            policy,
        }
    }
    pub fn publish(
        &mut self,
        entries: Vec<BrowserEntry>,
        status: BrowserViewStatus,
        removal: impl Fn(&BrowserDisplayId) -> BrowserRemovalReason,
    ) -> Result<(), BrowserFailure> {
        let bytes = view_bytes(&entries)
            .saturating_add(encoded_size(&status, self.policy.ipc.event.bytes)?);
        if entries.len() > self.policy.ipc.snapshot_total.count
            || bytes > self.policy.projection.snapshot_staging_bytes
            || bytes > self.policy.projection.acknowledged_baseline_bytes
            || bytes > self.policy.ipc.unacknowledged.bytes
            || entries.len() > self.policy.ipc.unacknowledged.count
        {
            return Err(limited(BrowserLimitReason::ResidentCapacity));
        }
        let mut removals = Vec::new();
        for base in self
            .acknowledged
            .iter()
            .chain(self.sent.iter().map(|sent| &sent.view))
            .chain(self.snapshot.iter().map(|s| &s.view))
        {
            for old in &base.entries {
                if !entries.iter().any(|new| new.display_id == old.display_id)
                    && !removals
                        .iter()
                        .any(|r: &BrowserRemoval| r.display_id == old.display_id)
                {
                    removals.push(BrowserRemoval {
                        display_id: old.display_id.clone(),
                        reason: removal(&old.display_id),
                    });
                }
            }
        }
        let target = Arc::new(View {
            entries,
            status,
            removals,
        });
        // The snapshot/patch is allocated only after its target reservation.
        self.target = Some(target);
        if self.sent.is_some() && self.patch_too_large()? {
            self.require_reset(BrowserResetReason::SlowConsumer)?;
        }
        Ok(())
    }
    /// Coalesced capacity status uses the separately reserved control slot and
    /// describes the old committed content; a failed target never replaces it.
    pub fn report_capacity(&mut self, error: BrowserFailure) {
        self.capacity = Some(error);
    }
    fn event_at(&self, sequence: u64, body: BrowserEventBody) -> BrowserEvent {
        BrowserEvent {
            lease: self.view.lease.clone(),
            epoch: self.view.epoch,
            sequence,
            body,
        }
    }
    fn next_sequence(&self) -> Result<u64, BrowserFailure> {
        self.watermark
            .last_sent
            .checked_add(1)
            .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
            .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))
    }
    fn patch(&self, base: &View, target: &View) -> BrowserPatch {
        BrowserPatch {
            base_sequence: self.watermark.acknowledged,
            upserts: target
                .entries
                .iter()
                .filter(|entry| !base.entries.contains(entry))
                .cloned()
                .collect(),
            removals: base
                .entries
                .iter()
                .filter(|old| {
                    !target
                        .entries
                        .iter()
                        .any(|entry| entry.display_id == old.display_id)
                })
                .map(|old| BrowserRemoval {
                    display_id: old.display_id.clone(),
                    reason: target
                        .removals
                        .iter()
                        .find(|r| r.display_id == old.display_id)
                        .map_or(BrowserRemovalReason::WindowEvicted, |r| r.reason),
                })
                .collect(),
            order: target
                .entries
                .iter()
                .map(|entry| entry.display_id.clone())
                .collect(),
            status: target.status.clone(),
        }
    }
    fn patch_too_large(&self) -> Result<bool, BrowserFailure> {
        let (Some(base), Some(target)) = (&self.acknowledged, &self.target) else {
            return Ok(false);
        };
        let patch = self.patch(base, target);
        Ok(patch.upserts.len() > self.policy.ipc.event.count
            || patch.removals.len() > self.policy.ipc.event.count
            || encoded_size(
                &self.event_at(self.next_sequence()?, BrowserEventBody::Patch { patch }),
                self.policy.ipc.event.bytes,
            )
            .is_err())
    }
    pub fn require_reset(&mut self, reason: BrowserResetReason) -> Result<(), BrowserFailure> {
        if self.latch.is_none() {
            let reset = BrowserResetRequired {
                reset_id: BrowserResetId(format!("reset-{}", next_id()?)),
                reason,
            };
            let event = self.event_at(
                self.next_sequence()?,
                BrowserEventBody::ResetRequired {
                    reset: reset.clone(),
                },
            );
            let mut control_bytes = encoded_size(&event, self.policy.ipc.reset_control.bytes)?;
            if let Some(snapshot) = &self.snapshot
                && snapshot.begun
            {
                if self.policy.ipc.reset_control.count < 2 {
                    return Err(limited(BrowserLimitReason::Backpressure));
                }
                let abort = self.event_at(
                    self.next_sequence()?,
                    BrowserEventBody::Snapshot {
                        snapshot: BrowserSnapshot::Aborted {
                            snapshot_id: snapshot.id.clone(),
                            reason,
                        },
                    },
                );
                let reset_sequence = self
                    .next_sequence()?
                    .checked_add(1)
                    .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
                    .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
                let reset_event = self.event_at(
                    reset_sequence,
                    BrowserEventBody::ResetRequired {
                        reset: reset.clone(),
                    },
                );
                control_bytes =
                    encoded_size(&abort, self.policy.ipc.reset_control.bytes)?.saturating_add(
                        encoded_size(&reset_event, self.policy.ipc.reset_control.bytes)?,
                    );
            }
            if control_bytes > self.policy.ipc.reset_control.bytes {
                return Err(limited(BrowserLimitReason::Bytes));
            }
            if let Some(snapshot) = self.snapshot.take()
                && snapshot.begun
            {
                self.abort = Some(snapshot.id);
            }
            self.latch = Some(reset);
            self.control_sent = false;
        }
        Ok(())
    }
    fn start_snapshot(&mut self) -> Result<(), BrowserFailure> {
        let Some(view) = self.target.clone() else {
            return Ok(());
        };
        let complete = self.event_at(
            self.next_sequence()?,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete {
                    window: BrowserSnapshotWindow {
                        entries: view.entries.clone(),
                        status: view.status.clone(),
                    },
                },
            },
        );
        if view.entries.len() <= self.policy.ipc.event.count
            && encoded_size(
                &complete,
                self.policy
                    .ipc
                    .event
                    .bytes
                    .min(self.policy.ipc.in_flight.bytes),
            )
            .is_ok()
        {
            self.snapshot = Some(Snapshot {
                id: BrowserSnapshotId(format!("snapshot-{}", next_id()?)),
                view,
                chunks: 0,
                bytes: 0,
                next: 0,
                begun: false,
            });
            return Ok(());
        }
        let chunks = view.entries.len().div_ceil(self.policy.ipc.event.count);
        if chunks == 0
            || chunks > self.policy.ipc.snapshot_chunks
            || chunks.saturating_add(2) > self.policy.ipc.in_flight.count
        {
            return Err(limited(BrowserLimitReason::Backpressure));
        }
        let id = BrowserSnapshotId(format!("snapshot-{}", next_id()?));
        let mut bytes = 0usize;
        for (ordinal, entries) in view.entries.chunks(self.policy.ipc.event.count).enumerate() {
            let sequence = self
                .watermark
                .last_sent
                .checked_add(ordinal as u64 + 2)
                .filter(|n| *n < MAX_BROWSER_SEQUENCE)
                .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
            let event = self.event_at(
                sequence,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Chunk {
                        snapshot_id: id.clone(),
                        ordinal: ordinal as u32,
                        entries: entries.to_vec(),
                    },
                },
            );
            bytes = bytes.saturating_add(encoded_size(&event, self.policy.ipc.event.bytes)?);
        }
        if bytes > self.policy.ipc.snapshot_total.bytes || bytes > self.policy.ipc.in_flight.bytes {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        let begin = self.event_at(
            self.next_sequence()?,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Begin {
                    snapshot_id: id.clone(),
                    total_rows: view.entries.len() as u32,
                    total_encoded_bytes: bytes as u64,
                    chunks: chunks as u32,
                    status: view.status.clone(),
                },
            },
        );
        let end_sequence = self
            .watermark
            .last_sent
            .checked_add(chunks as u64 + 2)
            .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
        let end = self.event_at(
            end_sequence,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::End {
                    snapshot_id: id.clone(),
                },
            },
        );
        let controls = encoded_size(&begin, self.policy.ipc.event.bytes)?
            .saturating_add(encoded_size(&end, self.policy.ipc.event.bytes)?);
        if bytes.saturating_add(controls) > self.policy.ipc.in_flight.bytes {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        self.snapshot = Some(Snapshot {
            id,
            view,
            chunks,
            bytes,
            next: 0,
            begun: false,
        });
        Ok(())
    }
    /// Pulling is the native transport's send boundary. The caller must not
    /// fetch another event if its own bounded channel cannot accept this one.
    pub fn next_event(&mut self) -> Result<Option<BrowserEvent>, BrowserFailure> {
        let sequence = self.next_sequence()?;
        let body = if let Some(snapshot_id) = self.abort.take() {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Aborted {
                    snapshot_id,
                    reason: BrowserResetReason::SlowConsumer,
                },
            }
        } else if let Some(reset) = &self.latch {
            if self.control_sent {
                return Ok(None);
            }
            self.control_sent = true;
            BrowserEventBody::ResetRequired {
                reset: reset.clone(),
            }
        } else {
            if self.sent.is_some() {
                return Ok(None);
            }
            if self.snapshot.is_none() && self.capacity.is_some() && self.acknowledged.is_some() {
                let base = self
                    .acknowledged
                    .as_ref()
                    .cloned()
                    .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
                let mut status = base.status.clone();
                let error = self
                    .capacity
                    .as_ref()
                    .cloned()
                    .ok_or_else(|| limited(BrowserLimitReason::Bytes))?;
                status.freshness.state = BrowserFreshnessState::Paused {
                    issue: super::policy::issue(error.clone()),
                };
                status.coverage.progress = BrowserProgress::CoverageLimited {
                    reason: error
                        .limiting_axis
                        .unwrap_or(BrowserLimitReason::ResidentCapacity),
                    policy_epoch: self.policy.epoch.0,
                    capability_epoch: status.navigation.capability_epoch,
                };
                let event = self.event_at(
                    sequence,
                    BrowserEventBody::Status {
                        status: BrowserStatus {
                            committed_view: self.committed,
                            state: status.clone(),
                        },
                    },
                );
                encoded_size(&event, self.policy.ipc.reset_control.bytes)?;
                self.sent = Some(Sent {
                    sequence,
                    view: Arc::new(View {
                        entries: base.entries.clone(),
                        status,
                        removals: Vec::new(),
                    }),
                });
                self.watermark.last_sent = sequence;
                self.watermark.last_acknowledgeable = sequence;
                self.capacity = None;
                return Ok(Some(event));
            }
            if self.snapshot.is_none() {
                if let (Some(base), Some(target)) = (&self.acknowledged, &self.target) {
                    if base.entries == target.entries && base.status == target.status {
                        return Ok(None);
                    }
                    if self.patch_too_large()? {
                        self.require_reset(BrowserResetReason::SlowConsumer)?;
                        return self.next_event();
                    }
                    let target = target.clone();
                    let body = if base.entries == target.entries {
                        BrowserEventBody::Status {
                            status: BrowserStatus {
                                committed_view: self.committed,
                                state: target.status.clone(),
                            },
                        }
                    } else {
                        BrowserEventBody::Patch {
                            patch: self.patch(base, &target),
                        }
                    };
                    let event = self.event_at(sequence, body);
                    encoded_size(
                        &event,
                        self.policy
                            .ipc
                            .event
                            .bytes
                            .min(self.policy.ipc.in_flight.bytes),
                    )?;
                    if matches!(event.body, BrowserEventBody::Patch { .. }) {
                        self.committed = Some(BrowserViewVersion {
                            epoch: self.view.epoch,
                            sequence,
                        });
                    }
                    self.sent = Some(Sent {
                        sequence,
                        view: target,
                    });
                    self.watermark.last_sent = sequence;
                    self.watermark.last_acknowledgeable = sequence;
                    return Ok(Some(event));
                }
                self.start_snapshot()?;
            }
            let Some(snapshot) = &mut self.snapshot else {
                return Ok(None);
            };
            let (body, finish) = if snapshot.chunks == 0 {
                (
                    BrowserSnapshot::Complete {
                        window: BrowserSnapshotWindow {
                            entries: snapshot.view.entries.clone(),
                            status: snapshot.view.status.clone(),
                        },
                    },
                    true,
                )
            } else if !snapshot.begun {
                snapshot.begun = true;
                (
                    BrowserSnapshot::Begin {
                        snapshot_id: snapshot.id.clone(),
                        total_rows: snapshot.view.entries.len() as u32,
                        total_encoded_bytes: snapshot.bytes as u64,
                        chunks: snapshot.chunks as u32,
                        status: snapshot.view.status.clone(),
                    },
                    false,
                )
            } else if snapshot.next < snapshot.chunks {
                let start = snapshot.next * self.policy.ipc.event.count;
                let end = (start + self.policy.ipc.event.count).min(snapshot.view.entries.len());
                let body = BrowserSnapshot::Chunk {
                    snapshot_id: snapshot.id.clone(),
                    ordinal: snapshot.next as u32,
                    entries: snapshot.view.entries[start..end].to_vec(),
                };
                snapshot.next += 1;
                (body, false)
            } else {
                (
                    BrowserSnapshot::End {
                        snapshot_id: snapshot.id.clone(),
                    },
                    true,
                )
            };
            if finish {
                self.sent = Some(Sent {
                    sequence,
                    view: snapshot.view.clone(),
                });
                self.committed = Some(BrowserViewVersion {
                    epoch: self.view.epoch,
                    sequence,
                });
                self.watermark.last_acknowledgeable = sequence;
                self.snapshot = None;
            }
            BrowserEventBody::Snapshot { snapshot: body }
        };
        let event = self.event_at(sequence, body);
        let cap = if self.latch.is_some() {
            self.policy.ipc.reset_control.bytes
        } else {
            self.policy.ipc.event.bytes
        };
        encoded_size(&event, cap)?;
        self.watermark.last_sent = sequence;
        Ok(Some(event))
    }
    pub fn ack(&mut self, epoch: u64, sequence: u64) -> Result<(), BrowserCommandRefusal> {
        let boundary = self.sent.as_ref().map(|s| s.sequence);
        let boundaries: Vec<_> = boundary.into_iter().collect();
        match validate_ack(self.watermark, epoch, sequence, &boundaries) {
            AckDecision::Duplicate => Ok(()),
            AckDecision::AdvanceTo(sequence) => {
                if let Some(sent) = self.sent.take() {
                    self.acknowledged = Some(sent.view);
                }
                self.watermark.acknowledged = sequence;
                Ok(())
            }
            AckDecision::Refuse(AckRefusal::EpochMismatch) => {
                Err(BrowserCommandRefusal::StaleViewEpoch)
            }
            AckDecision::Refuse(AckRefusal::BeyondLastSent) => {
                Err(BrowserCommandRefusal::AckBeyondLastSent)
            }
            AckDecision::Refuse(_) => Err(BrowserCommandRefusal::SnapshotIncomplete),
        }
    }
    pub fn reset(
        &mut self,
        request: &BrowserResetRequest,
    ) -> Result<BrowserViewRef, BrowserCommandRefusal> {
        if request.view != self.view
            || request.last_applied_sequence > self.watermark.last_sent
            || request.reset_id.as_ref().is_some_and(|id| {
                self.latch
                    .as_ref()
                    .is_none_or(|latch| *id != latch.reset_id)
            })
        {
            return Err(BrowserCommandRefusal::InvalidReset);
        }
        let epoch = self
            .view
            .epoch
            .checked_add(1)
            .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
            .ok_or(BrowserCommandRefusal::SequenceExhausted)?;
        // Plan and reserve the replacement before discarding the old delivery.
        let old_epoch = self.view.epoch;
        let old_watermark = self.watermark;
        self.view.epoch = epoch;
        self.watermark = DeliveryWatermark {
            epoch,
            last_sent: 0,
            acknowledged: 0,
            last_acknowledgeable: 0,
        };
        let old_snapshot = self.snapshot.take();
        if let Err(error) = self.start_snapshot() {
            self.view.epoch = old_epoch;
            self.watermark = old_watermark;
            self.snapshot = old_snapshot;
            self.report_capacity(error.clone());
            return Err(super::policy::refusal(error));
        }
        self.sent = None;
        self.acknowledged = None;
        self.latch = None;
        self.control_sent = false;
        self.abort = None;
        self.capacity = None;
        Ok(self.view.clone())
    }
    pub fn retained_rows(&self) -> usize {
        self.acknowledged.as_ref().map_or(0, |v| v.entries.len())
            + self.target.as_ref().map_or(0, |v| v.entries.len())
            + self.sent.as_ref().map_or(0, |s| s.view.entries.len())
            + self.snapshot.as_ref().map_or(0, |s| s.view.entries.len())
    }
}

/// Complete canonical command bytes, a finite receipt ring and one high-water.
/// Owner retirement lives in StorageBrowser, before this ledger is consulted.
pub(crate) struct Receipts {
    pub high_water: u64,
    rows: VecDeque<Receipt>,
    bytes: usize,
    limits: IpcLimits,
}
struct Receipt {
    sequence: u64,
    payload: Vec<u8>,
    receipt: BrowserCommandReceipt,
    bytes: usize,
}
impl Receipts {
    pub fn new(limits: IpcLimits) -> Self {
        Self {
            high_water: 0,
            rows: VecDeque::new(),
            bytes: 0,
            limits,
        }
    }
    pub fn check(
        &self,
        sequence: u64,
        payload: &[u8],
    ) -> Result<Option<BrowserCommandReceipt>, BrowserCommandRefusal> {
        let retained = self.rows.iter().find(|row| row.sequence == sequence);
        let decision = classify_request_sequence(
            self.high_water,
            sequence,
            retained.map(|row| row.payload == payload),
        );
        if let Some(refusal) = decision.refusal() {
            return Err(refusal);
        }
        Ok(retained.map(|row| row.receipt.clone()))
    }
    pub fn record(&mut self, sequence: u64, payload: Vec<u8>, receipt: BrowserCommandReceipt) {
        self.high_water = sequence;
        let bytes = payload
            .capacity()
            .saturating_add(
                encoded_size(&receipt, self.limits.request_receipts.bytes)
                    .unwrap_or(self.limits.request_receipts.bytes),
            )
            .saturating_add(std::mem::size_of::<Receipt>());
        while !self.rows.is_empty()
            && (self.rows.len() >= self.limits.request_receipts.count
                || self.bytes.saturating_add(bytes) > self.limits.request_receipts.bytes)
        {
            if let Some(old) = self.rows.pop_front() {
                self.bytes -= old.bytes;
            }
        }
        if bytes <= self.limits.request_receipts.bytes {
            self.bytes += bytes;
            self.rows.push_back(Receipt {
                sequence,
                payload,
                receipt,
                bytes,
            });
        }
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
}
