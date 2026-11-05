//! Genuine accepted-Job Reader continuation on the SAME original Host task.
//! The complete Source/caller qualification still has no positive constructor.
use super::native_metadata::NativePreparedReaderJob;
use super::*;
use crate::connection_registry::hdfs_access::{
    PreparedReaderCapsule, ReaderPreparationFence, ReservedReaderPreparation,
    reader_registry::{ReaderPreparationRequest, ReaderRegistry, ReaderReservationRequest},
    reader_runner::ReaderRunnerContext,
};
use crate::hdfs_account::reading::{
    HostReadEscrow, NativeReaderProcessPayment, NativeReaderStartupHold, OriginalFormatProducer,
    OriginalReaderHostTask, ReadEscrowPlan,
    transport::{ReaderRangeIpcAllocation, ReaderTransportAllocation},
};
use crate::hdfs_reader_export::{
    FormatRetirementSink, HdfsRetainedSourceOwner, HostCapsule, HostCapsuleEnvelope,
    HostSourceFrame, ObservedReaderEndpoints, encode_source,
};
use prisena_format_plugin_contract::{
    hdfs_reader::{BootstrapSpec, Correlation},
    hdfs_reader_source::{DnShare, Grant, ReaderOutcome, RpcShare, TransportShares},
    reader_grant::{NativeIdentity, native_identity_fingerprint},
    reader_metadata_header::ExecutionRequirements,
    reader_partition::FormatPartitionGrant,
    reader_range::FrozenSource,
};
use prisena_format_plugin_host::{
    NativeReaderCompletionAuthority, NativeReaderDelivery, NativeReaderReadinessWaiter,
    NativeReaderSupplyOutcome, NativeReaderSupplyStatus, ReaderRetirementSource,
    WorkerConnectionError,
    hdfs_reader_startup::{
        self as native, ConfinedReader, ReaderExecutionAuthority, ReaderPrivateSupply,
        ReaderStartupAuthority, ReaderStartupError,
    },
};
use std::cell::{Cell, OnceCell, RefCell};

type NativeResult<T> = std::result::Result<T, ReaderStartupError>;
fn failed(_: impl std::fmt::Debug) -> ReaderStartupError {
    ReaderStartupError::Authority
}

struct Preparation {
    reading: ReadingOperationAccount,
    reserved: ReservedReaderPreparation,
    envelope: HostCapsuleEnvelope,
}
struct Supply {
    grant: Grant,
    source: HostSourceFrame,
    capsule: HostCapsule,
}
impl ReaderPrivateSupply for Supply {
    fn grant(&self) -> Grant {
        self.grant
    }
    fn source(&self) -> &[u8] {
        self.source.as_bytes()
    }
    fn capsule(&self) -> &[u8] {
        self.capsule.as_bytes()
    }
}
struct Authority<'a> {
    owner: Arc<Workbench>,
    job: HostJobHold,
    connection: Arc<WorkerConnection>,
    source: HdfsRetainedSourceOwner,
    original: OperationAccount,
    startup: NativeReaderStartupHold,
    producer: OriginalFormatProducer,
    readonly: ReaderRetirementSource,
    execution: ExecutionRequirements,
    fence: ReaderPreparationFence,
    context: &'a ReaderRunnerContext<'a>,
    registry: &'a ReaderRegistry,
    preparation: RefCell<Option<Preparation>>,
    escrow: RefCell<Option<HostReadEscrow>>,
    transport: ReaderTransportAllocation,
    range_ipc: ReaderRangeIpcAllocation,
    frozen: OnceCell<FrozenSource>,
    bootstrap_digest: Cell<[u8; 32]>,
    process_retired: Cell<bool>,
    uncertainty: Cell<bool>,
    _control: Permit,
}
impl Authority<'_> {
    fn current(&self) -> NativeResult<()> {
        if !self.owner.hdfs_owner_current() {
            return Err(ReaderStartupError::Authority);
        }
        self.context
            .check_original(&self.original)
            .map_err(failed)?;
        self.fence.check().map_err(failed)?;
        let state = lock(&self.owner.state).map_err(failed)?;
        if self.owner.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(&self.source.observation().identity().connection_revision)
            || !state.jobs.values().any(|record| {
                record.channel_job.same(&self.job)
                    && record.source.as_ref().is_some_and(|source| {
                        source.source_reference() == self.source.source_reference()
                    })
            })
        {
            return Err(ReaderStartupError::Authority);
        }
        Ok(())
    }
}
impl ReaderStartupAuthority for Authority<'_> {
    type Permit = NativeReaderProcessPayment;
    fn reserve_startup(&self, correlation: &Correlation) -> NativeResult<Self::Permit> {
        self.checkpoint(correlation)?;
        self.startup
            .begin_process()
            .map_err(|_| ReaderStartupError::Funding)
    }
    fn checkpoint(&self, correlation: &Correlation) -> NativeResult<()> {
        if self.startup.debit().correlation() != correlation {
            return Err(ReaderStartupError::Authority);
        }
        self.current()
    }
    fn record_unresolved_process(&self, _process_id: i32) {
        self.uncertainty.set(true);
    }
    fn record_unknown_process_identity(&self, _unknown: native::ReaderProcessIdentityUnknown) {
        self.uncertainty.set(true);
    }
    fn record_process_reaped(&self, proof: native::ReaderProcessReaped) {
        if self.startup.process_reaped(proof).is_ok() {
            self.process_retired.set(true);
            self.uncertainty.set(false);
        }
    }
    fn record_startup_local_retired(&self, proof: native::ReaderStartupLocalRetired) {
        if self.startup.startup_local_retired(proof).is_ok() {
            self.process_retired.set(true);
        }
    }
}
impl ReaderExecutionAuthority for Authority<'_> {
    type Supply = Supply;
    type Delivery = NativeReaderDelivery;
    fn prepare_after_confined(&self, reader: &ConfinedReader<'_>) -> NativeResult<Supply> {
        self.checkpoint(reader.bootstrap().correlation())?;
        let preparation = self
            .preparation
            .borrow_mut()
            .take()
            .ok_or(ReaderStartupError::Authority)?;
        let Preparation {
            reading,
            reserved,
            envelope,
        } = preparation;
        let bound = reserved
            .bind_confined(&reading, self.startup.debit(), reader)
            .map_err(failed)?;
        let services = self
            .context
            .prepare_reader(
                self.registry,
                ReaderPreparationRequest::new(self.owner.clone(), bound).map_err(failed)?,
            )
            .map_err(failed)?
            .into_services();
        let count = services.service_count();
        // The independent native service encoder selects ordinary name type1,
        // never a type recovered from ticket text or a Check result.
        let name_types = [1; prisena_format_plugin_contract::hdfs_reader::MAX_ENDPOINTS];
        let source = encode_source(
            &self.original,
            self.source.observation(),
            reader.bootstrap(),
            &name_types[..count],
        )
        .map_err(failed)?;
        let capsule: PreparedReaderCapsule =
            services.encode_capsule(reader, envelope).map_err(failed)?;
        let request = reading.frozen().requested_reader_budget();
        let size = |value: u64| usize::try_from(value).map_err(|_| ReaderStartupError::Funding);
        let format = self
            .execution
            .planning_bytes
            .checked_add(self.execution.working_bytes)
            .and_then(|n| n.checked_add(self.execution.control_bytes))
            .ok_or(ReaderStartupError::Funding)?;
        let format_ipc = self
            .execution
            .control_ipc_bytes
            .checked_add(self.execution.output_ipc_bytes)
            .ok_or(ReaderStartupError::Funding)?;
        let plan = ReadEscrowPlan {
            reader_crypto_bytes: size(request.kerberos_bytes)?,
            reader_noncrypto_bytes: size(
                request
                    .live_bytes
                    .checked_sub(request.kerberos_bytes)
                    .ok_or(ReaderStartupError::Funding)?,
            )?,
            format_bytes: size(format)?,
            format_work_bytes: size(self.execution.control_bytes)?,
            format_work_ipc_bytes: size(self.execution.control_ipc_bytes)?,
            quarantine_bytes: size(self.execution.quarantine_bytes)?,
            quarantine_ipc_bytes: size(self.execution.quarantine_bytes)?,
            control_bytes: std::mem::size_of::<HostReadEscrow>(),
            reader_ipc_bytes: size(request.ipc_live_bytes)?,
            format_ipc_bytes: size(format_ipc)?,
            reader_tasks: request.owned_tasks,
            format_tasks: 1,
            control_tasks: 0,
            reader_queues: request.queued_operations,
            format_queues: 1,
            control_queues: 0,
            datanode_attempts: request.datanode_attempts,
        };
        let escrow = reading
            .into_escrow_with_prepaid_producer(
                *reader.bootstrap().correlation(),
                plan,
                self.startup.debit(),
                &self.producer,
            )
            .map_err(|_| ReaderStartupError::Funding)?;
        if !self.transport.belongs_to_escrow(&escrow) || !self.range_ipc.belongs_to_escrow(&escrow)
        {
            return Err(ReaderStartupError::Authority);
        }
        let predebited = escrow
            .prepaid_reader_budget()
            .map_err(|_| ReaderStartupError::Funding)?;
        let transport = self.transport.plan();
        let legacy = self.transport.legacy().ok_or(ReaderStartupError::Funding)?;
        let (range_requests, ipc_stream_bytes) = self.range_ipc.plan().grant_limits();
        let grant = Grant {
            correlation: *reader.bootstrap().correlation(),
            bootstrap_digest: reader.bootstrap().digest(),
            supply_nonce: reader.supply_nonce(),
            local_deadline_ns: capsule.local_deadline_ns,
            minimum_issuer_endtime: capsule.issuer_endtime,
            predebited,
            transport: TransportShares {
                namenode: RpcShare {
                    calls: transport.namenode.calls,
                    attempts: transport.namenode.attempts,
                    stream_bytes: transport.namenode.socket_stream_bytes,
                },
                datanode: DnShare {
                    segments: transport.datanode.segments,
                    attempts: transport.datanode.attempts,
                    decoded_bytes: transport.datanode.decoded_bytes,
                    stream_bytes: transport.datanode.socket_stream_bytes,
                },
                final_control: RpcShare {
                    calls: transport.final_control.calls,
                    attempts: transport.final_control.attempts,
                    stream_bytes: transport.final_control.socket_stream_bytes,
                },
            },
            source_bytes: u32::try_from(source.as_bytes().len())
                .map_err(|_| ReaderStartupError::Funding)?,
            capsule_bytes: u32::try_from(capsule.capsule.as_bytes().len())
                .map_err(|_| ReaderStartupError::Funding)?,
            range_requests,
            ipc_stream_bytes,
            legacy_namenode: legacy,
            layout_profile_digest: capsule.profile.digest(),
        };
        self.bootstrap_digest.set(reader.bootstrap().digest());
        *self.escrow.borrow_mut() = Some(escrow);
        Ok(Supply {
            grant,
            source,
            capsule: capsule.capsule,
        })
    }
    fn deliver_range(
        &self,
        endpoint: native::ReaderRangeEndpoint,
    ) -> NativeResult<NativeReaderDelivery> {
        self.current()?;
        let frozen = *endpoint.source();
        self.frozen
            .set(frozen)
            .map_err(|_| ReaderStartupError::Authority)?;
        let plan = self
            .escrow
            .borrow()
            .as_ref()
            .ok_or(ReaderStartupError::Funding)?
            .quoted_plan();
        let partition = FormatPartitionGrant {
            source: frozen,
            partition_nonce: frozen.correlation.funding_partition,
            format_bytes: plan.format_bytes as u64,
            quarantine_bytes: plan.quarantine_bytes as u64,
            ipc_live_bytes: (plan
                .format_ipc_bytes
                .checked_add(plan.quarantine_ipc_bytes)
                .ok_or(ReaderStartupError::Funding)?) as u64,
            owned_tasks: u16::from(plan.format_tasks),
            queued_operations: u16::from(plan.format_queues),
        };
        let settlement = self
            .startup
            .prepare_values_settlement()
            .map_err(|_| ReaderStartupError::Funding)?;
        self.connection
            .adopt_host_native_base(&crate::hdfs_account::OriginalHostBasePayer::Operation(
                &self.original,
            ))
            .map_err(failed)?;
        let node = FormatRetirementSink::node(
            &self.source,
            &self.original,
            settlement,
            &self.readonly,
            &self.job,
            partition,
        )
        .map_err(failed)?;
        if let Err(error) = self.startup.format_dispatch_possible() {
            // The actual node is still local. No registration/right can have
            // escaped; preserve the same owner through its physical cleanup.
            let _ = node.discard_uninstalled();
            return Err(failed(error));
        }
        let registration = match self.connection.install_format_retirement(&self.job, node) {
            Ok(registration) => registration,
            Err(refusal) => {
                let error = refusal.error;
                let _ = refusal.node.discard_uninstalled();
                return Err(failed(error));
            }
        };
        let mut outcome = self.job.supply_native_reader(registration, endpoint, self);
        match outcome.status() {
            NativeReaderSupplyStatus::Delivered => outcome
                .take_delivered()
                .ok_or(ReaderStartupError::Authority),
            NativeReaderSupplyStatus::Refused(error) => {
                if let Some(unused) = outcome.take_unused() {
                    // Physical unused token/endpoint/node cleanup only. An
                    // ambiguous/post-dispatch failure never yields this owner.
                    let _ = self.job.retire_never_supplied(unused);
                }
                Err(failed(error))
            }
            NativeReaderSupplyStatus::Consumed => Err(ReaderStartupError::Authority),
        }
    }
}
impl NativeReaderCompletionAuthority for Authority<'_> {
    fn expected_source(&self) -> &FrozenSource {
        self.frozen
            .get()
            .expect("genuine endpoint supplied before native completion")
    }
    fn expected_bootstrap_digest(&self) -> [u8; 32] {
        self.bootstrap_digest.get()
    }
    fn validate_current(&self) -> std::result::Result<(), WorkerConnectionError> {
        self.current()
            .map_err(|_| WorkerConnectionError::FailedPrecondition)
    }
}

pub(super) fn run(
    owner: Arc<Workbench>,
    native: NativePreparedReaderJob,
    job: HostJobHold,
    task: OriginalReaderHostTask,
    registry: ReaderRegistry,
    context: &ReaderRunnerContext<'_>,
) -> Result<(), SelectedHostError> {
    let original = native.reading.preparation_account().clone();
    let connection = {
        let state = lock(&owner.state)?;
        state
            .jobs
            .values()
            .find(|record| record.channel_job.same(&job))
            .map(|record| record.route.connection.clone())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?
    };
    let control = original
        .reserve_owned(
            std::mem::size_of::<Authority<'static>>()
                + std::mem::size_of::<Correlation>()
                + std::mem::size_of::<Supply>()
                + prisena_format_plugin_host::NativeFormatRegistration::requested_layout().size()
                + NativeReaderDelivery::requested_layout().size()
                + NativeReaderSupplyOutcome::requested_layout().size()
                + std::mem::size_of::<native::ReaderRangeEndpoint>()
                + std::mem::size_of::<prisena_format_plugin_host::NativeReaderUnusedSupply>(),
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let waiter_payment = original
        .reserve_owned(NativeReaderReadinessWaiter::requested_layout().size())
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let mut waiter = job.reader_readiness_waiter(&native.retirement_source)?;
    let ready = loop {
        context
            .check_original(&original)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        match waiter.wait(Duration::from_millis(50)) {
            Ok(ready) => break ready,
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(error) => return Err(error.into()),
        }
    };
    let producer = native.control.producer_for_readiness(
        &native.source,
        &native.qualification,
        &ready,
        &job,
    )?;
    drop(waiter);
    drop(waiter_payment);
    let (reading, reserved) = context
        .reserve_reader(
            &registry,
            ReaderReservationRequest::new(native.reading, native.source.clone())
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?,
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
        .into_parts();
    let fence = reserved.fence();
    let generation = reserved.credential_generation();
    let mut nonces = [[0; 32]; 3];
    for nonce in &mut nonces {
        getrandom::fill(nonce).map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        if *nonce == [0; 32] {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
    }
    let fingerprint = |kind, actual| {
        native_identity_fingerprint(kind, actual)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))
    };
    let identity = native.source.observation().identity();
    let correlation = Correlation {
        launch_nonce: nonces[0],
        reader_epoch: nonces[1],
        funding_partition: nonces[2],
        format_worker_epoch: fingerprint(NativeIdentity::FormatWorkerEpoch, ready.worker_epoch())?,
        format_worker_readiness: *ready.readiness_nonce(),
        job: fingerprint(NativeIdentity::Job, ready.job())?,
        connection: fingerprint(NativeIdentity::Connection, &identity.connection_id)?,
        binding: fingerprint(
            NativeIdentity::CredentialBinding,
            &identity.credential_binding_id,
        )?,
        source: fingerprint(
            NativeIdentity::RetainedSource,
            native.source.source_reference(),
        )?,
        source_readiness: native.source.readiness(),
        witness_fingerprint: *ready.witness_fingerprint(),
        credential_generation: generation,
        connection_revision: native.source.source_epoch(),
    };
    let endpoints =
        ObservedReaderEndpoints::from_observation(&original, native.source.observation())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
    let budget = reading.frozen().requested_reader_budget();
    let now = native::reader_monotonic_ns()
        .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
    let remaining = fence
        .deadline()
        .checked_duration_since(Instant::now())
        .and_then(|d| u64::try_from(d.as_nanos()).ok())
        .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
    let spec = BootstrapSpec {
        correlation,
        operation_deadline_ns: native.deadline_ns,
        generation_deadline_ns: now
            .checked_add(remaining)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?
            .min(native.deadline_ns),
        budget,
        endpoints: endpoints.endpoints(),
    };
    let startup = reading
        .reserve_native_reader_startup_from_intention(
            correlation,
            &native.qualification,
            &producer,
            &task,
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let envelope = HostCapsuleEnvelope::reserve(
        &reading,
        startup.debit(),
        native.qualification.capsule_maximum_bytes(),
    )
    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let transport = reading
        .assign_reader_transport_and_legacy(
            native.qualification.reader_transport(),
            native.qualification.legacy_namenode(),
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let range_ipc = reading
        .assign_reader_range_ipc()
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let execution = native
        .qualification
        .metadata_execution()
        .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
    let authority = Authority {
        owner,
        job,
        connection,
        source: native.source,
        original,
        startup,
        producer,
        readonly: native.retirement_source,
        execution,
        fence,
        context,
        registry: &registry,
        preparation: RefCell::new(Some(Preparation {
            reading,
            reserved,
            envelope,
        })),
        escrow: RefCell::new(None),
        transport,
        range_ipc,
        frozen: OnceCell::new(),
        bootstrap_digest: Cell::new([0; 32]),
        process_retired: Cell::new(false),
        uncertainty: Cell::new(false),
        _control: control,
    };
    let reaped = native::execute_hdfs_reader(&spec, &authority)
        .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))?;
    if !authority.process_retired.get()
        || authority.uncertainty.get()
        || reaped.report().outcome != ReaderOutcome::Done
    {
        return Err(funding_error(SelectedHostErrorCode::WorkerFailure));
    }
    authority.job.complete_native_reader(reaped, &authority)?;
    Ok(())
}
