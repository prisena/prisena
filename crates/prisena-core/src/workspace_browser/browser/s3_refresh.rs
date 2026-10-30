//! A window calibration must not consume the user's forward enumeration Pass.
use super::*;

pub(super) struct S3Refresh<C> {
    pub reconcile: Reconcile,
    pub continuation: Option<Continuation<C>>,
    pub scope: NativeScope,
    pub started_at: Option<i64>,
}

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    pub(crate) fn credentials_locked(&mut self) {
        // A notification is a hint, not a permanently cached authority gate.
        // An out-of-order/missed unlock must still recover through a budgeted
        // fresh resolution. The native vault enforces lock at acquisition.
        for lease in &mut self.leases {
            if lease.acquisition == BrowserLeaseAcquisition::FreshPerOperation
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
        let scope = if lease.traits.endpoint == EndpointKind::S3GeneralBucket {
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
            // Unknown compatible ordering cannot authorize StartAfter. Refresh
            // only its bounded prefix, without claiming coverage of deeper rows.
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
