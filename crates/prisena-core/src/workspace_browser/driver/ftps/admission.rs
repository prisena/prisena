use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use prisena_storage_access::ftps::{
    FtpsBrowseAdmission, FtpsBrowseStep, FtpsBrowseTicket, FtpsCleanupAllowance, FtpsCleanupStep,
    FtpsCleanupTicket, FtpsDirectoryWindow, FtpsListingCounts,
};
use prisena_storage_access::{OperationUsage, StorageFailure};
use tokio::sync::mpsc;

use crate::workspace_browser::{authority::add_cost, contract::*, policy::failure, wire::*};

use super::super::storage::StorageStop;
use super::ftps_failure;

pub(super) struct ObservedWindow {
    pub page: FtpsDirectoryWindow,
    pub evidence: ObservationEvidence,
}

#[derive(Default)]
pub(super) struct BrowseFacts {
    pub cost: WorkCost,
    pub refusal: Option<BrowserFailure>,
    pub qualification: Option<BrowserQualificationReason>,
    pub completion: Option<ObservationEvidence>,
    pub unrepresentable_entries: u32,
}

#[derive(Clone)]
pub(super) struct BrowseAdmission {
    authority: Arc<dyn OperationAuthority>,
    slice: Arc<OperationSlice>,
    stop: StorageStop,
    reserve_attempt: bool,
    windows: mpsc::Sender<ObservedWindow>,
    facts: Arc<Mutex<BrowseFacts>>,
}

impl BrowseAdmission {
    pub(super) fn new(
        authority: Arc<dyn OperationAuthority>,
        slice: Arc<OperationSlice>,
        stop: StorageStop,
        reserve_attempt: bool,
        windows: mpsc::Sender<ObservedWindow>,
    ) -> Self {
        Self {
            authority,
            slice,
            stop,
            reserve_attempt,
            windows,
            facts: Arc::default(),
        }
    }

    pub(super) fn facts(&self) -> MutexGuard<'_, BrowseFacts> {
        self.facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn refused(&self, reason: BrowserFailure) -> StorageFailure {
        self.facts().refusal.get_or_insert(reason);
        StorageFailure::Canceled
    }
}

impl FtpsBrowseAdmission for BrowseAdmission {
    fn reserves_foreground_attempt(&self) -> bool {
        self.reserve_attempt
    }

    fn admit(
        &self,
        step: FtpsBrowseStep,
        wire_ceiling: u64,
    ) -> Result<Box<dyn FtpsBrowseTicket>, StorageFailure> {
        let action = match step {
            FtpsBrowseStep::Authenticate => AccessAction::Authenticate,
            FtpsBrowseStep::List => AccessAction::Enumerate,
        };
        let ticket = self
            .authority
            .admit_request(
                &self.slice,
                RequestIntent {
                    action,
                    scope: NativeScope::Directory,
                    attempt: 1,
                    requested_deadline: self.slice.deadline,
                    reserved_input_bytes: wire_ceiling,
                },
            )
            .map_err(|error| self.refused(error))?;
        Ok(Box::new(AdmittedRequest {
            admission: self.clone(),
            ticket,
            step,
        }))
    }

    fn admit_cleanup(
        &self,
        step: FtpsCleanupStep,
    ) -> Result<Box<dyn FtpsCleanupTicket>, StorageFailure> {
        if step != FtpsCleanupStep::JoinTask
            && matches!(
                self.stop.reason(),
                Some(StopReason::Revoked | StopReason::Rebinding)
            )
        {
            return Err(StorageFailure::Revoked);
        }
        let action = match step {
            FtpsCleanupStep::Abort => CleanupAction::AbortOwnedTransfer,
            FtpsCleanupStep::Synchronize => CleanupAction::ConsumeFinalControlReply,
            FtpsCleanupStep::Quit => CleanupAction::CloseOwnedChannel,
            FtpsCleanupStep::JoinTask => CleanupAction::JoinOwnedTask,
        };
        let ticket = self
            .authority
            .admit_cleanup(self.slice.id, action)
            .map_err(|_| StorageFailure::Canceled)?;
        let now = self.authority.clock().now();
        let deadline = Instant::now()
            + Duration::from_millis(ticket.allowance.deadline.0.saturating_sub(now.0));
        Ok(Box::new(AdmittedCleanup {
            admission: self.clone(),
            ticket,
            deadline,
        }))
    }
}

struct AdmittedRequest {
    admission: BrowseAdmission,
    ticket: DispatchTicket,
    step: FtpsBrowseStep,
}

impl FtpsBrowseTicket for AdmittedRequest {
    fn admit_window(&self) -> Result<(), StorageFailure> {
        if self.step != FtpsBrowseStep::List {
            return Err(StorageFailure::Protocol);
        }
        self.admission
            .authority
            .admit_delivery(&self.ticket)
            .map_err(|refused| self.admission.refused(refused.failure))
    }

    fn deliver(
        &self,
        page: FtpsDirectoryWindow,
    ) -> Pin<Box<dyn Future<Output = Result<(), StorageFailure>> + Send + '_>> {
        Box::pin(async move {
            let admission = &self.admission;
            let slot = admission
                .windows
                .reserve()
                .await
                .map_err(|_| StorageFailure::Canceled)?;
            self.admit_window()?;
            slot.send(ObservedWindow {
                page,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: self.ticket.dispatched_at,
                        end: admission.authority.clock().now(),
                    },
                    native_sequence: NativeObservationSequence(self.ticket.id.0),
                    entry_generation: None,
                    directory_epoch: self.ticket.directory_epoch,
                    capability_epoch: self.ticket.capability_epoch,
                },
            });
            Ok(())
        })
    }

    fn complete(
        self: Box<Self>,
        usage: OperationUsage,
        counts: FtpsListingCounts,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure> {
        let admission = &self.admission;
        let original = result.map_err(ftps_failure);
        let cost = WorkCost {
            authentications: usage.sign_ins,
            logical_requests: usage.logical_requests,
            physical_attempts: usage.physical_attempts,
            source_bytes: usage.wire_bytes,
            entries: u64::from(counts.inspected_entries),
            ..WorkCost::default()
        };
        {
            let mut facts = admission.facts();
            add_cost(&mut facts.cost, cost);
            facts.unrepresentable_entries = counts.unrepresentable_entries;
            facts.qualification = original
                .as_ref()
                .err()
                .and_then(|error| error.qualification_reason);
        }
        let outcome = RequestOutcome {
            completed_at: admission.authority.clock().now(),
            result: original.clone(),
            cost,
        };
        match admission.authority.complete_request(self.ticket, outcome) {
            CompletionDecision::Observed(observed) => {
                if self.step == FtpsBrowseStep::List {
                    admission.facts().completion = Some(observed.evidence);
                }
                Ok(())
            }
            CompletionDecision::Refused(refused) if original == Err(refused.failure.clone()) => {
                Ok(())
            }
            CompletionDecision::Refused(refused) => Err(admission.refused(refused.failure)),
            CompletionDecision::InvalidTicket(_) => {
                Err(admission.refused(failure(BrowserErrorCode::Protocol)))
            }
        }
    }
}

struct AdmittedCleanup {
    admission: BrowseAdmission,
    ticket: CleanupTicket,
    deadline: Instant,
}

impl FtpsCleanupTicket for AdmittedCleanup {
    fn allowance(&self) -> FtpsCleanupAllowance {
        FtpsCleanupAllowance {
            bytes: self.ticket.allowance.bytes,
            calls: self.ticket.allowance.calls,
            deadline: self.deadline,
        }
    }

    fn complete(self: Box<Self>, bytes: u64, calls: u64) {
        let cost = WorkCost {
            cleanup_calls: calls,
            cleanup_bytes: bytes,
            ..WorkCost::default()
        };
        let _ = self.admission.authority.complete_cleanup(self.ticket, cost);
        add_cost(&mut self.admission.facts().cost, cost);
    }
}
