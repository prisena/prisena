//! One current-Query source lifecycle. Registration precedes scheduling; only
//! the actual queued/running closure drops its move-only activity at cleanup.
use super::*;
use datafusion::error::DataFusionError;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Phase {
    #[default]
    Open,
    Closing,
    Final,
    Done,
}
pub(super) fn check(shared: &Shared, phase: Phase) -> Result<(), TableReadError> {
    let account = shared.account();
    if account.fault {
        return Err(TableReadError::refused(TableReadRefusal::Accounting));
    }
    if account.phase != phase {
        return Err(TableReadError::refused(TableReadRefusal::Closed));
    }
    Ok(())
}

/// Non-cloneable and Send. Move this into the actual scheduled closure and drop
/// it AFTER reader/callback/Session cleanup. An awaiting future is not activity.
pub struct TableActivity {
    scope: QueryTableReads,
}
impl TableActivity {
    pub fn check(&self) -> Result<(), TableReadError> {
        check(&self.scope.0, Phase::Open)
    }
    pub fn record_failure(&self, error: &TableReadError) {
        self.scope.0.remember(error);
    }
    pub(crate) fn scope(&self) -> &QueryTableReads {
        &self.scope
    }
    pub(crate) async fn closing(&self) {
        self.scope.closing().await;
    }
    pub(crate) fn record_fault(&self) {
        self.scope.0.account().fault = true;
    }
}
impl Drop for TableActivity {
    fn drop(&mut self) {
        let mut account = self.scope.0.account();
        if std::thread::panicking() {
            account.fault = true;
        }
        if let Some(active) = account.active.checked_sub(1) {
            account.active = active;
        } else {
            account.fault = true;
        }
        let drained = account.active == 0;
        drop(account);
        if drained {
            self.scope.0.drained.notify_waiters();
        }
    }
}

/// The unique right to await cleanup. Dropping it never reopens registration.
pub struct ClosingTableReads {
    scope: QueryTableReads,
}
/// The unique right to perform final Required verification after actual cleanup.
pub struct QuiescentTableReads {
    scope: QueryTableReads,
}
/// A completed source fence, carrying observations and identity only. It owns no
/// read-capable scope/input/Job and releases no independently retained payload.
pub struct VerifiedTableFence {
    input_identity: u64,
    snapshot: QueryReadSnapshot,
}
impl VerifiedTableFence {
    pub fn matches_input(&self, input: &FrozenTableInput) -> bool {
        self.input_identity == input.identity
    }
    pub fn snapshot(&self) -> QueryReadSnapshot {
        self.snapshot
    }
}
impl QueryTableReads {
    pub(crate) fn execution_error(&self, cause: TableReadError) -> DataFusionError {
        struct FundedActivityError {
            cause: TableReadError,
            _lease: PlanningLease,
        }
        impl fmt::Debug for FundedActivityError {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(&self.cause, f)
            }
        }
        impl fmt::Display for FundedActivityError {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.cause, f)
            }
        }
        impl std::error::Error for FundedActivityError {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.cause)
            }
        }
        match self
            .0
            .planning
            .reserve(std::mem::size_of::<FundedActivityError>())
        {
            Ok(lease) => DataFusionError::External(Box::new(FundedActivityError {
                cause,
                _lease: lease,
            })),
            Err(error) => error.execution_error(),
        }
    }
    pub fn register_activity(&self) -> Result<TableActivity, TableReadError> {
        let mut account = self.0.account();
        if account.fault {
            return Err(TableReadError::refused(TableReadRefusal::Accounting));
        }
        if account.phase != Phase::Open {
            return Err(TableReadError::refused(TableReadRefusal::Closed));
        }
        account.active = account.active.checked_add(1).ok_or_else(|| {
            account.fault = true;
            TableReadError::refused(TableReadRefusal::Accounting)
        })?;
        Ok(TableActivity {
            scope: self.clone(),
        })
    }
    /// Prevent new work and wake blocked producers/checkpoints. This does not
    /// join a Tokio task or pretend that dropping its awaiter finished it.
    pub fn request_close(&self) {
        let mut account = self.0.account();
        if account.phase == Phase::Open {
            account.phase = Phase::Closing;
        }
        drop(account);
        self.0.closing.notify_waiters();
    }
    /// Claim the one final-verification path, including after an idempotent
    /// stop-only request. Repeated requests never mint a second final token.
    pub fn close(&self) -> Result<ClosingTableReads, TableReadError> {
        let mut account = self.0.account();
        if !matches!(account.phase, Phase::Open | Phase::Closing) || account.closing_claimed {
            return Err(TableReadError::refused(TableReadRefusal::Closed));
        }
        account.phase = Phase::Closing;
        account.closing_claimed = true;
        drop(account);
        self.0.closing.notify_waiters();
        Ok(ClosingTableReads {
            scope: self.clone(),
        })
    }
    pub(crate) fn check_open(&self) -> Result<(), TableReadError> {
        check(&self.0, Phase::Open)
    }
    pub(crate) async fn closing(&self) {
        let notified = self.0.closing.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.0.account().phase == Phase::Open {
            notified.await;
        }
    }
}
impl ClosingTableReads {
    pub async fn wait(self) -> Result<QuiescentTableReads, TableReadError> {
        loop {
            let notified = self.scope.0.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut account = self.scope.0.account();
                if account.active == 0 {
                    if let Some(error) = &account.first_failure {
                        return Err(error.clone());
                    }
                    if account.fault
                        || account.metadata.in_flight != 0
                        || account.data.in_flight != 0
                        || account.phase != Phase::Closing
                    {
                        return Err(TableReadError::refused(TableReadRefusal::Accounting));
                    }
                    account.phase = Phase::Final;
                    break;
                }
            }
            notified.await;
        }
        Ok(QuiescentTableReads { scope: self.scope })
    }
}
impl QuiescentTableReads {
    pub fn verify_final(
        self,
        input: &FrozenTableInput,
        current_job: &JobExecutionContext,
    ) -> Result<VerifiedTableFence, TableReadError> {
        self.verify_final_inner(input, JobGate::Current(current_job))
    }
    pub(super) fn verify_final_inner(
        self,
        input: &FrozenTableInput,
        job: JobGate<'_>,
    ) -> Result<VerifiedTableFence, TableReadError> {
        let result = verification::verify(&self.scope, input, job, Phase::Final);
        self.scope.0.account().phase = Phase::Done;
        result?;
        Ok(VerifiedTableFence {
            input_identity: input.identity,
            snapshot: self.scope.snapshot(),
        })
    }
}
