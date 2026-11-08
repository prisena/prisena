//! Original-paid role-local retirement producer. No Source/Job/Task/account
//! back-reference is retained. Only the existing Job driver sends its fixed
//! datagrams; actual sender Arc/Mutex/Weak destruction precedes final Control.
use crate::hdfs_execution::{HdfsExecutionError, ImportedSettlementControl};
use crate::source_metadata::SourceInfo;
use prisena_format_plugin_contract::{
    reader_partition::{
        ALIAS_RELEASE_BYTES, FormatPartitionGrant, ReaderAliasesReleased, ReaderWorkRetired,
        WORK_RETIRED_BYTES,
    },
    reader_retirement::{ImportEnd, JobBinding, Kind, Message, RETIREMENT_FRAME_BYTES, Role},
};
use sha2::{Digest, Sha256};
use std::{
    alloc::Layout,
    sync::{Arc, Mutex},
};

const ID_BYTES: usize = 128;
#[derive(Clone, Copy)]
struct Id {
    bytes: [u8; ID_BYTES],
    len: usize,
}
impl Id {
    fn new(value: &str) -> Result<Self, HdfsExecutionError> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(value, ID_BYTES) {
            return Err(HdfsExecutionError::Authority);
        }
        let mut bytes = [0; ID_BYTES];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len(),
        })
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("admitted native ID")
    }
}
#[derive(Clone, Copy)]
struct Identity {
    job: Id,
    epoch: Id,
    source: Id,
    pregrant: [u8; 32],
    readiness: [u8; 32],
    release: [u8; 32],
}
#[derive(Default)]
struct State {
    partition: Option<FormatPartitionGrant>,
    source: bool,
    import: Option<ImportEnd>,
    bootstrap_values: bool,
    work: Option<[u8; WORK_RETIRED_BYTES]>,
    values: Option<[u8; ALIAS_RELEASE_BYTES]>,
    sent: u8,
    ordinal: u8,
    outbound: Option<[u8; RETIREMENT_FRAME_BYTES]>,
    fault: bool,
    value_keeper: Option<crate::hdfs_value_retirement::ValueKeeper>,
    keeper_registered: bool,
    cancellation_control: Option<crate::hdfs_execution::InitialCancellationCustody>,
    native_events: Option<crate::native_job_events::NativeJobEventKeeper>,
}
pub(crate) struct ReaderRetirement {
    channel: u64,
    role: Role,
    identity: Identity,
    role_nonce: [u8; 32],
    state: Mutex<State>,
    changed: Arc<tokio::sync::Notify>,
    // Moved out of the SAME original source/Open pregrant before allocation;
    // Drop cannot return the real Host's debit or create a replacement account.
    _control: ImportedSettlementControl,
}
impl ReaderRetirement {
    pub(crate) fn layout() -> Result<Layout, HdfsExecutionError> {
        let (arc, _) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Self>())
            .map_err(|_| HdfsExecutionError::Capacity)?;
        let bytes = arc
            .pad_to_align()
            .size()
            .checked_add(71)
            .and_then(|n| n.checked_add(size_of::<Identity>()))
            .and_then(|n| n.checked_add(2 * RETIREMENT_FRAME_BYTES))
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<Self>()).map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn new(
        role: Role,
        channel: u64,
        job: &str,
        info: &SourceInfo,
        changed: Arc<tokio::sync::Notify>,
        control: ImportedSettlementControl,
    ) -> Result<Self, HdfsExecutionError> {
        let pregrant = if role == Role::SourceRoot {
            info.initial_pregrant_nonce
        } else {
            info.pregrant_nonce
        };
        if role == Role::Format || !control.matches(Self::layout()?, role, &pregrant) {
            return Err(HdfsExecutionError::Authority);
        }
        Ok(Self {
            channel,
            role,
            identity: Identity {
                job: Id::new(job)?,
                epoch: Id::new(&info.worker_epoch)?,
                source: Id::new(&info.source_reference)?,
                pregrant,
                readiness: info.source_readiness,
                release: info.release_nonce,
            },
            role_nonce: if role == Role::SourceRoot {
                info.release_nonce
            } else {
                info.pregrant_nonce
            },
            state: Mutex::new(State {
                ordinal: 1,
                ..State::default()
            }),
            changed,
            _control: control,
        })
    }
    pub(crate) fn format(
        source: &Self,
        original: FormatPartitionGrant,
        control: ImportedSettlementControl,
        operation_pregrant: &[u8; 32],
    ) -> Result<Self, HdfsExecutionError> {
        if source.role != Role::SourceRoot
            || !control.matches(Self::layout()?, Role::Format, operation_pregrant)
        {
            return Err(HdfsExecutionError::Authority);
        }
        original
            .validate(0)
            .map_err(|_| HdfsExecutionError::Authority)?;
        Ok(Self {
            channel: source.channel,
            role: Role::Format,
            identity: Identity {
                pregrant: control.pregrant(),
                ..source.identity
            },
            role_nonce: original.partition_nonce,
            state: Mutex::new(State {
                partition: Some(original),
                ordinal: 1,
                ..State::default()
            }),
            changed: Arc::clone(&source.changed),
            _control: control,
        })
    }
    pub(crate) fn warm(&self) {
        drop(
            self.state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
    }
    fn update<T>(
        &self,
        f: impl FnOnce(&mut State) -> Result<T, HdfsExecutionError>,
    ) -> Result<T, HdfsExecutionError> {
        let result = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if state.fault {
                return Err(HdfsExecutionError::Invariant);
            }
            let result = f(&mut state);
            if result.is_err() {
                state.fault = true;
            }
            result
        };
        self.changed.notify_waiters();
        result
    }
    fn nonce(&self, kind: &[u8], original: &FormatPartitionGrant) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(kind);
        hash.update(self.identity.pregrant);
        hash.update(self.identity.job.get().as_bytes());
        hash.update(original.partition_nonce);
        hash.finalize().into()
    }
    pub(crate) fn source_retired(&self) {
        let _ = self.update(|state| {
            if self.role != Role::SourceRoot || state.source {
                return Err(HdfsExecutionError::Invariant);
            }
            state.source = true;
            Ok(())
        });
    }
    pub(crate) fn work_retired(&self, end: ImportEnd) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if self.role == Role::OpenImport {
                if state.import.is_some() || state.sent != 0 {
                    return Err(HdfsExecutionError::Invariant);
                }
                state.import = Some(end);
                return Ok(());
            }
            if self.role != Role::Format
                || end != ImportEnd::Joined
                || state.work.is_some()
                || state.sent & 1 != 0
            {
                return Err(HdfsExecutionError::Invariant);
            }
            let original = state
                .partition
                .as_ref()
                .ok_or(HdfsExecutionError::Invariant)?;
            let value = ReaderWorkRetired {
                correlation: original.source.correlation,
                partition_nonce: original.partition_nonce,
                partition_digest: original
                    .digest()
                    .map_err(|_| HdfsExecutionError::Invariant)?,
                work_nonce: self.nonce(b"prisena-reader-work-retired-v1\0", original),
            };
            let mut frame = [0; WORK_RETIRED_BYTES];
            value
                .encode(&mut frame, original)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.work = Some(frame);
            Ok(())
        })
    }
    /// Only after all independently retained bootstrap owners and their
    /// actual controller/backing shells have physically retired.
    pub(crate) fn bootstrap_values_retired(&self) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if self.role != Role::OpenImport || state.bootstrap_values || state.sent & 2 != 0 {
                return Err(HdfsExecutionError::Invariant);
            }
            state.bootstrap_values = true;
            Ok(())
        })
    }
    pub(crate) fn aliases_retired(&self) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if self.role != Role::Format {
                return Err(HdfsExecutionError::Invariant);
            }
            if state.values.is_some() || state.sent & 2 != 0 {
                return Ok(());
            }
            let original = state
                .partition
                .as_ref()
                .ok_or(HdfsExecutionError::Invariant)?;
            let value = ReaderAliasesReleased {
                correlation: original.source.correlation,
                partition_nonce: original.partition_nonce,
                partition_digest: original
                    .digest()
                    .map_err(|_| HdfsExecutionError::Invariant)?,
                release_nonce: self.nonce(b"prisena-reader-aliases-retired-v1\0", original),
            };
            let mut frame = [0; ALIAS_RELEASE_BYTES];
            value
                .encode(&mut frame, original)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.values = Some(frame);
            Ok(())
        })
    }
    pub(crate) fn peek_frame(
        &self,
        channel: u64,
    ) -> Result<Option<[u8; RETIREMENT_FRAME_BYTES]>, HdfsExecutionError> {
        if self.channel != channel {
            return Ok(None);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if state.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        {
            if let Some(frame) = state.outbound {
                return Ok(Some(frame));
            }
            let source_payload = {
                let mut p = [0; 64];
                p[..32].copy_from_slice(&self.identity.readiness);
                p[32..].copy_from_slice(&self.identity.release);
                p
            };
            let import_payload = [match state.import {
                Some(ImportEnd::Joined) => 1,
                Some(ImportEnd::NeverRegisteredDestroyed) => 2,
                None => 0,
            }];
            let (kind, payload): (Kind, &[u8]) = if self.role == Role::SourceRoot
                && state.source
                && state.sent == 0
            {
                (Kind::SourceReleased, &source_payload)
            } else if self.role == Role::OpenImport && state.import.is_some() && state.sent == 0 {
                (Kind::ImportWorkRetired, &import_payload)
            } else if self.role == Role::OpenImport && state.bootstrap_values && state.sent == 1 {
                (Kind::BootstrapValuesRetired, &[])
            } else if let Some(frame) = state.work.as_ref().filter(|_| state.sent & 1 == 0) {
                (Kind::WorkRetired, frame)
            } else if let Some(frame) = state.values.as_ref().filter(|_| state.sent & 2 == 0) {
                (Kind::ValuesReleased, frame)
            } else {
                return Ok(None);
            };
            let mut frame = [0; RETIREMENT_FRAME_BYTES];
            self.message(kind, state.ordinal, payload)
                .encode(&mut frame)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.outbound = Some(frame);
            Ok(Some(frame))
        }
    }
    fn message<'a>(&'a self, kind: Kind, ordinal: u8, payload: &'a [u8]) -> Message<'a> {
        Message {
            role: self.role,
            kind,
            ordinal,
            job: JobBinding::Accepted(self.identity.job.get()),
            worker_epoch: self.identity.epoch.get(),
            source_reference: self.identity.source.get(),
            pregrant_nonce: self.identity.pregrant,
            role_nonce: self.role_nonce,
            payload,
        }
    }
    /// Called only after a successful atomic datagram send of this exact frame.
    /// WouldBlock leaves its original fixed frame/ordinal unchanged.
    pub(crate) fn sent(
        &self,
        frame: &[u8; RETIREMENT_FRAME_BYTES],
    ) -> Result<(), HdfsExecutionError> {
        self.update(|state| {
            if state.outbound.as_ref() != Some(frame) {
                return Err(HdfsExecutionError::Invariant);
            }
            let value = Message::decode(frame).map_err(|_| HdfsExecutionError::Invariant)?;
            state.sent |= if matches!(
                value.kind,
                Kind::ValuesReleased | Kind::BootstrapValuesRetired
            ) {
                2
            } else {
                1
            };
            state.ordinal = state
                .ordinal
                .checked_add(1)
                .ok_or(HdfsExecutionError::Invariant)?;
            state.outbound = None;
            if value.kind == Kind::WorkRetired {
                state.work = None;
            }
            if value.kind == Kind::ValuesReleased {
                state.values = None;
            }
            Ok(())
        })
    }
    pub(crate) fn ready(&self) -> bool {
        self.state.lock().is_ok_and(|s| {
            !s.fault
                && s.outbound.is_none()
                && s.value_keeper.is_none()
                && s.cancellation_control.is_none()
                && s.native_events.is_none()
                && s.sent == if self.role == Role::SourceRoot { 1 } else { 3 }
        })
    }
    pub(crate) fn retain_value<T: crate::OriginalValueRetirement>(
        &self,
        value: T,
        backing: crate::HdfsAllocationLoan,
    ) -> Result<(), crate::OriginalValueRegistrationRefused<T>> {
        let state = self.state.lock();
        let mut state = match state {
            Ok(state) => state,
            Err(_) => {
                drop(backing);
                return Err(crate::OriginalValueRegistrationRefused {
                    error: HdfsExecutionError::Invariant,
                    owner: value,
                });
            }
        };
        if self.role != Role::Format
            || state.fault
            || state.keeper_registered
            || state.sent & 2 != 0
        {
            drop(state);
            drop(backing);
            return Err(crate::OriginalValueRegistrationRefused {
                error: HdfsExecutionError::Authority,
                owner: value,
            });
        }
        // All known refusal branches preserve value on the caller's stack.
        // Only this success path constructs its prepaid actual concrete Box.
        state.value_keeper = Some(crate::hdfs_value_retirement::ValueKeeper::new(
            value, backing,
        ));
        state.keeper_registered = true;
        drop(state);
        self.changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn retain_native_events(
        &self,
        keeper: crate::native_job_events::NativeJobEventKeeper,
    ) -> Result<
        (),
        (
            HdfsExecutionError,
            crate::native_job_events::NativeJobEventKeeper,
        ),
    > {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => return Err((HdfsExecutionError::Invariant, keeper)),
        };
        if self.role != Role::OpenImport || state.native_events.is_some() || state.sent & 2 != 0 {
            return Err((HdfsExecutionError::Authority, keeper));
        }
        state.native_events = Some(keeper);
        drop(state);
        self.changed.notify_waiters();
        Ok(())
    }
    pub(crate) fn reap_native_events(&self) -> Result<bool, HdfsExecutionError> {
        let keeper = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .native_events
            .take();
        let Some(mut keeper) = keeper else {
            return Ok(false);
        };
        if keeper.try_retire() {
            drop(keeper);
            Ok(false)
        } else {
            self.state
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?
                .native_events = Some(keeper);
            Ok(true)
        }
    }
    pub(crate) fn retain_initial_cancellation(
        &self,
        control: crate::hdfs_execution::InitialCancellationCustody,
    ) -> Result<(), HdfsExecutionError> {
        if self.role != Role::OpenImport || control.pregrant() != self.identity.pregrant {
            return Err(HdfsExecutionError::Authority);
        }
        self.update(|state| {
            if state.cancellation_control.is_some() {
                return Err(HdfsExecutionError::Invariant);
            }
            state.cancellation_control = Some(control);
            Ok(())
        })
    }
    pub(crate) fn reap_initial_cancellation(&self) -> Result<bool, HdfsExecutionError> {
        let control = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .cancellation_control
            .take();
        let Some(mut control) = control else {
            return Ok(false);
        };
        if control.try_retire() {
            drop(control);
            return Ok(true);
        }
        self.state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .cancellation_control = Some(control);
        Ok(true)
    }
    pub(crate) fn reap_value(&self) -> Result<bool, HdfsExecutionError> {
        let keeper = self
            .state
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .value_keeper
            .take();
        let Some(mut keeper) = keeper else {
            return Ok(false);
        };
        // Its real loan destructors can notify VALUES through this same actor;
        // never hold the actor lock while calling or dropping the producer.
        match keeper.reap() {
            Ok(true) => {
                drop(keeper);
                Ok(false)
            }
            Ok(false) => {
                self.state
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?
                    .value_keeper = Some(keeper);
                Ok(true)
            }
            Err(error) => {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                state.value_keeper = Some(keeper);
                state.fault = true;
                Err(error)
            }
        }
    }
    pub(crate) fn source_reference(&self) -> &str {
        self.identity.source.get()
    }
    pub(crate) fn changed_signal(&self) -> Arc<tokio::sync::Notify> {
        self.changed.clone()
    }
    pub(crate) fn channel(&self) -> u64 {
        self.channel
    }
    pub(crate) fn role(&self) -> Role {
        self.role
    }
    pub(crate) fn finish(self) -> Result<[u8; RETIREMENT_FRAME_BYTES], HdfsExecutionError> {
        if !self.ready() {
            return Err(HdfsExecutionError::Invariant);
        }
        let ordinal = if self.role == Role::SourceRoot { 2 } else { 3 };
        let mut frame = [0; RETIREMENT_FRAME_BYTES];
        self.message(Kind::ControlRetired, ordinal, &[])
            .encode(&mut frame)
            .map_err(|_| HdfsExecutionError::Invariant)?;
        // Caller consumed sole Arc with no Weak; its backing is already free.
        // Actual Mutex/pending/identity/controller now die before stack notice.
        drop(self);
        Ok(frame)
    }
}
