//! One-use actual Job registration, range right delivery and reaped completion.
//! The concrete Core caller prepays native/transient/transport owners before
//! entering; these private tokens create no Source, grant, account or capacity.
use super::{HostChannelJob, WorkerConnectionError as E};
use crate::hdfs_reader_startup::{ReaderExecutionReap, ReaderRangeEndpoint};
use prisena_format_plugin_contract::{
    grpc_wire::{
        AckDisposition, SupplyReaderCompletionRequest, SupplyReaderPartitionRequest,
        SupplyReaderRangeRequest, job_request,
    },
    hdfs_reader_source::ReaderOutcome,
    reader_grant::{DescriptorTicket, GRANT_BYTES, Grant},
    reader_partition::{
        COMPLETION_RECEIPT_BYTES, FormatPartitionGrant, HostCompletionReceipt,
        PARTITION_GRANT_BYTES,
    },
    reader_range::FrozenSource,
};
use std::{
    alloc::Layout,
    os::fd::AsFd,
    sync::{Arc, Weak, atomic::Ordering},
};
type Result<T> = std::result::Result<T, E>;
pub(super) const SUPPLY_UNUSED: u8 = 0;
const SUPPLY_DISPATCH: u8 = 1;
const SUPPLY_RETIRED_UNUSED: u8 = 2;
/// Opaque ownership of the exact registration and still-local endpoint before
/// any partition RPC/right attempt. It grants no WORK/VALUES or producer fact.
pub struct NativeReaderUnusedSupply {
    registration: NativeFormatRegistration,
    endpoint: ReaderRangeEndpoint,
}
/// Small status only; it is not a native unused/retirement proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeReaderSupplyStatus {
    Delivered,
    Refused(E),
    Consumed,
}
/// The actual common registration/endpoint resources stay in this one caller
/// carrier. No variant padding, extra Box or duplicated owning handle exists.
#[must_use = "consume the delivered owner or the exact known-unused owners"]
pub struct NativeReaderSupplyOutcome {
    registration: Option<NativeFormatRegistration>,
    endpoint: Option<ReaderRangeEndpoint>,
    status: NativeReaderSupplyStatus,
    known_unused: bool,
}
impl NativeReaderSupplyOutcome {
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub fn status(&self) -> NativeReaderSupplyStatus {
        self.status
    }
    fn refused(
        registration: NativeFormatRegistration,
        endpoint: Option<ReaderRangeEndpoint>,
        error: E,
        known_unused: bool,
    ) -> Self {
        Self {
            registration: Some(registration),
            endpoint,
            status: NativeReaderSupplyStatus::Refused(error),
            known_unused,
        }
    }
    fn delivered(registration: NativeFormatRegistration) -> Self {
        Self {
            registration: Some(registration),
            endpoint: None,
            status: NativeReaderSupplyStatus::Delivered,
            known_unused: false,
        }
    }
    /// Move the genuine completed delivery once; no negative resource or
    /// current/receipt authority can be manufactured from a status alone.
    pub fn take_delivered(&mut self) -> Option<NativeReaderDelivery> {
        if self.status != NativeReaderSupplyStatus::Delivered {
            return None;
        }
        let registration = self.registration.take()?;
        self.status = NativeReaderSupplyStatus::Consumed;
        Some(NativeReaderDelivery { registration })
    }
    /// Move the exact still-local original owners once. Only the consuming
    /// Host cleanup may later mint its physical never-supplied node proof.
    pub fn take_unused(&mut self) -> Option<NativeReaderUnusedSupply> {
        if !matches!(self.status, NativeReaderSupplyStatus::Refused(_))
            || !self.known_unused
            || self.registration.is_none()
            || self.endpoint.is_none()
        {
            return None;
        }
        let registration = self
            .registration
            .take()
            .expect("checked private registration");
        let endpoint = self.endpoint.take().expect("checked private endpoint");
        self.known_unused = false;
        self.status = NativeReaderSupplyStatus::Consumed;
        Some(NativeReaderUnusedSupply {
            registration,
            endpoint,
        })
    }
}
impl std::fmt::Debug for NativeReaderSupplyOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeReaderSupplyOutcome")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}
fn now() -> Result<u64> {
    let now = crate::diagnostic_monotonic_ns();
    if now == 0 {
        Err(E::ProtocolFailure)
    } else {
        Ok(now)
    }
}

/// Returned only after the original paid Format node is actually installed.
/// No Clone, raw grant getter or independent public constructor exists.
pub struct NativeFormatRegistration {
    connection: Weak<super::ConnectionInner>,
    prepared: u64,
    job: super::retirement::NativeId,
    original: FormatPartitionGrant,
    source: super::ReaderRetirementSource,
    readiness: super::HostReaderReadiness,
}
impl NativeFormatRegistration {
    pub(super) fn installed(
        job: &HostChannelJob,
        original: FormatPartitionGrant,
        source: &super::ReaderRetirementSource,
    ) -> Result<Self> {
        let readiness = job.reader_readiness(source)?;
        Ok(Self {
            connection: Arc::downgrade(&job.connection.inner),
            prepared: job.prepared_sequence,
            job: super::retirement::NativeId::new(&job.job_id).expect("admitted actual Job"),
            original,
            source: source.duplicate(),
            readiness,
        })
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    fn validate_live_job(&self, job: &HostChannelJob) -> Result<()> {
        if !self.matches_job(job) {
            return Err(E::PermissionDenied);
        }
        let current = job.reader_readiness(&self.source)?;
        if !self.readiness.matches_snapshot(&current) {
            return Err(E::ProtocolFailure);
        }
        Ok(())
    }
    fn matches_job(&self, job: &HostChannelJob) -> bool {
        self.prepared == job.prepared_sequence
            && self.job.get() == job.job_id
            && Weak::ptr_eq(&self.connection, &Arc::downgrade(&job.connection.inner))
    }
}
/// Actual successful partition/FD supply on this accepted Job. Core keeps its
/// independent remote/alias debt even if supply or completion becomes unknown.
pub struct NativeReaderDelivery {
    registration: NativeFormatRegistration,
}
impl NativeReaderDelivery {
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
/// Implemented by Core's opaque original current-source owner. All expectations
/// preexist this reaped delivery; implementations check their full live native
/// Source/Window/opaque Revision/Binding/Generation before receipt transmission.
pub trait NativeReaderCompletionAuthority {
    fn expected_source(&self) -> &FrozenSource;
    fn expected_bootstrap_digest(&self) -> [u8; 32];
    fn validate_current(&self) -> Result<()>;
}
impl HostChannelJob {
    pub fn supply_native_reader<A: NativeReaderCompletionAuthority>(
        &self,
        registration: NativeFormatRegistration,
        endpoint: ReaderRangeEndpoint,
        current: &A,
    ) -> NativeReaderSupplyOutcome {
        let preflight = (|| {
            if !registration.matches_job(self)
                || endpoint.source() != &registration.original.source
                || current.expected_source() != &registration.original.source
            {
                return Err(E::PermissionDenied);
            }
            registration.validate_live_job(self)?;
            current.validate_current()?;
            registration
                .original
                .validate(now()?)
                .map_err(|_| E::InvalidRequest)
        })();
        if let Err(error) = preflight {
            return NativeReaderSupplyOutcome::refused(registration, Some(endpoint), error, true);
        }
        // Distinct dispatch versus local-unused terminal states; both are
        // irreversible and neither permits a retry or remints original shares.
        if self
            .reader_supply_state
            .compare_exchange(
                SUPPLY_UNUSED,
                SUPPLY_DISPATCH,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return NativeReaderSupplyOutcome::refused(
                registration,
                Some(endpoint),
                E::Conflict,
                false,
            );
        }
        let result = (|| {
            let mut partition = [0; PARTITION_GRANT_BYTES];
            registration
                .original
                .encode(&mut partition)
                .map_err(|_| E::InvalidRequest)?;
            let timeout = self.connection.control_timeout()?;
            let readiness = registration
                .original
                .source
                .correlation
                .format_worker_readiness;
            registration.validate_live_job(self)?;
            current.validate_current()?;
            let ack = self
                .call(
                    job_request::Body::ReaderPartition(SupplyReaderPartitionRequest {
                        context: Some(self.connection.inner.call_context.clone()),
                        job: Some(self.job.clone()),
                        readiness_nonce: readiness.to_vec(),
                        partition_grant: partition.to_vec(),
                    }),
                    timeout,
                )?
                .disposition()?;
            if ack != AckDisposition::Installed {
                return Err(E::ProtocolFailure);
            }
            let ticket = crate::descriptor_lane::mint_ticket().map_err(|_| E::ProtocolFailure)?;
            let mut frame = [0; GRANT_BYTES];
            Grant {
                source: registration.original.source,
                ticket: DescriptorTicket::parse(&ticket).map_err(|_| E::InvalidRequest)?,
            }
            .encode(&mut frame)
            .map_err(|_| E::InvalidRequest)?;
            let descriptor = endpoint.into_descriptor();
            {
                let lane = self
                    .connection
                    .inner
                    .descriptors
                    .lock()
                    .map_err(|_| E::ProtocolFailure)?;
                let lane = lane.as_ref().ok_or(E::FailedPrecondition)?;
                crate::descriptor_lane::send_checked(lane, &ticket, descriptor.as_fd(), || {
                    registration.validate_live_job(self)?;
                    current.validate_current()?;
                    if !self.connection.is_live() {
                        return Err(E::WorkerLost);
                    }
                    registration
                        .original
                        .validate(now()?)
                        .map_err(|_| E::InvalidRequest)
                })
                .map_err(|error| match error {
                    crate::descriptor_lane::CheckedSendError::Check(error) => error,
                    crate::descriptor_lane::CheckedSendError::Io(_) => E::ControlTimeout,
                })?;
            }
            // The actual local endpoint closes before the range RPC. Kernel/
            // Worker ownership is independent and remains paid through aliases.
            drop(descriptor);
            registration.validate_live_job(self)?;
            current.validate_current()?;
            let ack = self
                .call(
                    job_request::Body::ReaderRange(SupplyReaderRangeRequest {
                        context: Some(self.connection.inner.call_context.clone()),
                        job: Some(self.job.clone()),
                        descriptor_ticket: Some(ticket),
                        grant_frame: frame.to_vec(),
                        readiness_nonce: readiness.to_vec(),
                    }),
                    timeout,
                )?
                .disposition()?;
            if ack != AckDisposition::Installed {
                return Err(E::ProtocolFailure);
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.connection.fail_protocol();
            return NativeReaderSupplyOutcome::refused(registration, None, error, false);
        }
        NativeReaderSupplyOutcome::delivered(registration)
    }

    /// Consume the genuine pre-dispatch refusal's exact local owners. Their
    /// actual endpoint/registration backing dies before the independent node
    /// emits local never-supplied receiver cleanup. No remote fact is minted.
    pub fn retire_never_supplied(&self, unused: NativeReaderUnusedSupply) -> Result<()> {
        if !unused.registration.matches_job(self)
            || unused.endpoint.source() != &unused.registration.original.source
        {
            return Err(E::PermissionDenied);
        }
        self.reader_supply_state
            .compare_exchange(
                SUPPLY_UNUSED,
                SUPPLY_RETIRED_UNUSED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| E::Conflict)?;
        let delivery = self
            .channel
            .take_never_supplied(self, &unused.registration.original)?;
        drop(unused);
        delivery.finish()
    }

    /// Consume the actual sole Reader waiter's proof and the unique delivery.
    /// A report, Job ACK, epoch text or Reader EOF cannot construct this input.
    pub fn complete_native_reader<A: NativeReaderCompletionAuthority>(
        &self,
        reaped: ReaderExecutionReap<NativeReaderDelivery>,
        current: &A,
    ) -> Result<()> {
        let report = reaped.report();
        if reaped.correlation() != &current.expected_source().correlation
            || reaped.bootstrap_digest() != current.expected_bootstrap_digest()
            || report.outcome != ReaderOutcome::Done
            || report.failure.is_some()
        {
            return Err(E::PermissionDenied);
        }
        let delivery = reaped.into_delivery();
        let registration = delivery.registration;
        if !registration.matches_job(self)
            || &registration.original.source != current.expected_source()
        {
            return Err(E::PermissionDenied);
        }
        current.validate_current()?;
        registration
            .original
            .validate(now()?)
            .map_err(|_| E::InvalidRequest)?;
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| E::ProtocolFailure)?;
        if nonce == [0; 32] || nonce == registration.original.partition_nonce {
            return Err(E::ProtocolFailure);
        }
        let receipt = HostCompletionReceipt {
            correlation: registration.original.source.correlation,
            partition_nonce: registration.original.partition_nonce,
            partition_digest: registration
                .original
                .digest()
                .map_err(|_| E::InvalidRequest)?,
            receipt_nonce: nonce,
            failure: None,
        };
        let mut frame = [0; COMPLETION_RECEIPT_BYTES];
        receipt
            .encode(&mut frame, &registration.original)
            .map_err(|_| E::InvalidRequest)?;
        // Repeat both current fences immediately before the real one-use send.
        registration.validate_live_job(self)?;
        current.validate_current()?;
        let result = self.call(
            job_request::Body::ReaderCompletion(SupplyReaderCompletionRequest {
                context: Some(self.connection.inner.call_context.clone()),
                job: Some(self.job.clone()),
                completion_receipt: frame.to_vec(),
            }),
            self.connection.control_timeout()?,
        );
        match result {
            Ok(outcome) => {
                // SAME owned native ACK is borrowed to a scalar; its whole DTO
                // physically drops before payment. Rejection stays the inner
                // admitted outcome and does not masquerade as transport loss.
                if outcome.disposition()? == AckDisposition::Installed {
                    Ok(())
                } else {
                    Err(E::ProtocolFailure)
                }
            }
            Err(error) => {
                self.connection.fail_protocol();
                Err(error)
            }
        }
    }
}
