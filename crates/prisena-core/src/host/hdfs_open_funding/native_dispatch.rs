//! One original-paid registered task prepares, submits and continues the SAME
//! actual Worker Job. The native caller only awaits its bounded ACK/id cell.
use super::*;
use crate::connection_registry::hdfs_access::{
    reader_registry::{ReaderRegistry, ReaderRegistryAccess},
    reader_runner::{HdfsReaderRunners, ReaderRunnerContext},
};
use crate::hdfs_account::reading::OriginalReaderHostTask;
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use crate::source_authority::DelegatedSource;
use tokio::sync::Notify;

pub(crate) struct NativeReaderDispatchAck {
    id: String,
    task: OriginalReaderHostTask,
}
impl NativeReaderDispatchAck {
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.task.belongs_to(original)
    }
}
struct ReplyState<T> {
    outcome: Option<Result<T, SelectedHostError>>,
    receiver: bool,
    published: bool,
}
struct ReplyInner<T> {
    state: Option<Mutex<ReplyState<T>>>,
    changed: Option<Notify>,
    task: Option<OriginalReaderHostTask>,
    _payment: Permit,
}
impl<T> ReplyInner<T> {
    fn state(&self) -> Result<MutexGuard<'_, ReplyState<T>>, SelectedHostError> {
        self.state
            .as_ref()
            .expect("live native reply")
            .lock()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))
    }
    fn stop(&self) {
        self.task
            .as_ref()
            .expect("original task")
            .original()
            .close_admission();
        self.changed
            .as_ref()
            .expect("live reply notification")
            .notify_waiters();
    }
}
impl<T> Drop for ReplyInner<T> {
    fn drop(&mut self) {
        // ControlArc already freed its shell; free the mutex/notification
        // before the outcome's real original task alias and this cell's loan.
        let state = self.state.take().expect("one reply mutex").into_inner();
        drop(self.changed.take());
        drop(state);
        drop(self.task.take());
    }
}
struct Reply<T>(ControlArc<ReplyInner<T>>);
impl<T> Reply<T> {
    fn new(task: &OriginalReaderHostTask) -> Result<Self, SelectedHostError> {
        let bytes = std::mem::size_of::<ReplyInner<T>>()
            .checked_add(2 * std::mem::size_of::<usize>())
            .and_then(|n| n.checked_add(MUTEX_BACKING_BYTES))
            .and_then(|n| {
                n.checked_add(
                    crate::connection_registry::hdfs_access::reader_runner::notification_backing()
                        .ok()?,
                )
            })
            .and_then(|n| n.checked_add(ID_BYTES))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = task
            .original()
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let reply = Self(ControlArc::new(ReplyInner {
            state: Some(Mutex::new(ReplyState {
                outcome: None,
                receiver: true,
                published: false,
            })),
            changed: Some(Notify::new()),
            task: Some(task.retain()),
            _payment: payment,
        }));
        drop(reply.0.state()?);
        Ok(reply)
    }
    fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    fn publish(&self, outcome: Result<T, SelectedHostError>) -> Result<bool, SelectedHostError> {
        let mut state = self.0.state()?;
        if state.published {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        state.published = true;
        if !state.receiver {
            return Ok(false);
        }
        state.outcome = Some(outcome);
        drop(state);
        self.0
            .changed
            .as_ref()
            .expect("live reply notification")
            .notify_waiters();
        Ok(true)
    }
    async fn wait(&self) -> Result<T, SelectedHostError> {
        loop {
            let changed = self
                .0
                .changed
                .as_ref()
                .expect("live reply notification")
                .notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.0.state()?;
                if let Some(outcome) = state.outcome.take() {
                    return outcome;
                }
                if !state.receiver {
                    return Err(funding_error(SelectedHostErrorCode::InvalidState));
                }
            }
            let deadline = self.0.task.as_ref().expect("original task").deadline();
            tokio::select! {
                _ = changed => {},
                _ = tokio::time::sleep_until(deadline.into()) => return Err(funding_error(SelectedHostErrorCode::InvalidState)),
            }
        }
    }
}
struct ReplySender<T>(Reply<T>);
impl<T> Drop for ReplySender<T> {
    fn drop(&mut self) {
        let unpublished = self.0.0.state().is_ok_and(|state| !state.published);
        if unpublished {
            let _ = self.0.publish(Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "hdfs-native-task-ended",
            )));
        }
    }
}
struct CallerGuard<T> {
    reply: Reply<T>,
    accepted: bool,
}
impl<T> Drop for CallerGuard<T> {
    fn drop(&mut self) {
        if !self.accepted {
            if let Ok(mut state) = self.reply.0.state() {
                state.receiver = false;
            }
            self.reply.0.stop();
        }
    }
}

pub(crate) struct NativeReaderIntentionCapture {
    pub(crate) task: OriginalReaderHostTask,
    owner: Arc<Workbench>,
    selection: ValidatedOperationSelection,
    open: String,
    payload: PrivateFormatPayload,
    policy: FrozenHostJobPolicy,
    qualification: SelectedNativeStartupQualification,
    registry: ReaderRegistry,
    reply: ReplySender<NativeReaderDispatchAck>,
    _capture: Permit,
}
struct SubmittedGuard {
    job: HostJobHold,
    funding: HdfsOpenFundingOwner,
    waiter: Option<prisena_format_plugin_host::NativeReaderReadinessWaiter>,
    deadline: Instant,
    _waiter: Permit,
    completed: bool,
}
struct PreparedGuard(Option<PreparedRecord>);
impl std::ops::Deref for PreparedGuard {
    type Target = PreparedRecord;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("one actual preparation")
    }
}
impl std::ops::DerefMut for PreparedGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_mut().expect("one actual preparation")
    }
}
impl Drop for PreparedGuard {
    fn drop(&mut self) {
        if let Some(record) = self.0.take() {
            // The Host consumes actual request/descriptor/custody before any
            // unused native receiver can return its original control payment.
            // Attempted/unknown preparations reject this local-only entrance.
            let _ = record.prepared.retire_never_attempted();
        }
    }
}
impl Drop for SubmittedGuard {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        self.funding.cancel();
        let _ = self.job.cancel();
        // Observe the existing pushed terminal/drain event. Deadline/loss is
        // Unknown; independent native role nodes keep every unresolved debit.
        if let (Some(waiter), Some(remaining)) = (
            &mut self.waiter,
            self.deadline.checked_duration_since(Instant::now()),
        ) {
            let _ = waiter.wait_settled(remaining);
        }
    }
}
impl NativeReaderIntentionCapture {
    pub(crate) fn run(self, context: &ReaderRunnerContext<'_>) -> Result<(), SelectedHostError> {
        let reply = self.reply.0.retain();
        let result = self.run_owned(context);
        if let Err(error) = result {
            // Move the actual error, not a cloned DTO. The cell's original task
            // alias keeps its invoice through last physical error consumption.
            let _ = reply.publish(Err(error));
        }
        Ok(())
    }
    fn run_owned(self, context: &ReaderRunnerContext<'_>) -> Result<(), SelectedHostError> {
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let route = self
            .owner
            .process
            .workers
            .route_provider(&ProviderOperation::verified(&self.selection))?;
        let input = self
            .owner
            .prepare_native_hdfs_source_qualified(
                &self.selection,
                &self.open,
                self.qualification,
                context,
            )?
            .into_metadata()?;
        let captures = self
            .owner
            .process
            .captures
            .get()
            .and_then(|result| result.as_ref().ok())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let sealed = input.seal(captures.kernel.store(), context)?;
        let reference = sealed.source_reference();
        let request = HostJobRequest {
            operation_key: route.declaration.operation_key.clone(),
            owner: owner_reference(OwnerKind::Open, &self.owner.window_id, &self.open)?,
            session_id: None,
            private_request: self.payload.into_bytes(),
            source_reference: Some(reference.to_owned()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        };
        let mut native = sealed.prepare(request, self.policy, &route.connection, context)?;
        let source = DelegatedSource::reader(native.source.clone());
        let prepared = native
            .prepared
            .take()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::RequestConflict))?;
        let mut record = PreparedGuard(Some(self.owner.native_prepared_record(
            &self.open,
            &route,
            prepared,
            &native.funding,
            source,
            self.policy,
        )?));
        let _transfer = native
            .transfer
            .begin_metadata_delivery(&native.source)
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let _submission = native
            .funding
            .begin_submission(&record.prepared, &route.connection)?;
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let job_payment = HostJobHold::prepay(self.task.original())?;
        let waiter_payment = self
            .task
            .original()
            .reserve_owned(
                prisena_format_plugin_host::NativeReaderReadinessWaiter::requested_layout().size(),
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let job = HostJobHold::native(
            route.connection.submit_on_channel(&record.prepared)?,
            job_payment,
        );
        let mut submitted = SubmittedGuard {
            job: job.clone(),
            funding: native.funding.clone(),
            waiter: None,
            deadline: self.task.deadline(),
            _waiter: waiter_payment,
            completed: false,
        };
        submitted.waiter = Some(job.reader_readiness_waiter(&native.retirement_source)?);
        native
            .funding
            .submitted(&record.prepared, &route.connection, &job)?;
        // The actual ACK has bound the native receiver before this record or
        // response exposes the SAME Job. Native custody is no Session payer.
        record.hdfs_funding = None;
        let id = self.owner.record_native_submission(&record, job.clone())?;
        if !self.reply.0.publish(Ok(NativeReaderDispatchAck {
            id,
            task: self.task.retain(),
        }))? {
            let _ = job.cancel();
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        // Continue on this SAME registered blocking task. Every outcome keeps
        // the actual Reader process/Worker role drains and original payers;
        // only real reap plus current source may permit completion.
        let result = super::native_execution::run(
            self.owner,
            native,
            job,
            self.task,
            self.registry,
            context,
        );
        submitted.completed = result.is_ok();
        result
    }
}

impl Workbench {
    fn native_prepared_record(
        &self,
        open: &str,
        route: &RoutedOperation,
        prepared: PreparedHostJob,
        funding: &HdfsOpenFundingOwner,
        source: DelegatedSource,
        policy: FrozenHostJobPolicy,
    ) -> Result<PreparedRecord, SelectedHostError> {
        let prepared = super::native_metadata::UnusedPrepared::new(prepared);
        funding.current()?;
        let host_job_id = mint_private_identity("job-handle")?;
        let open_request_id = Some(open.to_owned());
        let copied_route = route.clone();
        let copied_source = source.clone();
        let job_policy_revision = worker_policy_revision_v1(policy.document_revision());
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(funding.revision())
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let opening = state
            .openings
            .get_mut(open)
            .filter(|opening| {
                opening.source.is_none()
                    && opening.prepared_sequence.is_none()
                    && opening.route.can_bind(route)
                    && opening
                        .hdfs_funding
                        .as_ref()
                        .is_some_and(|actual| actual.0.same(&funding.0))
                    && opening.source_reference == source.source_reference()
            })
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let opening_route = Box::new(route.clone());
        opening.route = OpeningRoute::Bound(opening_route);
        opening.source = Some(copied_source);
        opening.prepared_sequence = Some(prepared.sequence());
        Ok(PreparedRecord {
            host_job_id,
            route: copied_route,
            prepared: prepared.take(),
            worker_session_id: None,
            session_handle: None,
            open_request_id,
            source: Some(source),
            query_settings: None,
            job_policy_revision,
            job_policy: policy.values(),
            generation: None,
            capture: None,
            hdfs_funding: Some(funding.clone()),
        })
    }
    fn record_native_submission(
        &self,
        record: &PreparedRecord,
        job: HostJobHold,
    ) -> Result<String, SelectedHostError> {
        if !job.belongs_to_connection(&record.route.connection)
            || !job.was_submitted_from(&record.prepared)
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let mut state = lock(&self.state)?;
        ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        let open = record
            .open_request_id
            .as_deref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if self.closed.load(Ordering::Acquire)
            || !state.openings.get(open).is_some_and(|opening| {
                opening.prepared_sequence == Some(record.prepared.sequence())
                    && opening.route.is_bound_to(&record.route)
                    && opening.source_reference
                        == record
                            .source
                            .as_ref()
                            .map(DelegatedSource::source_reference)
                            .unwrap_or_default()
            })
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        Self::record_submission(&mut state, record, job)
    }
    pub fn is_pending_hdfs_target(
        &self,
        target: &FormatJobTarget,
    ) -> Result<bool, SelectedHostError> {
        let state = lock(&self.state)?;
        Ok(match target {
            FormatJobTarget::Opening { open_request_id } => state
                .openings
                .get(open_request_id)
                .is_some_and(|opening| opening.hdfs_funding.is_some() && opening.source.is_none()),
            _ => false,
        })
    }
    pub async fn dispatch_native_hdfs_open<R: ReaderRegistryAccess>(
        self: &Arc<Self>,
        selection: ValidatedOperationSelection,
        open: String,
        payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
        runners: HdfsReaderRunners,
        registry: R,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let qualification = crate::hdfs_reader_startup::inspect_selected()
            .require_complete()
            .map_err(|_| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "hdfs-native-source-unqualified",
                )
            })?;
        let funding = {
            let state = lock(&self.state)?;
            state
                .openings
                .get(&open)
                .and_then(|record| record.hdfs_funding.clone())
                .filter(|funding| {
                    funding.identity().window == self.window_id && funding.identity().open == open
                })
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?
        };
        funding.current()?;
        let task = funding
            .0
            .state()?
            .reading
            .as_mut()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::RequestConflict))?
            .reserve_reader_intention_task(&qualification)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let reply = Reply::new(&task)?;
        let registry = ReaderRegistry::new(registry, task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let capture = task
            .original()
            .reserve_owned(std::mem::size_of::<NativeReaderIntentionCapture>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut caller = CallerGuard {
            reply: reply.retain(),
            accepted: false,
        };
        let request = runners
            .dispatch_intention(NativeReaderIntentionCapture {
                task,
                owner: self.clone(),
                selection,
                open,
                payload,
                policy,
                qualification,
                registry,
                reply: ReplySender(reply),
                _capture: capture,
            })
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))?;
        match caller.reply.wait().await {
            Ok(ack) => {
                request
                    .handoff(&ack)
                    .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
                caller.accepted = true;
                Ok(ack.id)
            }
            Err(error) => {
                let _ = request.finish().await;
                Err(error)
            }
        }
    }
}

#[cfg(test)]
enum ProbeMode {
    Refusal,
    CallerGone,
    Panic,
    WindowClosed,
}
#[cfg(test)]
pub(crate) struct NativeAckProbe {
    pub(crate) task: OriginalReaderHostTask,
    _reading: ReadingOperationAccount,
    sender: ReplySender<()>,
    started: Arc<Notify>,
    owner: Arc<Workbench>,
    mode: ProbeMode,
}
#[cfg(test)]
impl NativeAckProbe {
    pub(crate) fn run(self, context: &ReaderRunnerContext<'_>) -> Result<(), SelectedHostError> {
        context
            .check_original(self.task.original())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        self.started.notify_one();
        match self.mode {
            ProbeMode::Refusal => {
                self.sender
                    .0
                    .publish(Err(funding_error(SelectedHostErrorCode::OwnerMismatch)))?;
            }
            ProbeMode::CallerGone => {
                let _ = context.test_wait(self.sender.0.wait());
            }
            ProbeMode::Panic => panic!("injected native ACK producer panic"),
            ProbeMode::WindowClosed => {
                self.owner.shutdown()?;
                assert!(!self.owner.hdfs_owner_current());
                self.sender
                    .0
                    .publish(Err(funding_error(SelectedHostErrorCode::InvalidState)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::{
        reader_runner::selected_runner_bytes, supervisor::process::HdfsHostRuntime,
        tests::TEST_LOCK,
    };
    use prisena_format_plugin_contract::hdfs_reader::Budget;
    fn original() -> ReadingOperationAccount {
        let start = Instant::now();
        HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(
                    start,
                    start + Duration::from_secs(60),
                    Budget {
                        operation: Operation::Open,
                        live_bytes: 8 * 1024 * 1024,
                        kerberos_bytes: 1024 * 1024,
                        decoded_dn_bytes: 1024,
                        socket_stream_bytes: 4096,
                        final_control_stream_bytes: 1024,
                        ipc_live_bytes: 1024 * 1024,
                        logical_calls_and_segments: 4,
                        physical_attempts: 4,
                        namenode_channels: 1,
                        datanode_attempts: 1,
                        queued_operations: 2,
                        owned_tasks: 2,
                        final_control_calls: 1,
                        final_control_attempts: 1,
                    },
                )
                .unwrap(),
            )
            .unwrap()
    }
    #[test]
    fn actual_registered_ack_producer_refusal_panic_window_close_and_caller_gone_wake_and_join() {
        let _serial = TEST_LOCK.blocking_lock();
        let runtime = HdfsHostRuntime::new().unwrap();
        let runners = runtime.reader_runners();
        runtime
            .block_on(async {
                for mode in [
                    ProbeMode::Refusal,
                    ProbeMode::Panic,
                    ProbeMode::WindowClosed,
                    ProbeMode::CallerGone,
                ] {
                    let mut reading = original();
                    let account = reading.preparation_account().clone();
                    let baseline = account.snapshot().live;
                    let task = reading
                        .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                        .unwrap();
                    let reply = Reply::new(&task).unwrap();
                    let mut caller = CallerGuard {
                        reply: reply.retain(),
                        accepted: false,
                    };
                    let started = Arc::new(Notify::new());
                    let process = Arc::new(ProcessWorkbenchRuntime::default());
                    let owner = Arc::new(process.create_workbench("native-ack-cell-test").unwrap());
                    let gone = matches!(mode, ProbeMode::CallerGone);
                    let request = runners
                        .dispatch_ack_probe(NativeAckProbe {
                            task,
                            _reading: reading,
                            sender: ReplySender(reply.retain()),
                            started: started.clone(),
                            owner,
                            mode,
                        })
                        .unwrap();
                    started.notified().await;
                    if gone {
                        drop(caller);
                        assert!(
                            tokio::time::timeout(Duration::from_secs(5), reply.wait())
                                .await
                                .unwrap()
                                .is_err()
                        );
                    } else {
                        assert!(
                            tokio::time::timeout(Duration::from_secs(5), caller.reply.wait())
                                .await
                                .unwrap()
                                .is_err()
                        );
                        caller.accepted = true; // No accepted Job is fabricated by this cell-only fixture.
                        drop(caller);
                    }
                    runners.drive_one().await.unwrap();
                    let _ = request.finish().await;
                    assert!(runners.is_drained());
                    assert_eq!(
                        account.snapshot().live.tasks,
                        baseline.tasks + 1,
                        "the actual reply control still owns its original task invoice"
                    );
                    drop(reply);
                    assert_eq!(account.snapshot().live, baseline);
                    assert!(!account.snapshot().accounting_fault);
                }
            })
            .unwrap();
    }
}
