//! A window calibration must not consume the user's forward enumeration Pass.
use super::*;

pub(super) struct S3Refresh<C> {
    pub reconcile: Reconcile,
    pub continuation: Option<Continuation<C>>,
    pub scope: NativeScope,
    pub started_at: Option<i64>,
}

impl<D: NamespaceDriver> Lease<D> {
    pub(super) fn resume_mounted_next(&mut self, now: Tick) {
        if self.is_s3()
            && self.acquisition == BrowserLeaseAcquisition::MountedRootGeneration
            && self.window_after.is_some()
            && self.continuation.is_some()
            && self.pause.as_ref().is_some_and(|e| {
                e.code == BrowserErrorCode::CredentialUnavailable
                    || (e.code == BrowserErrorCode::Limit
                        && e.limiting_axis == Some(BrowserLimitReason::Requests))
            })
        {
            // A pending user Next uses already issued material; calibration's
            // acquisition fence must not delay it after that work has drained.
            self.acquisition_wait = None;
            self.recovery_not_before = now;
            if self.deferred.as_ref().is_none_or(|work| !work.foreground) {
                self.deferred = Some(DeferredWork::automatic(OperationPurpose::Advance));
            }
        }
    }
    pub(super) fn is_s3(&self) -> bool {
        matches!(
            self.traits.endpoint,
            EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
        )
    }
    pub(super) fn operation_class(&self, purpose: OperationPurpose) -> BrowserInterest {
        if self.is_s3() && purpose == OperationPurpose::Advance {
            BrowserInterest::ForegroundDirect
        } else if (self.s3_refresh.is_some()
            || (self.is_s3() && purpose == OperationPurpose::RequalifyLimitedScope))
            && self.interest == BrowserInterest::ForegroundDirect
        {
            BrowserInterest::VisibleDirectory
        } else {
            self.interest
        }
    }
    pub(super) fn calibration_interval(&self, policy: Policy) -> std::time::Duration {
        if self.is_s3() {
            s3_refresh_interval(policy, self.interest)
        } else if self.traits.endpoint == EndpointKind::Sftp {
            policy.sftp_calibration_interval(self.interest)
        } else if self.traits.endpoint == EndpointKind::Ftps {
            policy.ftps_calibration_interval(self.interest)
        } else {
            policy.calibration_interval(self.interest)
        }
    }
    /// SFTP recovery backs off exponentially from its calibration floor,
    /// whatever failed: every attempt is a new connection and login (WP10b
    /// review; D8 value, adopted 2026-10-31). Other sources keep their recovery rule.
    pub(super) fn recovery_interval(
        &self,
        policy: Policy,
        error: &BrowserFailure,
    ) -> std::time::Duration {
        if self.traits.endpoint == EndpointKind::Sftp {
            policy.sftp_recovery_interval(self.interest, self.recovery_failures)
        } else if self.traits.endpoint == EndpointKind::Ftps {
            policy.ftps_recovery_interval(self.interest, self.recovery_failures)
        } else {
            policy.recovery_interval(error, self.recovery_failures, self.interest)
        }
    }
    pub(super) fn checkpoint_payment(&self, payment: &Reservation) -> Option<Reservation> {
        (!self.is_s3()).then(|| payment.clone())
    }
    pub(super) fn operation_acquisition(
        &self,
        purpose: OperationPurpose,
    ) -> BrowserLeaseAcquisition {
        operation_acquisition(self.traits.endpoint, self.acquisition, purpose)
    }
    pub(super) fn displayed_reconcile(&self) -> &Reconcile {
        self.s3_refresh
            .as_ref()
            .map_or(&self.reconcile, |parked| &parked.reconcile)
    }
    pub(super) fn retire_calibration(&mut self) {
        if let Some(parked) = self.s3_refresh.take() {
            self.reconcile = parked.reconcile;
            self.continuation = None;
        }
    }
    pub(super) fn retired_calibration(&self, pass: PassId) -> bool {
        matches!(
            self.traits.endpoint,
            EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
        ) && self.reconcile.enumeration != Some(pass)
    }
}

fn operation_acquisition(
    endpoint: EndpointKind,
    configured: BrowserLeaseAcquisition,
    purpose: OperationPurpose,
) -> BrowserLeaseAcquisition {
    if configured != BrowserLeaseAcquisition::NoCredential
        && matches!(
            endpoint,
            EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
        )
        && matches!(
            purpose,
            OperationPurpose::Reconcile | OperationPurpose::RequalifyLimitedScope
        )
    {
        BrowserLeaseAcquisition::FreshPerOperation
    } else {
        configured
    }
}

#[cfg(test)]
#[test]
fn s3_reconciliation_keeps_unsigned_roots_on_their_saved_acquisition_profile() {
    for purpose in [
        OperationPurpose::Reconcile,
        OperationPurpose::RequalifyLimitedScope,
    ] {
        assert_eq!(
            operation_acquisition(
                EndpointKind::S3Compatible,
                BrowserLeaseAcquisition::NoCredential,
                purpose
            ),
            BrowserLeaseAcquisition::NoCredential,
        );
        assert_eq!(
            operation_acquisition(
                EndpointKind::S3GeneralBucket,
                BrowserLeaseAcquisition::MountedRootGeneration,
                purpose
            ),
            BrowserLeaseAcquisition::FreshPerOperation,
        );
    }
}

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    pub(super) fn note_acquisition_wait(
        &mut self,
        i: usize,
        pending: &Pending<D::Continuation>,
        error: &BrowserFailure,
    ) {
        let request = &pending.request;
        if self.s3_source(i)
            && error.code == BrowserErrorCode::Limit
            && error.limiting_axis == Some(BrowserLimitReason::Requests)
        {
            self.leases[i].queue_age = Some(pending.queued_at);
            self.leases[i].acquisition_wait = Some((
                Account::directory(&request.directory, request.binding.as_ref(), request.pass),
                request.scheduling_class,
            ));
        }
    }
    pub(super) fn retry_acquisition_waiters(&mut self) {
        for lease in &mut self.leases {
            if !lease.released
                && !lease.rebound
                && lease
                    .acquisition_wait
                    .as_ref()
                    .is_some_and(|(account, class)| {
                        self.scheduler
                            .s3_acquisition_ready(account, *class, self.clock.now())
                    })
            {
                lease.acquisition_wait = None;
                lease.next_due = self.clock.now();
                lease.recovery_not_before = self.clock.now();
            }
        }
    }
    pub(super) fn restore_unstarted(
        &mut self,
        i: usize,
        running: &Running<D>,
        code: BrowserErrorCode,
    ) -> bool {
        let lease = &mut self.leases[i];
        if lease.released
            || lease.rebound
            || lease.retired_calibration(running.pass)
            || running
                .reason()
                .is_some_and(|r| !matches!(r, StopReason::Capacity | StopReason::Deadline))
            || !matches!(
                code,
                BrowserErrorCode::Limit
                    | BrowserErrorCode::CredentialUnavailable
                    | BrowserErrorCode::OperationExpired
                    | BrowserErrorCode::EndpointUnavailable
                    | BrowserErrorCode::Throttled
                    | BrowserErrorCode::PermissionDenied
            )
        {
            return false;
        }
        let work = running
            .unstarted
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        let Some(NamespaceWork::Enumerate(start)) = work else {
            return false;
        };
        if let EnumerationStart::Continuation(value) = start {
            lease.continuation = Some(Continuation {
                value,
                _payment: if matches!(
                    lease.traits.endpoint,
                    EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
                ) {
                    None
                } else {
                    Some(running.payment.clone())
                },
            });
        }
        if (lease.is_s3() || lease.calibration == BrowserCalibrationMode::BudgetedWhileActivated)
            && lease.deferred.as_ref().is_none_or(|work| !work.foreground)
        {
            lease.deferred = Some(DeferredWork::automatic(running.purpose));
        }
        true
    }
    pub(super) fn s3_source(&self, i: usize) -> bool {
        self.leases[i].is_s3()
    }
    pub(super) fn restore_pending(&mut self, i: usize, pending: Pending<D::Continuation>) {
        let purpose = pending.request.purpose;
        if !self.leases[i].released
            && !self.leases[i].rebound
            && let NamespaceWork::Enumerate(EnumerationStart::Continuation(value)) = pending.work
        {
            self.leases[i].continuation = Some(Continuation {
                value,
                _payment: pending.previous_payment,
            });
        }
        self.restore_s3_refresh(i);
        if !self.leases[i].released
            && !self.leases[i].rebound
            && (self.leases[i].is_s3()
                || self.leases[i].calibration == BrowserCalibrationMode::BudgetedWhileActivated)
            && self.leases[i]
                .deferred
                .as_ref()
                .is_none_or(|work| !work.foreground)
        {
            self.leases[i].deferred = Some(DeferredWork::automatic(purpose));
        }
        self.leases[i].resume_mounted_next(self.clock.now());
    }
    pub(super) fn queue_s3_calibration(&mut self, i: usize) -> Result<(), BrowserFailure> {
        let lease = &self.leases[i];
        let needs_forward = lease.continuation.is_none()
            && matches!(
                lease.reconcile.coverage.traversal,
                BrowserTraversal::NotStarted | BrowserTraversal::Partial { .. }
            )
            || (lease.continuation.is_none() && lease.reconcile.applied.is_none());
        if needs_forward {
            let limited = !matches!(
                lease.reconcile.coverage.progress,
                BrowserProgress::Available
            );
            self.queue(i, OperationPurpose::RequalifyLimitedScope, limited)
        } else {
            self.queue_s3_refresh(i)
        }
    }
    pub(crate) fn credentials_locked(&mut self) {
        // A notification is a hint, not a permanently cached authority gate.
        // An out-of-order/missed unlock must still recover through a budgeted
        // fresh resolution. The native vault enforces lock at acquisition.
        for lease in &mut self.leases {
            if matches!(
                lease.traits.endpoint,
                EndpointKind::S3GeneralBucket | EndpointKind::S3Compatible
            ) && lease.calibration == BrowserCalibrationMode::BudgetedWhileActivated
                && !lease.released
                && !lease.rebound
                && lease
                    .pause
                    .as_ref()
                    .is_none_or(|e| e.code == BrowserErrorCode::CredentialUnavailable)
            {
                // No StopHandle or completion fence changes: a running
                // operation may still publish under its original S3 rule.
                lease.pause = Some(failure(BrowserErrorCode::CredentialUnavailable));
            }
        }
    }
    pub(crate) fn credentials_available(&mut self) {
        // This is a recovery hint only. Acquisition, quota, Generation and
        // revoke fences are still checked by the next paid finite operation.
        self.authority.set_vault_locked(false);
        for lease in &mut self.leases {
            if lease
                .pause
                .as_ref()
                .is_some_and(|e| e.code == BrowserErrorCode::CredentialUnavailable)
            {
                lease.pause = None;
                lease.next_due = self.clock.now();
                lease.recovery_not_before = self.clock.now();
            }
        }
    }
    pub(super) fn queue_s3_refresh(&mut self, i: usize) -> Result<(), BrowserFailure> {
        let lease = &self.leases[i];
        // Pay the new window baseline and boundary copies while the forward
        // Pass remains resident. No directory-sized source scan is introduced.
        self.fund_lease(
            i,
            Reconcile::baseline_bytes(&lease.projection)
                .saturating_add(self.policy.locators.raw_name_bytes.saturating_mul(4)),
        )?;
        let scope = if lease.traits.endpoint == EndpointKind::S3GeneralBucket
            && lease.traits.positioning.value == Some(Positioning::StartAfter)
        {
            let page = lease.projection.window_page(
                lease.rows,
                &lease.query,
                lease.window_anchor.as_ref(),
            );
            let first = page
                .entries
                .first()
                .and_then(|e| lease.projection.by_id(&e.display_id));
            let last = page
                .entries
                .last()
                .and_then(|e| lease.projection.by_id(&e.display_id));
            match (first, last) {
                (Some(first), Some(last)) => NativeScope::KeyRange {
                    after: lease
                        .projection
                        .rows
                        .iter()
                        .filter(|r| r.native.key.name.bytes() < first.native.key.name.bytes())
                        .max_by(|a, b| a.native.key.name.bytes().cmp(b.native.key.name.bytes()))
                        .map(|r| r.native.key.clone()),
                    through: Some(last.native.key.clone()),
                },
                _ => NativeScope::Directory,
            }
        } else {
            // A forward-only source refreshes the bounded directory scope.
            NativeScope::Directory
        };
        let lease = &mut self.leases[i];
        lease.s3_refresh = Some(S3Refresh {
            reconcile: std::mem::replace(&mut lease.reconcile, Reconcile::new(self.policy)),
            continuation: lease.continuation.take(),
            scope,
            started_at: unix_ms(),
        });
        if let Err(error) = self.queue(i, OperationPurpose::Reconcile, false) {
            self.restore_s3_refresh(i);
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn restore_s3_refresh(&mut self, i: usize) {
        let lease = &mut self.leases[i];
        let Some(mut parked) = lease.s3_refresh.take() else {
            return;
        };
        if lease.pause.is_none()
            && matches!(
                lease.reconcile.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            )
            && let (Some(started_at_unix_ms), Some(finished_at_unix_ms)) =
                (parked.started_at, unix_ms())
            && finished_at_unix_ms >= started_at_unix_ms
        {
            lease.last_calibration = Some(BrowserCalibration {
                scope: super::super::evidence::wire_scope(&parked.scope),
                started_at_unix_ms,
                finished_at_unix_ms,
            });
        }
        // Only applied observations advance freshness. A failed or truncated
        // range cannot replace the forward Pass's coverage/omission evidence.
        if let Some(applied) = lease.reconcile.applied.take() {
            // Exhausting this one-page calibration is an ordinary bounded
            // observation, not endpoint failure or a reason for 1 s retries.
            // It supplies no completed-range calibration or negative evidence.
            if lease.pause.as_ref().is_some_and(|e| {
                e.code == BrowserErrorCode::Limit
                    && matches!(
                        e.limiting_axis,
                        Some(BrowserLimitReason::Requests | BrowserLimitReason::Entries)
                    )
            }) {
                lease.pause = None;
            }
            parked.reconcile.applied = Some(applied);
        }
        lease.reconcile = parked.reconcile;
        lease.continuation = parked.continuation;
    }
}

fn unix_ms() -> Option<i64> {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis(),
    )
    .ok()
}

fn s3_refresh_interval(policy: Policy, interest: BrowserInterest) -> std::time::Duration {
    // D8 value adopted 2026-10-31 under owner delegation, revisable by measurement. The existing four-acquisitions/minute
    // Binding quota rules out the common 5-second visible cadence. Leave room
    // for explicit work: visible 30 s, expanded 60 s, background 120 s. These
    // are quota-derived floors, not a measured latency or freshness SLA.
    policy.calibration_interval(interest).max(match interest {
        BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
            std::time::Duration::from_secs(30)
        }
        BrowserInterest::ExpandedDirectory => std::time::Duration::from_secs(60),
        _ => std::time::Duration::from_secs(120),
    })
}
