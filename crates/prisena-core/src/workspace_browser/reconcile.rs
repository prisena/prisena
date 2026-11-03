//! One directory writer's finite Pass baseline and bounded absence candidates.
use super::contract::*;
use super::evidence::{contains_key, wire_basis, wire_scope};
use super::policy::{Policy, after, failure, limited};
use super::projection::Projection;
use super::wire::*;
use std::mem::size_of;

struct Baseline {
    key: RawKey,
    evidence: ObservationEvidence,
}
#[derive(Clone, Copy)]
pub(crate) enum RestartAccounting {
    Bounded,
    LocalSharedRate,
    LocalDirtyRefresh,
}
pub(crate) struct Reconcile {
    pub pass: Option<EnumerationPass>,
    /// The latest enumeration remains identifiable after End clears pass.
    pub enumeration: Option<PassId>,
    baseline: Vec<Baseline>,
    probes: Vec<NameBindingProbe>,
    pub coverage: BrowserCoverage,
    pub applied: Option<AppliedObservation>,
    pub source_received: SourceCheckpoint,
    pub source_applied: SourceCheckpoint,
    pub feed_gap: Option<InvalidationReason>,
    dirty: Vec<SourceInvalidation>,
    dirty_all: bool,
    dirty_generation: u64,
    pass_dirty_generation: u64,
    pub requalification_at: Tick,
    restart_attempts: u32,
    restart_cost: WorkCost,
    progress_peak: u64,
    pass_progress: u64,
    completed_traversal: bool,
    dirty_refresh: bool,
    /// The server itself said this Pass's listing was cut short (a
    /// truncation notice or server-reported skips). Names the client could
    /// not represent or parse are counted in `coverage` and reported as
    /// `UnrepresentableEntries`, never as a server truncation (WP11b review
    /// F2).
    saw_server_truncation: bool,
    policy: Policy,
}
impl Reconcile {
    pub fn new(policy: Policy) -> Self {
        Self {
            pass: None,
            enumeration: None,
            baseline: Vec::new(),
            probes: Vec::new(),
            coverage: BrowserCoverage {
                scope: BrowserCoverageScope::RetainedWindow,
                traversal: BrowserTraversal::NotStarted,
                progress: BrowserProgress::Available,
                observed_entries: 0,
                unrepresentable_entries: 0,
                client_skipped_entries: 0,
                server_skipped_entries: None,
            },
            applied: None,
            source_received: SourceCheckpoint::None,
            source_applied: SourceCheckpoint::None,
            feed_gap: None,
            dirty: Vec::new(),
            dirty_all: false,
            dirty_generation: 0,
            pass_dirty_generation: 0,
            requalification_at: Tick(0),
            restart_attempts: 0,
            restart_cost: WorkCost::default(),
            progress_peak: 0,
            pass_progress: 0,
            completed_traversal: false,
            dirty_refresh: false,
            saw_server_truncation: false,
            policy,
        }
    }
    pub fn baseline_bytes(projection: &Projection) -> usize {
        projection
            .rows
            .iter()
            .filter(|row| row.visible)
            .map(|row| size_of::<Baseline>() + row.native.key.name.bytes().len())
            .sum::<usize>()
    }
    pub fn retained_bytes(&self) -> usize {
        self.baseline
            .capacity()
            .saturating_mul(size_of::<Baseline>())
            .saturating_add(
                self.baseline
                    .iter()
                    .map(|b| b.key.name.capacity())
                    .sum::<usize>(),
            )
            .saturating_add(self.probe_bytes())
            .saturating_add(
                self.dirty
                    .capacity()
                    .saturating_mul(size_of::<SourceInvalidation>()),
            )
            .saturating_add(
                self.dirty
                    .iter()
                    .map(|d| d.directory.locator.capacity() + d.directory.root.0.capacity())
                    .sum::<usize>(),
            )
    }
    /// Additional original payment before cloning absence candidates. Include
    /// vector growth and the binding copied into each probe, not only names.
    pub fn probe_growth_quote(&self, projection: &Projection, count: usize, names: usize) -> usize {
        let binding = size_of::<NameBindingProbe>()
            + projection.directory.locator.len()
            + projection.directory.root.0.len();
        count
            .min(self.policy.queues.probes.count)
            .saturating_mul(binding)
            .saturating_add(names)
            .min(self.policy.queues.probes.bytes)
            .saturating_add(self.probe_bytes())
            .saturating_mul(2)
    }
    pub fn coarsen_dirty(&mut self) {
        self.dirty.clear();
        self.dirty_all = true;
        self.dirty_generation = self.dirty_generation.saturating_add(1);
    }
    pub fn begin(
        &mut self,
        pass: EnumerationPass,
        projection: &Projection,
    ) -> Result<(), BrowserFailure> {
        let bytes = Self::baseline_bytes(projection);
        if bytes > self.policy.projection.pass_baseline_bytes {
            return Err(limited(BrowserLimitReason::ResidentCapacity));
        }
        // Reserve exactly the visible-row count before cloning; a filtered
        // collect must not introduce unquoted geometric Vec spare capacity.
        let mut baseline =
            Vec::with_capacity(projection.rows.iter().filter(|row| row.visible).count());
        baseline.extend(
            projection
                .rows
                .iter()
                .filter(|row| {
                    row.visible
                        && row.evidence.native_sequence.0 <= pass.baseline_cut.0
                        && contains_key(&pass.scope, &row.native.key)
                })
                .map(|row| Baseline {
                    key: row.native.key.clone(),
                    evidence: row.evidence.clone(),
                }),
        );
        self.baseline = baseline;
        self.dirty_refresh = self.completed_traversal && self.dirty_count() > 0;
        self.pass_dirty_generation = self.dirty_generation;
        self.enumeration = Some(pass.id);
        self.pass = Some(pass);
        self.pass_progress = 0;
        self.saw_server_truncation = false;
        self.coverage.unrepresentable_entries = 0;
        self.coverage.client_skipped_entries = 0;
        self.coverage.server_skipped_entries = None;
        self.coverage.traversal = BrowserTraversal::InProgress;
        Ok(())
    }
    pub fn batch(
        &mut self,
        evidence: &ObservationEvidence,
        scope: &NativeScope,
        entries: usize,
        omissions: OmissionCounts,
    ) {
        self.saw_server_truncation |=
            omissions.known_truncated || omissions.server_skipped.is_some_and(|count| count > 0);
        self.pass_progress = self.pass_progress.saturating_add(entries as u64);
        self.coverage.observed_entries = self.pass_progress;
        self.coverage.unrepresentable_entries = self
            .coverage
            .unrepresentable_entries
            .saturating_add(omissions.unrepresentable);
        self.coverage.client_skipped_entries = self
            .coverage
            .client_skipped_entries
            .saturating_add(omissions.client_skipped);
        self.coverage.server_skipped_entries = match (
            self.coverage.server_skipped_entries,
            omissions.server_skipped,
        ) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
        };
        self.note_applied(evidence, scope);
    }
    pub fn omission_totals(&mut self, totals: OmissionCounts) {
        self.coverage.unrepresentable_entries = totals.unrepresentable;
        self.coverage.client_skipped_entries = totals.client_skipped;
        self.coverage.server_skipped_entries = totals.server_skipped;
        self.saw_server_truncation |=
            totals.known_truncated || totals.server_skipped.is_some_and(|n| n > 0);
    }
    /// A batch whose own basis (before client omissions) is KnownTruncated:
    /// the source reported the truncation.
    pub fn server_truncation(&mut self) {
        self.saw_server_truncation = true;
    }
    pub fn note_applied(&mut self, evidence: &ObservationEvidence, scope: &NativeScope) {
        if self
            .applied
            .as_ref()
            .is_none_or(|a| a.sequence.0 < evidence.native_sequence.0)
        {
            self.applied = Some(AppliedObservation {
                sequence: evidence.native_sequence,
                directory_epoch: evidence.directory_epoch,
                scope: scope.clone(),
                interval: evidence.interval,
            });
        }
    }
    pub fn batch_basis(
        &self,
        basis: &CompletenessBasis,
        scope: &NativeScope,
        omissions: OmissionCounts,
    ) -> Result<CompletenessBasis, BrowserFailure> {
        if let CompletenessBasis::Qualified {
            profile,
            scope: qualified,
        } = basis
            && (profile.is_empty()
                || profile.len()
                    > self
                        .policy
                        .locators
                        .metadata_bytes
                        .min(MAX_BROWSER_TEXT_BYTES)
                || qualified != scope)
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        Ok(basis.clone().after_end(omissions))
    }
    pub fn range_evidence(
        &mut self,
        basis: &CompletenessBasis,
        evidence: &ObservationEvidence,
        scope: &NativeScope,
        projection: &mut Projection,
        traits: &SourceTraits,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        // A KnownTruncated basis here already folds in client omissions
        // (`batch_basis`); the browser reports a source's own notice through
        // `server_truncation`, and the counters keep client omissions.
        let CompletenessBasis::Qualified {
            profile,
            scope: qualified,
        } = basis
        else {
            return Ok(());
        };
        if profile.is_empty()
            || profile.len()
                > self
                    .policy
                    .locators
                    .metadata_bytes
                    .min(MAX_BROWSER_TEXT_BYTES)
            || qualified != scope
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        if !matches!(
            traits.consistency.value,
            Some(
                PageConsistency::NamespaceConsistentRange
                    | PageConsistency::SnapshotWithinDeclaredScope
            )
        ) || traits.consistency.qualification.application != BrowserQualificationState::Supported
        {
            return Ok(());
        }
        let Some(pass) = &self.pass else {
            return Ok(());
        };
        projection
            .layout
            .withdraw_scope(pass, scope, evidence.interval, evidence.capability_epoch);
        for old in &self.baseline {
            let Some(row) = projection.find(&old.key) else {
                continue;
            };
            if !contains_key(scope, &old.key)
                || row.seen == Some(pass.id)
                || row.evidence.entry_generation != old.evidence.entry_generation
                || !row.evidence.interval.precedes(evidence.interval)
            {
                continue;
            }
            let mut negative = evidence.clone();
            negative.entry_generation = old.evidence.entry_generation;
            projection.withdraw(
                &old.key,
                negative,
                BrowserRemovalReason::NotObservedInQualifiedRange,
                now,
            )?;
        }
        Ok(())
    }
    pub fn end(
        &mut self,
        end: EnumerationEndEvidence,
        projection: &mut Projection,
        traits: &SourceTraits,
        now: Tick,
    ) -> Result<(), BrowserFailure> {
        let pass = self
            .pass
            .as_ref()
            .ok_or_else(|| failure(BrowserErrorCode::ContinuationInvalid))?;
        if end.pass != pass.id
            || end.directory_epoch != pass.directory.directory_epoch
            || end.capability_epoch != pass.capability_epoch
            || end.scope != pass.scope
            || (traits.completion.value != Some(end.signal)
                && !(traits.endpoint == EndpointKind::S3GeneralBucket
                    && matches!(end.scope, NativeScope::KeyRange { .. })
                    && end.signal == CompletionSignal::BoundedResponseEnd))
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        if let CompletenessBasis::Qualified { profile, .. } = &end.basis
            && (profile.is_empty()
                || profile.len()
                    > self
                        .policy
                        .locators
                        .metadata_bytes
                        .min(MAX_BROWSER_TEXT_BYTES)
                || (traits.enumeration.qualification.application
                    != BrowserQualificationState::Supported
                    && traits.endpoint != EndpointKind::S3GeneralBucket))
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.omission_totals(end.omissions);
        let pass = self
            .pass
            .as_ref()
            .ok_or_else(|| failure(BrowserErrorCode::ContinuationInvalid))?;
        let Some(mut basis) = end.completed_basis() else {
            self.partial(BrowserLimitReason::SourceFailure, true, now);
            return Ok(());
        };
        // Validate the original Qualified scope/shape first. A declared AWS
        // guarantee is still not application qualification: before native
        // acceptance publish only the weaker server-reported membership.
        if traits.endpoint == EndpointKind::S3GeneralBucket
            && traits.enumeration.qualification.application != BrowserQualificationState::Supported
            && matches!(basis, CompletenessBasis::Qualified { .. })
        {
            basis = CompletenessBasis::ServerReported;
        }
        // Only the source's own notice is a server truncation; `basis`
        // also folds in client omissions, `end.basis` does not.
        if self.saw_server_truncation
            || matches!(end.basis, CompletenessBasis::KnownTruncated)
            || self.coverage.server_skipped_entries.is_some_and(|n| n > 0)
        {
            self.partial(BrowserLimitReason::ServerTruncation, true, now);
            return Ok(());
        }
        if self.coverage.unrepresentable_entries > 0 || self.coverage.client_skipped_entries > 0 {
            self.partial(BrowserLimitReason::UnrepresentableEntries, true, now);
            return Ok(());
        }
        if basis == CompletenessBasis::Unknown {
            // Successful termination without coverage qualification supplies no
            // negative evidence and no proof of a capacity/server limit.
            self.coverage.scope = wire_scope(&end.scope);
            self.coverage.traversal = BrowserTraversal::CompletedTraversal {
                basis: BrowserCompletenessBasis::Unknown,
            };
            self.baseline.clear();
            self.pass = None;
            return Ok(());
        }
        let reason = match basis {
            CompletenessBasis::ServerReported => BrowserRemovalReason::ServerReportedWithdrawal,
            _ => BrowserRemovalReason::NotObservedInQualifiedRange,
        };
        projection
            .layout
            .withdraw_scope(pass, &end.scope, end.interval, end.capability_epoch);
        for old in &self.baseline {
            let Some(row) = projection.find(&old.key) else {
                continue;
            };
            if row.seen == Some(pass.id)
                || row.evidence.entry_generation != old.evidence.entry_generation
                || row.evidence.native_sequence.0 > pass.baseline_cut.0
                || !row.evidence.interval.precedes(end.interval)
            {
                continue;
            }
            let mut evidence = row.evidence.clone();
            evidence.interval = end.interval;
            evidence.capability_epoch = end.capability_epoch;
            // Completion proves membership in the reported/qualified projection,
            // never physical deletion. Exact absence needs its own name probe.
            let probe = if matches!(
                traits.probe.value,
                Some(ProbeSupport::Name(ProbeKind::ExactName))
            ) {
                Some(NameBindingProbe {
                    directory: pass.directory.clone(),
                    key: old.key.clone(),
                    kind: ProbeKind::ExactName,
                    expected_observation: row
                        .evidence
                        .entry_generation
                        .ok_or_else(|| failure(BrowserErrorCode::Protocol))?,
                })
            } else {
                None
            };
            if let Some(probe) = probe {
                let size = size_of::<NameBindingProbe>()
                    + probe.key.name.bytes().len()
                    + probe.directory.locator.len()
                    + probe.directory.root.0.len();
                if self.probes.len() < self.policy.queues.probes.count
                    && self.probe_bytes().saturating_add(size) <= self.policy.queues.probes.bytes
                {
                    self.probes
                        .try_reserve_exact(1)
                        .map_err(|_| limited(BrowserLimitReason::Bytes))?;
                    self.probes.push(probe);
                } else {
                    self.dirty_all = true;
                }
            }
            projection.withdraw(&old.key, evidence, reason, now)?;
        }
        self.coverage.scope = wire_scope(&end.scope);
        self.coverage.traversal = BrowserTraversal::CompletedTraversal {
            basis: wire_basis(&basis),
        };
        self.coverage.progress = BrowserProgress::Available;
        self.completed_traversal = true;
        // An End closes the traversal's restart history. Dirty calibration
        // starts a new finite traversal; its prefix must not be compared with
        // an older traversal's peak. Repeated failed restarts within the new
        // traversal still consume the same attempts/cost bounds below.
        self.reset_restart_budget();
        if self.pass_dirty_generation == self.dirty_generation {
            self.dirty.clear();
            self.dirty_all = false;
            self.source_applied = self.source_received.clone();
            self.feed_gap = None;
        }
        self.applied = Some(AppliedObservation {
            sequence: NativeObservationSequence(super::policy::next_id()?),
            directory_epoch: end.directory_epoch,
            scope: end.scope,
            interval: end.interval,
        });
        self.baseline.clear();
        self.pass = None;
        Ok(())
    }
    pub fn partial(&mut self, reason: BrowserLimitReason, restart_required: bool, now: Tick) {
        self.coverage.traversal = BrowserTraversal::Partial {
            reason,
            restart_required,
        };
        if restart_required
            && matches!(
                reason,
                BrowserLimitReason::Entries
                    | BrowserLimitReason::Bytes
                    | BrowserLimitReason::ResidentCapacity
                    | BrowserLimitReason::Backpressure
                    | BrowserLimitReason::ServerTruncation
                    | BrowserLimitReason::UnrepresentableEntries
            )
        {
            self.coverage.progress = BrowserProgress::CoverageLimited {
                reason,
                policy_epoch: self.policy.epoch.0,
                capability_epoch: self.pass.as_ref().map_or(0, |p| p.capability_epoch.0),
            };
            self.requalification_at = after(
                now,
                self.policy
                    .calibration
                    .limited_scope_requalification_interval,
            );
        }
        if restart_required {
            self.baseline.clear();
            self.pass = None;
        }
    }
    pub fn finished_slice(
        &mut self,
        cost: WorkCost,
        restart_required: bool,
        accounting: RestartAccounting,
    ) {
        // This budget detects repeatedly exhausting a finite traversal at the
        // same prefix. Permission/network/authentication failures are handled
        // by recovery scheduling, not evidence that the tail is unreachable.
        // Only authority-recorded Local shared-rate pressure is exempt.
        // Slice and authentication Requests retain finite B07 accounting.
        let dirty_refresh = matches!(accounting, RestartAccounting::LocalDirtyRefresh)
            && self.dirty_refresh
            && !matches!(
                self.coverage.traversal,
                BrowserTraversal::Partial {
                    reason: BrowserLimitReason::Requests,
                    ..
                }
            );
        // Once this Local scope completed, dirty retries refresh known reach.
        // They remain finite/rate-funded and retain coverage limits, but a
        // slow consumer or two interrupted refreshes cannot freeze the view.
        // Requests from finite Slice/login budgets are deliberately excluded.
        let shared_rate = matches!(accounting, RestartAccounting::LocalSharedRate)
            && matches!(
                self.coverage.traversal,
                BrowserTraversal::Partial {
                    reason: BrowserLimitReason::Requests,
                    ..
                }
            );
        if shared_rate
            || dirty_refresh
            || !restart_required
            || !matches!(
                self.coverage.traversal,
                BrowserTraversal::Partial {
                    reason: BrowserLimitReason::Deadline
                        | BrowserLimitReason::Requests
                        | BrowserLimitReason::Entries
                        | BrowserLimitReason::Bytes
                        | BrowserLimitReason::ResidentCapacity
                        | BrowserLimitReason::Backpressure
                        | BrowserLimitReason::ContinuationLost
                        | BrowserLimitReason::ResourceCapacity,
                    ..
                }
            )
        {
            return;
        }
        super::authority::add_cost(&mut self.restart_cost, cost);
        if self.pass_progress <= self.progress_peak {
            self.restart_attempts = self.restart_attempts.saturating_add(1);
        } else {
            self.progress_peak = self.pass_progress;
        }
        let cap = self.policy.calibration.restart_cost;
        if self.restart_attempts >= self.policy.calibration.restart_attempts
            || self.restart_cost.physical_attempts >= cap.physical_attempts
            || self.restart_cost.source_bytes >= cap.source_bytes
            || self.restart_cost.entries >= cap.entries
        {
            self.coverage.progress = BrowserProgress::ProgressLimited {
                reason: BrowserLimitReason::RepeatedNoProgress,
                restart_required: true,
            };
        }
    }
    pub fn can_restart(&self, now: Tick, requalify: bool) -> bool {
        match self.coverage.progress {
            BrowserProgress::Available => true,
            BrowserProgress::CoverageLimited { .. } => requalify && now >= self.requalification_at,
            BrowserProgress::ProgressLimited { .. } => false,
        }
    }
    /// A native ExplicitRetry grants one fresh, foreground bounded attempt
    /// at coverage-limited scope. It does not turn a timer/hint into a retry
    /// or clear a ProgressLimited traversal's no-progress fence.
    pub fn explicit_retry(&mut self) {
        if matches!(
            self.coverage.progress,
            BrowserProgress::CoverageLimited { .. }
        ) {
            self.coverage.progress = BrowserProgress::Available;
            self.reset_restart_budget();
        }
    }
    fn reset_restart_budget(&mut self) {
        self.restart_attempts = 0;
        self.restart_cost = WorkCost::default();
        self.progress_peak = 0;
    }
    /// Completion belongs to one exact query/capability scope. Forgetting it
    /// does not grant a wider query a fresh restart budget.
    pub fn forget_completed_scope(&mut self) {
        self.completed_traversal = false;
        self.dirty_refresh = false;
    }
    /// Only native-verified narrowing/capability/quota changes call this.
    pub fn verified_scope_change(&mut self) {
        self.forget_completed_scope();
        self.coverage.progress = BrowserProgress::Available;
        self.reset_restart_budget();
    }
    pub fn capability_changed(&mut self) {
        self.pass = None;
        self.enumeration = None;
        self.baseline.clear();
        self.probes.clear();
        self.dirty_all = true;
        self.dirty_generation = self.dirty_generation.saturating_add(1);
        self.verified_scope_change();
    }
    pub fn invalidate(&mut self, invalidation: &SourceInvalidation) {
        if invalidation.reason != InvalidationReason::Changed {
            self.feed_gap = Some(invalidation.reason);
        }
        self.source_received = match (&self.source_received, &invalidation.checkpoint) {
            (
                SourceCheckpoint::Fsevents {
                    stream_incarnation: a,
                    event_id: previous,
                },
                SourceCheckpoint::Fsevents {
                    stream_incarnation: b,
                    event_id,
                },
            ) if a == b && invalidation.reason != InvalidationReason::CheckpointExpired => {
                SourceCheckpoint::Fsevents {
                    stream_incarnation: *a,
                    event_id: (*previous).max(*event_id),
                }
            }
            (_, SourceCheckpoint::None) => self.source_received.clone(),
            _ => invalidation.checkpoint.clone(),
        };
        self.dirty_generation = self.dirty_generation.saturating_add(1);
        // Hints only invalidate. Coarsen scope before copying: a huge native
        // NameBindings hint never becomes a hidden retained names vector.
        let bytes = size_of::<SourceInvalidation>()
            + invalidation.directory.locator.len()
            + invalidation.directory.root.0.len();
        let retained = self
            .dirty
            .iter()
            .map(|d| {
                size_of::<SourceInvalidation>()
                    + d.directory.locator.capacity()
                    + d.directory.root.0.capacity()
            })
            .sum::<usize>();
        if invalidation.reason != InvalidationReason::Changed
            || invalidation.directory.locator.len() > self.policy.locators.locator_bytes
            || self.dirty.len() >= self.policy.queues.dirty.count
            || retained.saturating_add(bytes) > self.policy.queues.dirty.bytes
        {
            self.dirty.clear();
            self.dirty_all = true;
        } else if !self.dirty_all
            && !self
                .dirty
                .iter()
                .any(|d| d.directory == invalidation.directory)
        {
            if self.dirty.try_reserve_exact(1).is_err() {
                self.dirty.clear();
                self.dirty_all = true;
                return;
            }
            self.dirty.push(SourceInvalidation {
                directory: invalidation.directory.clone(),
                scope: NativeScope::Directory,
                extent: invalidation.extent,
                reason: invalidation.reason,
                checkpoint: invalidation.checkpoint.clone(),
            });
        }
    }
    pub fn probe_bytes(&self) -> usize {
        self.probes.capacity() * size_of::<NameBindingProbe>()
            + self
                .probes
                .iter()
                .map(|p| {
                    p.key.name.capacity()
                        + p.directory.locator.capacity()
                        + p.directory.root.0.capacity()
                })
                .sum::<usize>()
    }
    pub fn probe_uncertain(
        &mut self,
        projection: &Projection,
        key: &RawKey,
        support: Option<ProbeSupport>,
    ) {
        let Some(ProbeSupport::Name(ProbeKind::ExactName)) = support else {
            self.dirty_all = true;
            return;
        };
        let Some(row) = projection.find(key) else {
            self.dirty_all = true;
            return;
        };
        let Some(generation) = row.evidence.entry_generation else {
            return;
        };
        if self
            .probes
            .iter()
            .any(|p| p.key == *key && p.expected_observation == generation)
        {
            return;
        }
        let bytes = size_of::<NameBindingProbe>()
            + key.name.bytes().len()
            + projection.directory.locator.len()
            + projection.directory.root.0.len();
        if self.probes.len() >= self.policy.queues.probes.count
            || self.probe_bytes().saturating_add(bytes) > self.policy.queues.probes.bytes
            || self.probes.try_reserve_exact(1).is_err()
        {
            self.dirty_all = true;
            return;
        }
        self.probes.push(NameBindingProbe {
            directory: projection.directory.clone(),
            key: key.clone(),
            kind: ProbeKind::ExactName,
            expected_observation: generation,
        });
    }
    pub fn has_probes(&self) -> bool {
        !self.probes.is_empty()
    }
    pub fn take_probes(&mut self) -> Result<Option<NameBindingProbeBatch>, BrowserFailure> {
        if self.probes.is_empty() {
            return Ok(None);
        }
        let count = self
            .probes
            .len()
            .min(self.policy.probes.per_operation.count);
        let mut probes = Vec::new();
        for probe in self.probes.iter().take(count) {
            probes.push(probe.clone());
            if NameBindingProbeBatch::new(probes.clone(), self.policy.probes).is_err() {
                probes.pop();
                break;
            }
        }
        if probes.is_empty() {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        self.probes.drain(..probes.len());
        NameBindingProbeBatch::new(probes, self.policy.probes).map(Some)
    }
    pub fn dirty_count(&self) -> usize {
        self.dirty.len() + usize::from(self.dirty_all)
    }
}
