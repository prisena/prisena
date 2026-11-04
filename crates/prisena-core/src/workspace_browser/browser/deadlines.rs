//! Pump deadlines share the launch predicates: a limited/paused lease must
//! neither spin on an expired timer nor start work before its recovery fence.
use super::*;

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    pub(super) fn deferred_deadline(&self, i: usize) -> Tick {
        let lease = &self.leases[i];
        if lease.deferred.as_ref().is_some_and(|work| work.foreground) {
            self.clock.now()
        } else {
            lease.recovery_not_before
        }
    }
    pub(super) fn calibration_interval(&self, i: usize) -> std::time::Duration {
        let lease = &self.leases[i];
        let watched = lease.traits.endpoint == EndpointKind::LocalVolume
            && lease.traits.enumeration.qualification.reason
                != Some(BrowserQualificationReason::LocalNetworkVolumePolling)
            && self.roots.iter().any(|root| {
                root.registration.window == lease.owner.window
                    && root.registration.root == lease.root
                    && root.local_watch_tracking
            });
        if watched {
            self.policy.local_tracking_interval(lease.interest)
        } else {
            lease.calibration_interval(self.policy)
        }
    }

    pub(super) fn automatic_deadline(&self, i: usize) -> Option<Tick> {
        let lease = &self.leases[i];
        let active = self.roots.iter().any(|root| {
            root.registration.window == lease.owner.window
                && root.registration.root == lease.root
                && matches!(root.state, BrowserRootState::Active)
        });
        let recovery = lease.pause.as_ref().is_none_or(|e| {
            matches!(
                e.code,
                BrowserErrorCode::EndpointUnavailable
                    | BrowserErrorCode::Throttled
                    | BrowserErrorCode::PermissionDenied
                    | BrowserErrorCode::CredentialUnavailable
                    | BrowserErrorCode::UnknownCause
                    | BrowserErrorCode::Limit
            )
        });
        // Only the existing original queued Pass history makes HDFS work
        // eligible for periodic calibration/recovery. A pause (including a
        // stale vault hint) or retained projection cannot admit a first Pass.
        // begin() records this identity after paid queue admission; partial
        // failures preserve it and capability invalidation clears it. Actual
        // first observes still use queue(), not this automatic deadline.
        if !active
            || !lease.receipt_delivered
            || lease.released
            || lease.rebound
            || lease.running.is_some()
            || lease.pending.is_some()
            || lease.acquisition_wait.is_some()
            || !recovery
            || lease.calibration != BrowserCalibrationMode::BudgetedWhileActivated
            || (lease.traits.endpoint == EndpointKind::Hdfs
                && !matches!(
                    lease.interest,
                    BrowserInterest::ForegroundDirect
                        | BrowserInterest::VisibleDirectory
                        | BrowserInterest::ExpandedDirectory
                ))
            || (lease.traits.endpoint == EndpointKind::Hdfs
                && lease.reconcile.enumeration.is_none())
        {
            return None;
        }
        let mut due = lease.next_due.max(lease.recovery_not_before);
        if lease.continuation.is_none() && !lease.reconcile.has_probes() {
            match lease.reconcile.coverage.progress {
                BrowserProgress::Available => {}
                BrowserProgress::CoverageLimited { .. } => {
                    due = due.max(lease.reconcile.requalification_at)
                }
                BrowserProgress::ProgressLimited { .. } => return None,
            }
        }
        Some(due)
    }

    /// Nearest native control deadline. Driver handoffs, commands, ACKs and
    /// hints notify the pump independently; no polling timer is needed for them.
    pub fn next_deadline(&self) -> Option<Tick> {
        let now = self.clock.now();
        let mut next = self.scheduler.next_deadline_for(now, |id| {
            self.leases.iter().any(|lease| {
                lease.receipt_delivered
                    && lease.pending.as_ref().is_some_and(|p| p.request.id == id)
            })
        });
        let mut include = |due| {
            next = Some(next.map_or(due, |at| at.min(due)));
        };
        if let Some(due) = self.scheduler.retirement_deadline(now, |window| {
            self.owners.iter().any(|o| o.native.window == window)
        }) {
            include(due);
        }
        for running in &self.retired {
            if let Some(due) = running.next_deadline(now) {
                include(due);
            }
        }
        for (i, lease) in self.leases.iter().enumerate() {
            if let Some(due) = lease.confirmation_deadline {
                include(due);
            }
            if let Some(running) = &lease.running {
                if let Some(due) = running.next_deadline(now) {
                    include(due);
                }
                continue;
            }
            if let Some(pending) = &lease.pending {
                include(pending.request.reservation_deadline);
                continue;
            }
            if !lease.receipt_delivered || lease.released || lease.rebound {
                continue;
            }
            if let Some((account, class)) = &lease.acquisition_wait {
                include(
                    self.scheduler
                        .s3_acquisition_deadline(account, *class, now)
                        .unwrap_or_else(|| after(now, super::super::policy::IDLE_PUMP_INTERVAL)),
                );
                continue;
            }
            if lease.deferred.is_some()
                || (lease.window_after.is_some() && lease.continuation.is_some())
            {
                include(self.deferred_deadline(i));
            }
            if let Some(due) = self.automatic_deadline(i) {
                include(due);
            }
        }
        next.map(|at| at.max(now))
    }
}
