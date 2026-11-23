use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use prisena_storage_access::sftp::{SftpBrowseAdmission, SftpBrowseStep, SftpBrowseTicket};
use prisena_storage_access::{OperationUsage, StorageFailure};

use crate::workspace_browser::{authority::add_cost, contract::*, policy::failure, wire::*};

use super::sftp_failure;

#[derive(Default)]
pub(super) struct ReceivedPages {
    pub pages: VecDeque<DirectoryPage>,
    pub cost: WorkCost,
    pub failure: Option<BrowserFailure>,
    last_reply: Option<ObservationEvidence>,
}

pub(super) struct DirectoryPage {
    pub entries: usize,
    pub omissions: OmissionCounts,
    pub evidence: ObservationEvidence,
}

#[derive(Clone)]
pub(super) struct BrowseAdmission {
    authority: Arc<dyn OperationAuthority>,
    slice: Arc<OperationSlice>,
    reserve_attempt: bool,
    received: Arc<Mutex<ReceivedPages>>,
}

impl BrowseAdmission {
    pub fn new(
        authority: Arc<dyn OperationAuthority>,
        slice: Arc<OperationSlice>,
        reserve_attempt: bool,
    ) -> Self {
        Self {
            authority,
            slice,
            reserve_attempt,
            received: Arc::default(),
        }
    }

    pub fn take_received(&self) -> ReceivedPages {
        std::mem::take(&mut *self.received())
    }

    fn received(&self) -> MutexGuard<'_, ReceivedPages> {
        self.received
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn refused(&self, reason: BrowserFailure) -> StorageFailure {
        self.received().failure.get_or_insert(reason);
        StorageFailure::Canceled
    }
}

impl SftpBrowseAdmission for BrowseAdmission {
    fn reserves_foreground_attempt(&self) -> bool {
        self.reserve_attempt
    }

    fn admit(
        &self,
        step: SftpBrowseStep,
        wire_ceiling: u64,
    ) -> Result<Box<dyn SftpBrowseTicket>, StorageFailure> {
        let cleanup = match step {
            SftpBrowseStep::CloseDirectory => Some(CleanupAction::CloseOwnedHandle),
            SftpBrowseStep::SendEof => Some(CleanupAction::CloseOwnedChannel),
            SftpBrowseStep::JoinConnection => Some(CleanupAction::JoinOwnedTask),
            _ => None,
        };
        let ticket = if let Some(action) = cleanup {
            let ticket = self
                .authority
                .admit_cleanup(self.slice.id, action)
                .map_err(|error| self.refused(error))?;
            if wire_ceiling > ticket.allowance.bytes {
                let _ = self.authority.complete_cleanup(ticket, WorkCost::default());
                return Err(self.refused(crate::workspace_browser::policy::limited(
                    BrowserLimitReason::Bytes,
                )));
            }
            Ticket::Cleanup(ticket)
        } else {
            let action = if step == SftpBrowseStep::Authenticate {
                AccessAction::Authenticate
            } else {
                AccessAction::Enumerate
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
            Ticket::Request(ticket)
        };
        Ok(Box::new(AdmittedStep {
            admission: self.clone(),
            ticket,
            step,
        }))
    }

    fn directory_page(&self, entries: usize, inspected: u32, omitted: u32) {
        let mut received = self.received();
        let Some(evidence) = received.last_reply.take() else {
            received.failure = Some(failure(BrowserErrorCode::Protocol));
            return;
        };
        received.cost.entries += u64::from(inspected);
        received.pages.push_back(DirectoryPage {
            entries,
            evidence,
            omissions: OmissionCounts {
                unrepresentable: u64::from(omitted),
                ..OmissionCounts::default()
            },
        });
    }
}

enum Ticket {
    Request(DispatchTicket),
    Cleanup(CleanupTicket),
}

struct AdmittedStep {
    admission: BrowseAdmission,
    ticket: Ticket,
    step: SftpBrowseStep,
}

impl SftpBrowseTicket for AdmittedStep {
    fn complete(
        self: Box<Self>,
        usage: OperationUsage,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure> {
        let admission = &self.admission;
        let mut cost = WorkCost {
            authentications: usage.sign_ins,
            logical_requests: usage.logical_requests,
            physical_attempts: usage.physical_attempts,
            source_bytes: usage.wire_bytes,
            ..WorkCost::default()
        };
        match self.ticket {
            Ticket::Request(ticket) => {
                let outcome = RequestOutcome {
                    completed_at: admission.authority.clock().now(),
                    result: result.clone().map_err(sftp_failure),
                    cost,
                };
                match admission.authority.complete_request(ticket, outcome) {
                    CompletionDecision::Observed(observed) => {
                        if self.step == SftpBrowseStep::ReadDirectory {
                            admission.received().last_reply = Some(observed.evidence);
                        }
                    }
                    CompletionDecision::Refused(refused) => {
                        if let Err(original) = result
                            && sftp_failure(original.clone()) == refused.failure
                        {
                            // A canceled inner future may belong to a typed
                            // transport timeout that is mapped by its caller.
                            return Err(original);
                        }
                        return Err(admission.refused(refused.failure));
                    }
                    CompletionDecision::InvalidTicket(_) => {
                        return Err(admission.refused(failure(BrowserErrorCode::Protocol)));
                    }
                }
            }
            Ticket::Cleanup(ticket) => {
                cost.cleanup_calls = match self.step {
                    SftpBrowseStep::CloseDirectory => u64::from(usage.physical_attempts != 0),
                    SftpBrowseStep::SendEof => ticket.allowance.calls,
                    _ => 0,
                };
                cost.cleanup_bytes = usage.wire_bytes;
                let over_limit = cost.cleanup_bytes > ticket.allowance.bytes;
                admission
                    .authority
                    .complete_cleanup(ticket, cost)
                    .map_err(|_| admission.refused(failure(BrowserErrorCode::Protocol)))?;
                if over_limit {
                    return Err(admission.refused(crate::workspace_browser::policy::limited(
                        BrowserLimitReason::Bytes,
                    )));
                }
            }
        }
        add_cost(&mut admission.received().cost, cost);
        Ok(())
    }
}
