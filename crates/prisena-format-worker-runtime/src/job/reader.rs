//! Original HDFS Open metadata import, readiness and private supply lifecycle.
use super::*;

impl JobRuntime {
    /// Called only after Job-channel context authentication, before ordering,
    /// ownership or admission rejection. A supplied right never waits for a
    /// later successful request merely because this request is stale/invalid.
    pub(crate) fn claim_reader_range_descriptor(
        &self,
        request: &SupplyReaderRangeRequest,
    ) -> Result<crate::source_range::PendingDescriptorLease, Status> {
        let ticket = request.descriptor_ticket.as_deref().unwrap_or_default();
        let descriptor = self.descriptors.claim(ticket);
        if descriptor
            .as_ref()
            .is_err_and(|error| *error == DescriptorClaimError::LaneFailed)
        {
            self.worker_shutdown.cancel();
        }
        // Claim first even for malformed ticket text, draining malformed rights.
        if !valid_descriptor_ticket(ticket) {
            return Err(Status::invalid_argument(
                "Reader range descriptor ticket is required",
            ));
        }
        let descriptor = descriptor
            .map_err(|_| Status::failed_precondition("Reader range descriptor is unavailable"))?;
        crate::source_range::PendingDescriptorLease::decode_claimed(descriptor, request)
            .map_err(|_| Status::failed_precondition("Reader range native grant refused"))
    }

    pub(crate) fn supply_reader_range(
        &self,
        request: SupplyReaderRangeRequest,
        descriptor: Result<crate::source_range::PendingDescriptorLease, Status>,
    ) -> Result<ControlAck, Status> {
        let mut state = self.lock()?;
        let job_id = request
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        let result = (|| {
            let reader = job.reader.as_ref().ok_or_else(|| {
                Status::failed_precondition("Reader original Open account absent")
            })?;
            // AwaitFD continues the already-burned partition attempt. A stray
            // FD burns an original fresh Job too and can never start a retry.
            if !job.reader_range_attempted {
                return Err(Status::failed_precondition(
                    "Reader partition must precede its descriptor",
                ));
            }
            let partition = reader
                .gate
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader supply attempt is closed"))?
                .partition()
                .map_err(hdfs_execution_status)?;
            let readiness = reader
                .readiness
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader readiness absent"))?;
            if request.readiness_nonce != readiness.readiness_nonce {
                return Err(Status::failed_precondition("Reader readiness mismatch"));
            }
            let descriptor = descriptor?;
            descriptor
                .verify_actual_job(
                    &job.id,
                    &job.process_epoch,
                    job.source_reference.as_deref().ok_or_else(|| {
                        Status::failed_precondition("Reader original source absent")
                    })?,
                )
                .map_err(|_| Status::failed_precondition("Reader original Job mismatch"))?;
            descriptor.verify_source(&partition.source).map_err(|_| {
                Status::failed_precondition("Reader original partition/descriptor mismatch")
            })?;
            if job.terminal() || job.owner_released || job.cancellation.is_cancelled() {
                return Err(Status::failed_precondition("Reader original Job ended"));
            }
            job.source
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader source absent"))?
                .authorize_live()
                .map_err(|_| Status::failed_precondition("Reader source ended"))?;
            reader
                .execution
                .descriptor_ready()
                .map_err(hdfs_execution_status)?;
            reader
                .gate
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader supply attempt is closed"))?
                .install_descriptor(descriptor)
                .map_err(hdfs_execution_status)?;
            Ok(ack(AckDisposition::Installed, "reader-range"))
        })();
        job.reader_range_attempted = true;
        if result.is_err()
            && let Some(reader) = &job.reader
        {
            reader.execution.burn();
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
        }
        drop(state);
        self.state_changed.notify_waiters();
        result
    }

    pub(super) fn reader_gate(
        &self,
        job_id: &str,
    ) -> Result<Option<Arc<crate::reader_job::ReaderGate>>, AdapterFailure> {
        let state = self
            .lock()
            .map_err(|_| AdapterFailure::new("readerAccountingFault", "reader"))?;
        Ok(state
            .jobs
            .get(job_id)
            .and_then(|job| job.reader.as_ref())
            .and_then(|reader| reader.gate.clone()))
    }

    /// Runs only inside this Job's already registered spawn_blocking callback.
    /// IO and full-witness parsing never hold the runtime lock.
    pub(super) fn import_reader_source(
        &self,
        job_id: &str,
        plan: crate::source_metadata::Plan,
        execution: &crate::HdfsExecutionHandle,
    ) -> Result<AdapterSourceAuthority, AdapterFailure> {
        {
            let state = self
                .lock()
                .map_err(|_| AdapterFailure::new("readerAccountingFault", "reader"))?;
            let job = state
                .jobs
                .get(job_id)
                .ok_or_else(|| AdapterFailure::new("readerAuthorityEnded", "reader"))?;
            if job.terminal()
                || job.owner_released
                || job.cancellation.is_cancelled()
                || job.source_reference.as_deref() != Some(&plan.info.source_reference)
                || job.connection_revision.as_deref() != Some(&plan.info.connection_revision)
                || job.process_epoch != plan.info.worker_epoch
                || job.owner_key.window_id != plan.info.window
                || state
                    .revoked_connection_revisions
                    .contains(&plan.info.connection_revision)
            {
                return Err(AdapterFailure::new("readerAuthorityEnded", "reader"));
            }
        }
        execution.check_current().map_err(hdfs_execution_failure)?;
        let full = AdapterSourceAuthority::reader_control_quote(&plan.info)
            .map_err(hdfs_execution_failure)?;
        let control_layout = std::alloc::Layout::from_size_align(
            full.size()
                .checked_sub(
                    plan.info
                        .materialized_bytes()
                        .map_err(hdfs_execution_failure)?,
                )
                .ok_or_else(|| hdfs_execution_failure(crate::HdfsExecutionError::Invariant))?,
            full.align(),
        )
        .map_err(|_| hdfs_execution_failure(crate::HdfsExecutionError::Capacity))?;
        let source_control = execution
            .reserve_witness(control_layout)
            .map_err(hdfs_execution_failure)?;
        let mut buffer =
            crate::reader_job::WitnessBuffer::allocate(plan.info.metadata_bytes, execution)
                .map_err(hdfs_execution_failure)?;
        let mut control = crate::reader_job::MetadataControl {
            execution: execution.clone(),
        };
        let (info, witness, info_payment) = plan
            .read_into(&mut buffer.bytes, &mut control)
            .map_err(|failure| {
                let code = match failure.cause {
                    crate::source_metadata::Cause::Control(
                        crate::source_metadata::ControlFailure::Deadline,
                    ) => "readerDeadline",
                    crate::source_metadata::Cause::Control(_) => "readerAuthorityEnded",
                    _ => "readerMetadataRefused",
                };
                AdapterFailure::new(code, "reader")
            })?;
        let length = witness.length();
        // Pay this exact retained native readiness owner BEFORE cloning any
        // original IDs/nonces into its protobuf storage. Snapshot/channel
        // framework copies retain their separately bounded transport cohort.
        let readiness_layout =
            crate::reader_job::readiness_layout(job_id, &info).map_err(hdfs_execution_failure)?;
        let readiness_payment = execution
            .reserve_open_control(readiness_layout)
            .map_err(hdfs_execution_failure)?;
        let mut state = self
            .lock()
            .map_err(|_| AdapterFailure::new("readerAccountingFault", "reader"))?;
        let next_readiness = state
            .next_readiness
            .checked_add(1)
            .ok_or_else(|| AdapterFailure::new("readerReadinessExhausted", "reader"))?;
        let job = state
            .jobs
            .get(job_id)
            .ok_or_else(|| AdapterFailure::new("readerAuthorityEnded", "reader"))?;
        if job.terminal()
            || job.owner_released
            || job.cancellation.is_cancelled()
            || job.source_reference.as_deref() != Some(&info.source_reference)
            || job.connection_revision.as_deref() != Some(&info.connection_revision)
            || job.process_epoch != info.worker_epoch
            || job.owner_key.window_id != info.window
            || state
                .revoked_connection_revisions
                .contains(&info.connection_revision)
            || job.source.is_some()
        {
            return Err(AdapterFailure::new("readerAuthorityEnded", "reader"));
        }
        execution.check_current().map_err(hdfs_execution_failure)?;
        let mut digest = Sha256::new();
        digest.update(b"prisena-original-reader-job-readiness-v1\0");
        digest.update(info.pregrant_nonce);
        digest.update(state.next_readiness.to_be_bytes());
        digest.update(job_id.as_bytes());
        digest.update(info.worker_epoch.as_bytes());
        digest.update(info.source_readiness);
        let readiness_nonce: [u8; 32] = digest.finalize().into();
        let profile = job
            .reader
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("readerAccountingFault", "reader"))?
            .execution
            .handle()
            .profile();
        let readiness = prisena_format_plugin_contract::grpc_wire::ReaderReadiness {
            job: Some(JobReference {
                job_id: Some(job_id.to_owned()),
            }),
            readiness_nonce: readiness_nonce.to_vec(),
            source_reference: Some(info.source_reference.clone()),
            connection_revision: Some(info.connection_revision.clone()),
            worker_epoch: Some(info.worker_epoch.clone()),
            source_readiness: info.source_readiness.to_vec(),
            witness_fingerprint: info.witness_fingerprint.to_vec(),
            metadata_profile_digest: info.metadata_profile_digest.to_vec(),
            requirements: Some(profile.requirements()),
        };
        let source =
            AdapterSourceAuthority::install_reader_witness(crate::reader_job::ReaderWitness {
                info,
                buffer,
                length,
                _control: source_control,
                _info_payment: info_payment,
            });
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| AdapterFailure::new("readerAuthorityEnded", "reader"))?;
        let reader = job
            .reader
            .as_mut()
            .ok_or_else(|| AdapterFailure::new("readerAccountingFault", "reader"))?;
        reader
            .execution
            .witness_ready()
            .map_err(hdfs_execution_failure)?;
        reader.readiness = Some(readiness);
        reader.readiness_payment = Some(readiness_payment);
        job.source = Some(source.clone());
        state.next_readiness = next_readiness;
        drop(state);
        self.state_changed.notify_waiters();
        Ok(source)
    }

    /// A failed Host fence must not orphan the adapter's provisional Session.
    /// Run this on that SAME original registered blocking producer, outside all
    /// runtime/source locks, before its actual join/work retirement.
    pub(super) fn release_unpublished_reader_session(
        &self,
        job_id: &str,
        session_id: &str,
        adapter: &dyn FormatWorkerAdapter,
    ) -> Result<(), AdapterFailure> {
        let allowed = {
            let state = self
                .lock()
                .map_err(|_| AdapterFailure::new("readerAccountingFault", "reader"))?;
            valid_wire_id(session_id, 96)
                && state
                    .jobs
                    .get(job_id)
                    .is_some_and(|job| job.class == ScheduleClass::Open && job.reader.is_some())
                && !state.session_owners.contains_key(session_id)
                && !state.jobs.iter().any(|(other, job)| {
                    other != job_id
                        && job
                            .result
                            .as_ref()
                            .and_then(|result| result.published_session_id.as_deref())
                            == Some(session_id)
                })
        };
        if !allowed {
            self.worker_shutdown.cancel();
            return Err(AdapterFailure::new(
                "readerSessionOwnershipAmbiguous",
                "reader",
            ));
        }
        adapter.release_session(session_id);
        Ok(())
    }

    pub(super) fn reader_producer_joined(&self, job_id: &str) -> Result<(), Status> {
        let controls = {
            let mut state = self.lock()?;
            let Some(job) = state.jobs.get_mut(job_id) else {
                return Ok(());
            };
            let Some(reader) = &mut job.reader else {
                return Ok(());
            };
            // Close/burn before unlocking. Late partition cannot reopen and
            // late FD is still claimed and physically closed by its caller.
            job.reader_range_attempted = true;
            reader
                .execution
                .close_after_actual_join()
                .map_err(hdfs_execution_status)?;
            reader.readiness = None;
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
            (
                reader.gate.take(),
                reader.control.take(),
                reader.readiness_payment.take(),
            )
        };
        // No runtime/account lock during actual gate/Condvar/Mutex destruction;
        // the original control loan drops after that physical backing.
        drop(controls.0);
        drop(controls.1);
        drop(controls.2);
        let state = self.lock()?;
        if let Some(reader) = state.jobs.get(job_id).and_then(|job| job.reader.as_ref()) {
            reader
                .execution
                .producer_joined()
                .map_err(hdfs_execution_status)?;
        }
        Ok(())
    }

    pub(crate) fn supply_reader_partition(
        &self,
        request: SupplyReaderPartitionRequest,
    ) -> Result<ControlAck, Status> {
        let mut state = self.lock()?;
        let job_id = request
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        if job.reader_range_attempted {
            return Err(Status::failed_precondition(
                "Reader supply attempt was already consumed",
            ));
        }
        // Partition and its later FD are one attempt; every admission refusal
        // burns this original attempt before any frame/readiness parsing.
        job.reader_range_attempted = true;
        let result = (|| {
            if job.terminal() || job.owner_released || job.cancellation.is_cancelled() {
                return Err(Status::failed_precondition("Reader original Job ended"));
            }
            let source = job.source.as_ref().ok_or_else(|| {
                Status::failed_precondition("Reader complete original witness is absent")
            })?;
            source
                .authorize_live()
                .map_err(|_| Status::failed_precondition("Reader original source ended"))?;
            let reader = job.reader.as_mut().ok_or_else(|| {
                Status::failed_precondition("Reader original Open account is absent")
            })?;
            let readiness = reader
                .readiness
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader readiness is absent"))?;
            let nonce: [u8; 32] = request
                .readiness_nonce
                .as_slice()
                .try_into()
                .map_err(|_| Status::invalid_argument("Reader readiness is malformed"))?;
            if readiness.readiness_nonce != nonce {
                return Err(Status::failed_precondition("Reader readiness mismatch"));
            }
            let grant =
                prisena_format_plugin_contract::reader_partition::FormatPartitionGrant::decode(
                    &request.partition_grant,
                    crate::source_range::monotonic_ns()
                        .map_err(|_| Status::unavailable("monotonic clock unavailable"))?,
                )
                .map_err(|_| Status::failed_precondition("Reader original partition refused"))?;
            let witness_length = source
                .reader_content_length()
                .map_err(|_| Status::failed_precondition("Reader original witness ended"))?;
            reader
                .execution
                .import_partition(grant, &nonce, witness_length)
                .map_err(hdfs_execution_status)?;
            reader
                .gate
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Reader supply attempt is closed"))?
                .install_partition(grant)
                .map_err(hdfs_execution_status)?;
            Ok(ack(AckDisposition::Installed, "reader-partition"))
        })();
        let retirement = if let Some(reader) = &job.reader {
            Some((
                reader.retirement_group,
                reader
                    .execution
                    .take_prepared_retirement(
                        prisena_format_plugin_contract::reader_retirement::Role::Format,
                    )
                    .map_err(hdfs_execution_status)?,
            ))
        } else {
            None
        };
        if result.is_err()
            && let Some(reader) = &job.reader
        {
            reader.execution.burn();
            if let Some(gate) = &reader.gate {
                gate.burn();
            }
        }
        if let Some((index, Some(actor))) = retirement {
            let group = state.reader_retirements[index]
                .as_mut()
                .ok_or_else(|| Status::internal("original retirement group is absent"))?;
            if group.format.is_some() {
                return Err(Status::internal(
                    "Format retirement controller was already installed",
                ));
            }
            group.format = Some(actor);
            group.format_reserved = false;
        }
        drop(state);
        self.state_changed.notify_waiters();
        result
    }

    pub(crate) fn supply_reader_completion(
        &self,
        request: SupplyReaderCompletionRequest,
    ) -> Result<ControlAck, Status> {
        let state = self.lock()?;
        let job_id = request
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
        let job = state
            .jobs
            .get(job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        if job.terminal() || job.owner_released || job.cancellation.is_cancelled() {
            return Err(Status::failed_precondition("Reader original Job ended"));
        }
        let source = job
            .source
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("Reader original source absent"))?;
        source
            .authorize_live()
            .map_err(|_| Status::failed_precondition("Reader original source ended"))?;
        let reader = job
            .reader
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("Reader original account absent"))?;
        let grant = reader
            .gate
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("Reader supply attempt is closed"))?
            .partition()
            .map_err(hdfs_execution_status)?;
        let receipt =
            prisena_format_plugin_contract::reader_partition::HostCompletionReceipt::decode(
                &request.completion_receipt,
                &grant,
                crate::source_range::monotonic_ns()
                    .map_err(|_| Status::unavailable("monotonic clock unavailable"))?,
            )
            .map_err(|_| Status::failed_precondition("Reader Host completion refused"))?;
        reader
            .gate
            .as_ref()
            .ok_or_else(|| Status::failed_precondition("Reader supply attempt is closed"))?
            .install_completion(receipt)
            .map_err(hdfs_execution_status)?;
        Ok(ack(AckDisposition::Installed, "reader-completion"))
    }
}

/// Physical retirement of an accepted but never dispatched original Open.
/// The scheduler owns this proof under its lock; no caller-supplied flag or
/// terminal/ACK can manufacture it. Registered executions keep the real join.
pub(super) fn retire_unlaunched_reader(
    state: &mut RuntimeState,
    job_id: &str,
) -> Result<(), Status> {
    let controls = {
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        let Some(reader) = &mut job.reader else {
            return Ok(());
        };
        if reader.plan.is_none() {
            return Ok(());
        }
        if job.slot_reserved || job.private_request.is_none() || reader.readiness.is_some() {
            return Err(Status::unavailable("Reader unlaunched ownership invariant"));
        }
        reader
            .execution
            .begin_unlaunched_retirement()
            .map_err(hdfs_execution_status)?;
        job.reader_range_attempted = true;
        if let Some(gate) = &reader.gate {
            gate.burn();
        }
        (
            reader.plan.take(),
            reader.gate.take(),
            reader.control.take(),
            reader.readiness_payment.take(),
        )
    };
    state.queue.retain(|id| id != job_id);
    drop(controls.0);
    drop(controls.1);
    drop(controls.2);
    drop(controls.3);
    let reader = state
        .jobs
        .get(job_id)
        .and_then(|job| job.reader.as_ref())
        .ok_or_else(|| Status::unavailable("Reader original owner vanished"))?;
    reader
        .execution
        .finish_unlaunched_retirement()
        .map_err(hdfs_execution_status)
}

impl JobRuntime {
    /// Uses exactly the same immutable startup resolution as Submit and later
    /// Readiness. No call back into the adapter or mutable admission is made.
    pub(crate) fn describe_hdfs_open(
        &self,
        operation_key: &str,
    ) -> Result<
        (
            crate::HdfsOpenResourceProfile,
            prisena_format_plugin_contract::grpc_wire::ReaderImportLayouts,
        ),
        Status,
    > {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(
            operation_key,
            prisena_format_plugin_contract::MAX_OPERATION_KEY_BYTES,
        ) {
            return Err(Status::invalid_argument("operation key is invalid"));
        }
        let operation = self
            .declarations
            .get(operation_key)
            .ok_or_else(|| Status::not_found("unknown selected operation"))?;
        if operation.declaration.class != OperationClassV1::Open {
            return Err(Status::failed_precondition("operation is not an HDFS Open"));
        }
        let profile = operation.hdfs_profile.ok_or_else(|| {
            Status::failed_precondition("selected HDFS Open profile is unavailable")
        })?;
        let layouts = crate::reader_description::import_layouts()
            .map_err(|_| Status::resource_exhausted("Reader import Layouts are unavailable"))?;
        Ok((profile, layouts))
    }
}
