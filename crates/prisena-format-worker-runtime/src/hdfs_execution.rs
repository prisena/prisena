//! Original HDFS Open execution and imported Format subdivisions.
//!
//! The owner is private to the real runtime Job. Public profiles describe a
//! compiled caller's requirements; they cannot construct an account or a loan.
//! Source controls are imported on the authenticated native Submit path. The
//! distinct Format partition is consumed once after complete witness import.
//! Returns below only retire a subdivision of that same outstanding Host debit;
//! no Drop sends a Host refund or manufactures another operation/global pool.

mod initial_cancellation;
pub(crate) use initial_cancellation::InitialCancellationCustody;

use std::alloc::Layout;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio_util::sync::CancellationToken;

use prisena_format_plugin_contract::grpc_wire::ReaderFormatRequirements;
use prisena_format_plugin_contract::reader_grant::{NativeIdentity, native_identity_fingerprint};
use prisena_format_plugin_contract::reader_partition::FormatPartitionGrant;

use crate::source_metadata::{SourceInfo, SourceInfoExt};
use prisena_format_plugin_contract::reader_retirement::{ImportEnd, Role};

fn role_index(role: Role) -> usize {
    match role {
        Role::SourceRoot => 0,
        Role::OpenImport => 1,
        Role::Format => 2,
    }
}
struct RetirementLinks {
    weak: [Weak<crate::reader_retirement::ReaderRetirement>; 3],
    pending: [Option<Arc<crate::reader_retirement::ReaderRetirement>>; 3],
}
impl Default for RetirementLinks {
    fn default() -> Self {
        Self {
            weak: std::array::from_fn(|_| Weak::new()),
            pending: std::array::from_fn(|_| None),
        }
    }
}

const MAX_OPERATION_BYTES: usize = 128 * 1024 * 1024;
const MAX_WITNESS_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsExecutionError {
    Capacity,
    Authority,
    Deadline,
    Invariant,
}

/// Frozen compiled minimum/control requirement, not a retained-metadata policy
/// maximum, account, source or native qualification. Actual metadata allocations
/// borrow their qualified requested Layouts dynamically from the original share;
/// a 192 MiB semantic policy does not prepay or enlarge a 128 MiB operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HdfsOpenResourceProfile {
    /// Independently compiled selected original bootstrap requirements.
    pub bootstrap: prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements,
    pub metadata_profile_digest: [u8; 32],
    pub execution_profile_digest: [u8; 32],
    pub planning_bytes: usize,
    pub working_bytes: usize,
    pub quarantine_bytes: usize,
    /// Complete actual task/queue/driver/controller quote, distinct from values.
    pub control_bytes: usize,
    pub control_ipc_bytes: usize,
    pub output_ipc_bytes: usize,
}
impl HdfsOpenResourceProfile {
    pub(crate) fn validate(self) -> Result<(), HdfsExecutionError> {
        self.bootstrap
            .validate()
            .map_err(|_| HdfsExecutionError::Capacity)?;
        let values = self
            .planning_bytes
            .checked_add(self.working_bytes)
            .and_then(|value| value.checked_add(self.quarantine_bytes))
            .and_then(|value| value.checked_add(self.control_bytes))
            .and_then(|value| value.checked_add(self.bootstrap.live_bytes))
            .ok_or(HdfsExecutionError::Capacity)?;
        if self.metadata_profile_digest == [0; 32]
            || self.execution_profile_digest == [0; 32]
            || self.planning_bytes == 0
            || self.working_bytes == 0
            || self.quarantine_bytes == 0
            || self.control_bytes == 0
            || self.control_ipc_bytes < prisena_format_plugin_contract::reader_range::HEADER_BYTES
            || self.control_ipc_bytes > self.control_bytes
            || self.output_ipc_bytes == 0
            || self
                .control_ipc_bytes
                .checked_add(self.quarantine_bytes)
                .and_then(|n| n.checked_add(self.output_ipc_bytes))
                .and_then(|n| n.checked_add(self.bootstrap.ipc_bytes))
                .is_none_or(|n| n > MAX_OPERATION_BYTES)
            || values > MAX_OPERATION_BYTES
        {
            return Err(HdfsExecutionError::Capacity);
        }
        Ok(())
    }
    pub(crate) fn requirements(self) -> ReaderFormatRequirements {
        ReaderFormatRequirements {
            execution_profile_digest: self.execution_profile_digest.to_vec(),
            planning_bytes: self.planning_bytes as u64,
            working_bytes: self.working_bytes as u64,
            quarantine_bytes: self.quarantine_bytes as u64,
            control_bytes: self.control_bytes as u64,
            control_ipc_bytes: self.control_ipc_bytes as u64,
            output_ipc_bytes: self.output_ipc_bytes as u64,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    PreJob,
    Admitted,
    Importing,
    Ready,
    AwaitDescriptor,
    Executing,
    AwaitHostCompletion,
    Completed,
    Burned,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProducerPhase {
    Unlaunched,
    Registered,
    Joined,
    RetiringUnlaunched,
    RetiredUnlaunched,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Domain {
    Witness,
    OpenControl,
    Work,
    Values,
    Quarantine,
    BootstrapValues,
}
impl Domain {
    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HdfsExecutionUsage {
    pub witness_bytes: usize,
    pub open_control_bytes: usize,
    pub work_bytes: usize,
    pub values_bytes: usize,
    pub quarantine_bytes: usize,
    pub bootstrap_values_bytes: usize,
    pub bootstrap_ipc_bytes: usize,
    pub bootstrap_sealed: bool,
    pub has_accepted_job: bool,
    pub peak_bytes: usize,
    pub ipc_live_bytes: usize,
    pub metadata_received_bytes: u64,
    pub ipc_sent: u64,
    pub ipc_received: u64,
    /// Latched only by the real registered task's Join caller, independent of
    /// later control/Work/value physical owners.
    pub producer_joined: bool,
    pub work_retired: bool,
    pub never_started_retired: bool,
    pub fault: bool,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum NativePublication {
    NotAttempted,
    Publishing,
    Published,
    Blocked,
}
struct State {
    native_publication: NativePublication,
    phase: Phase,
    capacity: [usize; 6],
    used: [usize; 6],
    bootstrap_ipc_capacity: usize,
    bootstrap_ipc_used: usize,
    bootstrap_created: bool,
    bootstrap_sealed: bool,
    bootstrap_retired: bool,
    peak: usize,
    ipc_sent: u64,
    ipc_received: u64,
    metadata_received: u64,
    work_ipc_capacity: usize,
    work_ipc_used: usize,
    quarantine_ipc_capacity: usize,
    quarantine_ipc_used: usize,
    output_ipc_capacity: usize,
    output_ipc_used: usize,
    ipc_assigned: u64,
    range_admissions: u32,
    partition: Option<FormatPartitionGrant>,
    producer: ProducerPhase,
    actual_task_joined: bool,
    detached_control: [usize; 3],
    retirement_attached: [bool; 3],
    fault: bool,
    initial_cancel_claimed: bool,
}
#[derive(Clone, Copy)]
enum OriginalPrejobMode {
    Reading(HdfsOpenResourceProfile),
    KnownStructural(prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements),
}
impl OriginalPrejobMode {
    fn reading(self) -> Result<HdfsOpenResourceProfile, HdfsExecutionError> {
        match self {
            Self::Reading(profile) => Ok(profile),
            Self::KnownStructural(_) => Err(HdfsExecutionError::Authority),
        }
    }
}
struct Account {
    state: Mutex<State>,
    imported_correlation: OnceLock<prisena_format_plugin_contract::hdfs_reader::Correlation>,
    mode: OriginalPrejobMode,
    job: OnceLock<OriginalJob>,
    window: OriginalWindow,
    worker_epoch: String,
    source: String,
    connection: [u8; 32],
    binding: [u8; 32],
    source_correlation_epoch: u64,
    source_readiness: [u8; 32],
    witness_fingerprint: [u8; 32],
    pregrant_nonce: [u8; 32],
    initial_pregrant_nonce: [u8; 32],
    deadline_ns: u64,
    cancellation: CancellationToken,
    native_cancellation: Mutex<Option<tokio_util::sync::NativeCancellationToken>>,
    native_token_required: std::sync::atomic::AtomicBool,
    shutdown: CancellationToken,
    retirement: Mutex<RetirementLinks>,
    control_scope: Mutex<Weak<crate::hdfs_control::ScopeState>>,
}
/// Inline actual Runtime-created Job binding; no fabricated pending ID or
/// String constructor runs while the original wallet is in its pre-Job state.
struct OriginalJob {
    bytes: [u8; 128],
    len: u8,
}
impl OriginalJob {
    fn new(job: &str) -> Result<Self, HdfsExecutionError> {
        native_identity_fingerprint(NativeIdentity::Job, job)
            .map_err(|_| HdfsExecutionError::Authority)?;
        if job.len() > 128 {
            return Err(HdfsExecutionError::Authority);
        }
        let mut bytes = [0; 128];
        bytes[..job.len()].copy_from_slice(job.as_bytes());
        Ok(Self {
            bytes,
            len: job.len() as u8,
        })
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("admitted Runtime Job")
    }
}
/// Frozen actual header owner Window. This is bounded inline data within the
/// complete original Account Layout paid before its Arc constructor; it has no
/// heap, account, payer, Scope or publication/fence authority of its own.
struct OriginalWindow {
    bytes: [u8; 128],
    len: u8,
}
impl OriginalWindow {
    fn new(value: &str) -> Result<Self, HdfsExecutionError> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(value, 128) {
            return Err(HdfsExecutionError::Authority);
        }
        let mut bytes = [0; 128];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated original Window")
    }
}
pub(crate) struct NativeEventSourceIdentity<'a> {
    pub job: Option<&'a str>,
    pub worker_epoch: &'a str,
    pub source: &'a str,
    pub source_epoch: u64,
    pub deadline_ns: u64,
}
pub(crate) struct NativeEventIdentity<'a> {
    pub job: &'a str,
}
/// Only private strong wrappers exist. Last-drop first frees ArcInner, then
/// all actual account/mutex/identity backing, then emits the Source fact.
struct AccountRef(Option<Arc<Account>>);
#[cfg(test)]
thread_local! { static PREJOB_ACCOUNT_CONSTRUCTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(crate) fn prejob_account_constructions_for_test() -> usize {
    PREJOB_ACCOUNT_CONSTRUCTIONS.with(std::cell::Cell::get)
}
impl AccountRef {
    fn new(account: Account) -> Self {
        #[cfg(test)]
        PREJOB_ACCOUNT_CONSTRUCTIONS.with(|count| count.set(count.get() + 1));
        // All selected native mutex backends are already included in the
        // original SourceRoot invoice. Initialize each before strong aliases
        // can race their lazy platform allocation.
        drop(
            account
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        drop(
            account
                .retirement
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        drop(
            account
                .control_scope
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        drop(
            account
                .native_cancellation
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Self(Some(Arc::new(account)))
    }
    fn ptr_eq(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(
            a.0.as_ref().expect("account"),
            b.0.as_ref().expect("account"),
        )
    }
}
impl std::ops::Deref for AccountRef {
    type Target = Account;
    fn deref(&self) -> &Account {
        self.0.as_deref().expect("live original account")
    }
}
impl Clone for AccountRef {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(self.0.as_ref().expect("account"))))
    }
}
impl Drop for AccountRef {
    fn drop(&mut self) {
        if let Some(arc) = self.0.take()
            && let Some(account) = Arc::into_inner(arc)
        {
            let retirement = account
                .retirement
                .lock()
                .map(|mut links| std::mem::take(&mut links.weak[role_index(Role::SourceRoot)]))
                .unwrap_or_default();
            let trustworthy = account.state.lock().is_ok_and(|state| !state.fault);
            drop(account);
            if trustworthy && let Some(retirement) = retirement.upgrade() {
                retirement.source_retired();
            }
        }
    }
}

/// One consumed subshare of the authenticated original Open pregrant. This is
/// move-only, has no decoder/public constructor and contains no reference to
/// the source/account it observes. Drop never refunds the original Host debit.
pub(crate) struct ImportedSettlementControl {
    _bytes: usize,
    _pregrant: [u8; 32],
    role: Role,
}
impl ImportedSettlementControl {
    pub(crate) fn pregrant(&self) -> [u8; 32] {
        self._pregrant
    }
    pub(crate) fn matches(&self, layout: Layout, role: Role, pregrant: &[u8; 32]) -> bool {
        self._bytes == layout.size() && self.role == role && &self._pregrant == pregrant
    }
}

impl Account {
    fn bound_job(&self) -> Result<&str, HdfsExecutionError> {
        self.job
            .get()
            .map(OriginalJob::get)
            .ok_or(HdfsExecutionError::Authority)
    }
    fn update<T>(
        &self,
        f: impl FnOnce(&mut State) -> Result<T, HdfsExecutionError>,
    ) -> Result<T, HdfsExecutionError> {
        let (result, fault) = {
            let mut state = self.state.lock().unwrap_or_else(|poison| {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            });
            let result = if state.fault {
                Err(HdfsExecutionError::Invariant)
            } else {
                f(&mut state)
            };
            if matches!(result, Err(HdfsExecutionError::Invariant)) {
                state.fault = true;
            }
            (result, state.fault)
        };
        if fault {
            self.shutdown.cancel();
        }
        result
    }
    fn is_call_cancelled(&self) -> bool {
        match self.native_cancellation.lock() {
            Ok(token) if token.is_some() => {
                token.as_ref().is_some_and(|token| token.is_cancelled())
                    || self.cancellation.is_cancelled()
            }
            Err(_) => true,
            Ok(_)
                if self
                    .native_token_required
                    .load(std::sync::atomic::Ordering::Acquire) =>
            {
                true
            }
            Ok(_) => self.cancellation.is_cancelled(),
        }
    }
    fn current(&self) -> Result<(), HdfsExecutionError> {
        if self.is_call_cancelled() || self.shutdown.is_cancelled() {
            return Err(HdfsExecutionError::Authority);
        }
        if crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?
            >= self.deadline_ns
        {
            return Err(HdfsExecutionError::Deadline);
        }
        let now = crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?;
        self.update(|state| {
            if state
                .partition
                .is_some_and(|partition| now >= partition.source.deadline_ns())
            {
                return Err(HdfsExecutionError::Deadline);
            }
            if state.phase == Phase::Burned
                || state.actual_task_joined
                || matches!(
                    state.producer,
                    ProducerPhase::Joined | ProducerPhase::RetiredUnlaunched
                )
            {
                Err(HdfsExecutionError::Authority)
            } else {
                Ok(())
            }
        })
    }
}

/// Sole original Job owner. No SDK/caller/public constructor can create it.
pub(crate) struct HdfsExecutionOwner {
    account: AccountRef,
}
impl HdfsExecutionOwner {
    pub(crate) fn block_native_publication(&self) {
        let _ = self.account.update(|state| {
            state.native_publication = NativePublication::Blocked;
            Ok(())
        });
    }
    /// Actual pre-Job caller token; it becomes the SAME scheduler Job token.
    /// Cloning this handle creates no Job/producer/account or capacity.
    pub(crate) fn prejob_cancellation(&self) -> crate::retained_current::ProjectionCancellation {
        match self
            .account
            .native_cancellation
            .lock()
            .ok()
            .and_then(|token| token.clone())
        {
            Some(token) => crate::retained_current::ProjectionCancellation::Native(token),
            None => crate::retained_current::ProjectionCancellation::Ordinary(
                self.account.cancellation.clone(),
            ),
        }
    }
    /// Component-fixture convenience only. Production metadata admission uses
    /// the actual pre-Job import and consumes its one authenticated Submit bind.
    #[cfg(test)]
    pub(crate) fn import_original_open<T: crate::source_metadata::SourceText>(
        profile: HdfsOpenResourceProfile,
        info: &SourceInfo<T>,
        actual_job: &str,
        cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<Self, HdfsExecutionError> {
        let original = Self::import_prejob_original_open(profile, info, cancellation, shutdown)?;
        original.bind_actual_job(actual_job)?;
        Ok(original)
    }
    /// Pure complete original/profile/bound identity checks, before even an
    /// ended original may rely on the Host's committed fixed-raw predebit. No
    /// account/token/scope allocation or deadline refresh occurs here.
    pub(crate) fn validate_prejob_original_open<T: crate::source_metadata::SourceText>(
        profile: HdfsOpenResourceProfile,
        info: &SourceInfo<T>,
    ) -> Result<usize, HdfsExecutionError> {
        profile.validate()?;
        info.validate_capacities()
            .map_err(|_| HdfsExecutionError::Capacity)?;
        let import_quote =
            prisena_format_plugin_contract::reader_open_requirements::import_quote_with_bootstrap(
                &crate::reader_description::import_layouts()?,
                info.metadata_bytes,
                prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements {
                    live_bytes: profile.bootstrap.live_bytes,
                    ipc_bytes: profile.bootstrap.ipc_bytes,
                },
            )
            .map_err(|_| HdfsExecutionError::Capacity)?;
        if info.source_correlation_epoch == 0 {
            return Err(HdfsExecutionError::Authority);
        }
        let account_control = Self::control_quote(info)?;
        let complete_witness_minimum = account_control
            .checked_add(info.metadata_bytes)
            .and_then(|bytes| {
                bytes.checked_add(
                    crate::AdapterSourceAuthority::reader_control_quote(info)
                        .ok()?
                        .size(),
                )
            })
            .ok_or(HdfsExecutionError::Capacity)?;
        if profile.metadata_profile_digest != info.metadata_profile_digest
            || info.witness_predebited_bytes > MAX_WITNESS_BYTES
            || info.witness_predebited_bytes < complete_witness_minimum
            || info.witness_predebited_bytes < import_quote.witness_bytes
            || info.open_control_predebited_bytes < import_quote.open_control_bytes
            || info.open_control_predebited_bytes > MAX_OPERATION_BYTES
            || info.bootstrap_values_predebited_bytes != import_quote.bootstrap_values_bytes
            || info.bootstrap_ipc_predebited_bytes != import_quote.bootstrap_ipc_bytes
        {
            return Err(HdfsExecutionError::Capacity);
        }
        // Validate actual identity before any account Arc allocation. These
        // fingerprints never come from the received partition/descriptor frame.
        native_identity_fingerprint(
            NativeIdentity::FormatWorkerEpoch,
            info.worker_epoch.as_ref(),
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
        native_identity_fingerprint(
            NativeIdentity::RetainedSource,
            info.source_reference.as_ref(),
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
        native_identity_fingerprint(NativeIdentity::Connection, info.connection_id.as_ref())
            .map_err(|_| HdfsExecutionError::Authority)?;
        native_identity_fingerprint(
            NativeIdentity::CredentialBinding,
            info.credential_binding_id.as_ref(),
        )
        .map_err(|_| HdfsExecutionError::Authority)?;
        Ok(account_control)
    }
    /// Same original account before any accepted Job or registered producer.
    /// Only independently checked borrowed native-header/static-profile input
    /// may reach this constructor. Descriptors never qualify a source or payer.
    pub(crate) fn import_prejob_original_open<T: crate::source_metadata::SourceText>(
        profile: HdfsOpenResourceProfile,
        info: &SourceInfo<T>,
        cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<Self, HdfsExecutionError> {
        let account_control = Self::validate_prejob_original_open(profile, info)?;
        Self::import_prejob_state(
            OriginalPrejobMode::Reading(profile),
            info,
            account_control,
            cancellation,
            shutdown,
        )
    }
    pub(crate) fn validate_prejob_financial_original<T: crate::source_metadata::SourceText>(
        requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
        info: &SourceInfo<T>,
    ) -> Result<usize, HdfsExecutionError> {
        info.validate_capacities()
            .map_err(|_| HdfsExecutionError::Capacity)?;
        let control = Self::control_quote(info)?;
        let strings = info.materialized_bytes()?;
        if info.metadata_profile_digest != requirements.digest()
            || info.witness_predebited_bytes != requirements.metadata_control_bytes()
            || info.open_control_predebited_bytes != requirements.initial_control_bytes()
            || info.bootstrap_values_predebited_bytes != requirements.bootstrap().live_bytes
            || info.bootstrap_ipc_predebited_bytes != requirements.bootstrap().ipc_bytes
            || control
                .checked_add(strings)
                .is_none_or(|n| n > requirements.metadata_control_bytes())
            || info.source_correlation_epoch == 0
        {
            return Err(HdfsExecutionError::Authority);
        }
        for (kind, value) in [
            (
                NativeIdentity::FormatWorkerEpoch,
                info.worker_epoch.as_ref(),
            ),
            (
                NativeIdentity::RetainedSource,
                info.source_reference.as_ref(),
            ),
            (NativeIdentity::Connection, info.connection_id.as_ref()),
            (
                NativeIdentity::CredentialBinding,
                info.credential_binding_id.as_ref(),
            ),
        ] {
            native_identity_fingerprint(kind, value).map_err(|_| HdfsExecutionError::Authority)?;
        }
        Ok(control)
    }
    pub(crate) fn import_prejob_financial_original<T: crate::source_metadata::SourceText>(
        requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
        info: &SourceInfo<T>,
        cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<Self, HdfsExecutionError> {
        let control = Self::validate_prejob_financial_original(requirements, info)?;
        Self::import_prejob_state(
            OriginalPrejobMode::KnownStructural(requirements),
            info,
            control,
            cancellation,
            shutdown,
        )
    }
    fn import_prejob_state<T: crate::source_metadata::SourceText>(
        mode: OriginalPrejobMode,
        info: &SourceInfo<T>,
        account_control: usize,
        cancellation: CancellationToken,
        shutdown: CancellationToken,
    ) -> Result<Self, HdfsExecutionError> {
        if cancellation.is_cancelled()
            || shutdown.is_cancelled()
            || crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?
                >= info.operation_deadline_ns
        {
            return Err(HdfsExecutionError::Authority);
        }
        let window = OriginalWindow::new(info.window.as_ref())?;
        Ok(Self {
            account: AccountRef::new(Account {
                state: Mutex::new(State {
                    native_publication: if matches!(mode, OriginalPrejobMode::Reading(_)) {
                        NativePublication::NotAttempted
                    } else {
                        NativePublication::Blocked
                    },
                    phase: Phase::PreJob,
                    capacity: [
                        info.witness_predebited_bytes,
                        info.open_control_predebited_bytes,
                        0,
                        0,
                        0,
                        info.bootstrap_values_predebited_bytes,
                    ],
                    bootstrap_ipc_capacity: info.bootstrap_ipc_predebited_bytes,
                    bootstrap_ipc_used: 0,
                    bootstrap_created: false,
                    bootstrap_sealed: false,
                    bootstrap_retired: false,
                    // Complete account/control is part of the ORIGINAL
                    // SourceRoot witness invoice, before its Arc allocation.
                    // It survives every alias that still needs this account.
                    used: [account_control, 0, 0, 0, 0, 0],
                    peak: account_control,
                    ipc_sent: 0,
                    ipc_received: 0,
                    metadata_received: 0,
                    work_ipc_capacity: 0,
                    work_ipc_used: 0,
                    quarantine_ipc_capacity: 0,
                    quarantine_ipc_used: 0,
                    output_ipc_capacity: 0,
                    output_ipc_used: 0,
                    ipc_assigned: 0,
                    range_admissions: 0,
                    partition: None,
                    producer: ProducerPhase::Unlaunched,
                    actual_task_joined: false,
                    detached_control: [0; 3],
                    retirement_attached: [false; 3],
                    fault: false,
                    initial_cancel_claimed: false,
                }),
                imported_correlation: OnceLock::new(),
                mode,
                job: OnceLock::new(),
                window,
                worker_epoch: info.worker_epoch.as_ref().to_owned(),
                source: info.source_reference.as_ref().to_owned(),
                connection: native_identity_fingerprint(
                    NativeIdentity::Connection,
                    info.connection_id.as_ref(),
                )
                .map_err(|_| HdfsExecutionError::Authority)?,
                binding: native_identity_fingerprint(
                    NativeIdentity::CredentialBinding,
                    info.credential_binding_id.as_ref(),
                )
                .map_err(|_| HdfsExecutionError::Authority)?,
                source_correlation_epoch: info.source_correlation_epoch,
                source_readiness: info.source_readiness,
                witness_fingerprint: info.witness_fingerprint,
                pregrant_nonce: info.pregrant_nonce,
                initial_pregrant_nonce: info.initial_pregrant_nonce,
                deadline_ns: info.operation_deadline_ns,
                cancellation,
                native_cancellation: Mutex::new(None),
                native_token_required: std::sync::atomic::AtomicBool::new(false),
                shutdown,
                retirement: Mutex::new(RetirementLinks::default()),
                control_scope: Mutex::new(Weak::new()),
            }),
        })
    }
    /// The genuine authenticated Submit calls this once with the actual new
    /// Runtime Job, before publication/ACK. Failed/repeated binding is closed.
    pub(crate) fn bind_actual_job(&self, actual_job: &str) -> Result<(), HdfsExecutionError> {
        self.account.mode.reading()?; // financial preparation can NEVER bind a Job
        let job = OriginalJob::new(actual_job)?;
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::PreJob || state.producer != ProducerPhase::Unlaunched {
                return Err(HdfsExecutionError::Authority);
            }
            self.account
                .job
                .set(job)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.phase = Phase::Admitted;
            Ok(())
        })
    }
    pub(crate) fn control_quote<T: crate::source_metadata::SourceText>(
        info: &SourceInfo<T>,
    ) -> Result<usize, HdfsExecutionError> {
        Self::witness_account_bytes(info.source_reference.as_ref(), info.worker_epoch.as_ref())
    }
    fn witness_account_bytes(source: &str, epoch: &str) -> Result<usize, HdfsExecutionError> {
        // The Account and its identity remain paid until the last SourceRoot
        // reference leaves, including the reference needed for a release reply.
        let strings = source
            .len()
            .checked_add(epoch.len())
            .ok_or(HdfsExecutionError::Capacity)?;
        Self::fixed_control_layout()?
            .size()
            .checked_add(strings)
            .ok_or(HdfsExecutionError::Capacity)
    }
    pub(crate) fn fixed_control_layout() -> Result<Layout, HdfsExecutionError> {
        let bytes = Layout::new::<Account>()
            .size()
            .checked_add(2 * size_of::<usize>())
            .and_then(|value| value.checked_add(4 * 71))
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<Account>())
            .map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn detach_settlement_control(
        &self,
        role: Role,
        layout: Layout,
    ) -> Result<ImportedSettlementControl, HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            let role_index = role_index(role);
            let allowed = if role == Role::Format {
                state.phase == Phase::Ready
            } else {
                state.phase == Phase::Admitted
            };
            if !allowed || state.detached_control[role_index] != 0 {
                return Err(HdfsExecutionError::Authority);
            }
            let domain = if role == Role::SourceRoot {
                Domain::Witness
            } else {
                Domain::OpenControl
            };
            let index = domain.index();
            let remaining = state.capacity[index]
                .checked_sub(layout.size())
                .filter(|remaining| *remaining >= state.used[index])
                .ok_or(HdfsExecutionError::Capacity)?;
            state.capacity[index] = remaining;
            state.detached_control[role_index] = layout.size();
            Ok(())
        })?;
        Ok(ImportedSettlementControl {
            _bytes: layout.size(),
            _pregrant: if role == Role::SourceRoot {
                self.account.initial_pregrant_nonce
            } else {
                self.account.pregrant_nonce
            },
            role,
        })
    }
    pub(crate) fn prepare_retirements(
        &self,
        channel: u64,
        info: &SourceInfo,
        changed: &Arc<tokio::sync::Notify>,
    ) -> Result<(), HdfsExecutionError> {
        for role in [Role::SourceRoot, Role::OpenImport] {
            let control = self.detach_settlement_control(
                role,
                crate::reader_retirement::ReaderRetirement::layout()?,
            )?;
            let actor = Arc::new(crate::reader_retirement::ReaderRetirement::new(
                role,
                channel,
                self.account.bound_job()?,
                info,
                Arc::clone(changed),
                control,
            )?);
            actor.warm();
            self.attach_retirement(&actor)?;
            self.account
                .retirement
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?
                .pending[role_index(role)] = Some(actor);
        }
        Ok(())
    }
    fn attach_retirement(
        &self,
        actor: &Arc<crate::reader_retirement::ReaderRetirement>,
    ) -> Result<(), HdfsExecutionError> {
        let index = role_index(actor.role());
        let mut links = self
            .account
            .retirement
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        self.account.update(|state| {
            if state.retirement_attached[index] {
                return Err(HdfsExecutionError::Authority);
            }
            state.retirement_attached[index] = true;
            Ok(())
        })?;
        links.weak[index] = Arc::downgrade(actor);
        Ok(())
    }
    pub(crate) fn take_prepared_retirement(
        &self,
        role: Role,
    ) -> Result<Option<Arc<crate::reader_retirement::ReaderRetirement>>, HdfsExecutionError> {
        Ok(self
            .account
            .retirement
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .pending[role_index(role)]
        .take())
    }
    #[cfg(test)]
    fn observed_retirement(&self, role: Role) -> Arc<crate::reader_retirement::ReaderRetirement> {
        self.account.retirement.lock().unwrap().weak[role_index(role)]
            .upgrade()
            .unwrap()
    }
    fn prepare_format_retirement(
        &self,
        original: FormatPartitionGrant,
    ) -> Result<(), HdfsExecutionError> {
        let source = self
            .account
            .retirement
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .weak[role_index(Role::SourceRoot)]
        .upgrade()
        .ok_or(HdfsExecutionError::Authority)?;
        let control = self.detach_settlement_control(
            Role::Format,
            crate::reader_retirement::ReaderRetirement::layout()?,
        )?;
        let actor = Arc::new(crate::reader_retirement::ReaderRetirement::format(
            &source,
            original,
            control,
            &self.account.pregrant_nonce,
        )?);
        actor.warm();
        self.attach_retirement(&actor)?;
        self.account
            .retirement
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .pending[role_index(Role::Format)] = Some(actor);
        Ok(())
    }
    pub(crate) fn handle(&self) -> HdfsExecutionHandle {
        HdfsExecutionHandle {
            account: self.account.clone(),
        }
    }
    pub(crate) fn begin_import(&self) -> Result<HdfsExecutionHandle, HdfsExecutionError> {
        self.account.bound_job()?;
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::Admitted || state.producer != ProducerPhase::Unlaunched {
                return Err(HdfsExecutionError::Invariant);
            }
            state.phase = Phase::Importing;
            state.producer = ProducerPhase::Registered;
            Ok(())
        })?;
        Ok(self.handle())
    }
    pub(crate) fn witness_ready(&self) -> Result<(), HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::Importing {
                return Err(HdfsExecutionError::Invariant);
            }
            state.phase = Phase::Ready;
            Ok(())
        })
    }
    /// Called under the runtime's current Job/source/epoch/revocation fence,
    /// after one combined attempt was consumed and exact readiness matched.
    pub(crate) fn import_partition(
        &self,
        grant: FormatPartitionGrant,
        readiness: &[u8; 32],
        witness_length: u64,
    ) -> Result<(), HdfsExecutionError> {
        let profile = self.account.mode.reading()?; // financial can never import a format partition
        self.account.current()?;
        let c = &grant.source.correlation;
        if c.job
            != native_identity_fingerprint(NativeIdentity::Job, self.account.bound_job()?)
                .map_err(|_| HdfsExecutionError::Authority)?
            || c.format_worker_epoch
                != native_identity_fingerprint(
                    NativeIdentity::FormatWorkerEpoch,
                    &self.account.worker_epoch,
                )
                .map_err(|_| HdfsExecutionError::Authority)?
            || c.source
                != native_identity_fingerprint(NativeIdentity::RetainedSource, &self.account.source)
                    .map_err(|_| HdfsExecutionError::Authority)?
            || c.connection != self.account.connection
            || c.binding != self.account.binding
            || c.connection_revision != self.account.source_correlation_epoch
            || c.source_readiness != self.account.source_readiness
            || c.witness_fingerprint != self.account.witness_fingerprint
            || &c.format_worker_readiness != readiness
            || grant.source.length != witness_length
            || grant.source.operation_deadline_ns != self.account.deadline_ns
        {
            return Err(HdfsExecutionError::Authority);
        }
        grant
            .validate(
                crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?,
            )
            .map_err(|_| HdfsExecutionError::Authority)?;
        let format =
            usize::try_from(grant.format_bytes).map_err(|_| HdfsExecutionError::Capacity)?;
        let quarantine =
            usize::try_from(grant.quarantine_bytes).map_err(|_| HdfsExecutionError::Capacity)?;
        let control = profile.control_bytes;
        let work_ipc = profile.control_ipc_bytes;
        let output_ipc = profile.output_ipc_bytes;
        let available_output_ipc = usize::try_from(grant.ipc_live_bytes)
            .map_err(|_| HdfsExecutionError::Capacity)?
            .checked_sub(work_ipc)
            .and_then(|n| n.checked_sub(quarantine))
            .ok_or(HdfsExecutionError::Capacity)?;
        let original_control = self.account.update(|state| {
            state.capacity[Domain::OpenControl.index()]
                .checked_add(state.capacity[Domain::BootstrapValues.index()])
                .and_then(|n| n.checked_add(state.detached_control[role_index(Role::OpenImport)]))
                .and_then(|n| n.checked_add(state.detached_control[role_index(Role::Format)]))
                .ok_or(HdfsExecutionError::Invariant)
        })?;
        if available_output_ipc < output_ipc
            || format
                .checked_add(quarantine)
                .and_then(|bytes| bytes.checked_add(original_control))
                .is_none_or(|bytes| bytes > MAX_OPERATION_BYTES)
            || format.checked_sub(control).is_none_or(|values| {
                values < profile.planning_bytes.saturating_add(profile.working_bytes)
            })
            || quarantine < profile.quarantine_bytes
            || grant.owned_tasks == 0
            || grant.queued_operations == 0
        {
            return Err(HdfsExecutionError::Capacity);
        }
        // Every amount/IPC preflight above is read-only. An inadequate grant
        // neither binds a cleanup digest nor consumes original future control.
        self.prepare_format_retirement(grant)?;
        self.account.update(|state| {
            if state.phase != Phase::Ready || state.partition.is_some() {
                return Err(HdfsExecutionError::Authority);
            }
            // Move the one authenticated original share into disjoint counters;
            // no second Job account, refund/re-reservation or local pool exists.
            state.capacity[Domain::Work.index()] = control;
            state.capacity[Domain::Values.index()] = format - control;
            state.capacity[Domain::Quarantine.index()] = quarantine;
            state.work_ipc_capacity = work_ipc;
            state.quarantine_ipc_capacity = quarantine;
            state.output_ipc_capacity = output_ipc;
            self.account
                .imported_correlation
                .set(grant.source.correlation)
                .map_err(|_| HdfsExecutionError::Invariant)?;
            state.partition = Some(grant);
            state.phase = Phase::AwaitDescriptor;
            Ok(())
        })?;
        Ok(())
    }
    pub(crate) fn descriptor_ready(&self) -> Result<(), HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::AwaitDescriptor {
                return Err(HdfsExecutionError::Authority);
            }
            state.phase = Phase::Executing;
            Ok(())
        })
    }
    pub(crate) fn close_after_actual_join(&self) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            if state.producer != ProducerPhase::Registered {
                return Err(HdfsExecutionError::Invariant);
            }
            if state.phase != Phase::Completed {
                state.phase = Phase::Burned;
            }
            Ok(())
        })
    }
    pub(crate) fn verify_publication(&self) -> Result<(), HdfsExecutionError> {
        self.handle().check_completed_current()
    }
    pub(crate) fn burn(&self) {
        let _ = self.account.update(|state| {
            state.phase = Phase::Burned;
            Ok(())
        });
    }
    /// Consume the real scheduler's still-unlaunched state. This never sets
    /// Joined or manufactures a task witness; registered work cannot use it.
    pub(crate) fn begin_unlaunched_retirement(&self) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            if !matches!(state.phase, Phase::PreJob | Phase::Admitted)
                || state.producer != ProducerPhase::Unlaunched
                || state.partition.is_some()
            {
                return Err(HdfsExecutionError::Invariant);
            }
            state.phase = Phase::Burned;
            state.producer = ProducerPhase::RetiringUnlaunched;
            Ok(())
        })
    }
    /// Only after the actual plan FD and unlaunched queue/body are destroyed.
    /// No producer was registered, so no Join is claimed. A late Gate control
    /// alias keeps its real loan/canonical Weak independently until actual free.
    pub(crate) fn finish_unlaunched_retirement(&self) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            if state.phase != Phase::Burned
                || state.producer != ProducerPhase::RetiringUnlaunched
                || state.partition.is_some()
                || state.used[Domain::Work.index()] != 0
                || state.used[Domain::Values.index()] != 0
                || state.used[Domain::Quarantine.index()] != 0
                || state.work_ipc_used != 0
                || state.quarantine_ipc_used != 0
                || state.output_ipc_used != 0
            {
                return Err(HdfsExecutionError::Invariant);
            }
            state.producer = ProducerPhase::RetiredUnlaunched;
            Ok(())
        })?;
        drop(
            self.account
                .native_cancellation
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?
                .take(),
        );
        self.notify_work_retired(ImportEnd::NeverRegisteredDestroyed)?;
        self.handle().seal_bootstrap_after_producer_end()?;
        Ok(())
    }

    fn notify_work_retired(&self, end: ImportEnd) -> Result<(), HdfsExecutionError> {
        self.handle().notify_work_retired(end)
    }

    /// Called only by actual registered blocking-task Join completion. Record
    /// that fact even when independently paid Work/control aliases survive.
    /// Those aliases cannot borrow again and retain their real loans until free.
    pub(crate) fn producer_joined(&self) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            if !matches!(
                state.producer,
                ProducerPhase::Registered | ProducerPhase::Joined
            ) {
                return Err(HdfsExecutionError::Invariant);
            }
            state.actual_task_joined = true;
            Ok(())
        })?;
        drop(
            self.account
                .native_cancellation
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?
                .take(),
        );
        let handle = self.handle();
        handle.seal_bootstrap_after_producer_end()?;
        handle.emit_joined_work_retirement()?;
        handle.emit_alias_retirement()?;
        handle.emit_import_control_retirement()
    }
}

/// One borrowed same-account publication transaction. It adds no allocator,
/// account, task, Source, admission record or copied correlation. No original
/// loan may be dropped while this guard holds the Account mutex.
pub struct NativeHdfsSessionCommit<'a> {
    state: Option<std::sync::MutexGuard<'a, State>>,
    account: &'a Account,
    committed: bool,
}
impl NativeHdfsSessionCommit<'_> {
    pub fn check_current(&self) -> Result<(), HdfsExecutionError> {
        let state = self.state.as_ref().ok_or(HdfsExecutionError::Invariant)?;
        let now = crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?;
        if state.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        if state.native_publication != NativePublication::Publishing
            || self.account.is_call_cancelled()
            || self.account.shutdown.is_cancelled()
            || state
                .partition
                .is_none_or(|partition| partition.source.validate(now).is_err())
        {
            return Err(HdfsExecutionError::Authority);
        }
        Ok(())
    }

    pub fn mark_published(mut self) {
        self.state
            .as_mut()
            .expect("live native commit")
            .native_publication = NativePublication::Published;
        self.committed = true;
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
impl Drop for NativeHdfsSessionCommit<'_> {
    fn drop(&mut self) {
        let mut state = self.state.take().expect("one native commit guard");
        if !self.committed {
            state.native_publication = NativePublication::Blocked;
        }
        if std::thread::panicking() {
            state.fault = true;
        }
        let fault = state.fault;
        drop(state);
        if fault {
            self.account.shutdown.cancel();
        }
    }
}
/// Sealed capability to borrow the genuine original HDFS Format share. Cloning
/// retains that actual account; it creates no new capacity or retirement right.
#[derive(Clone)]
pub struct HdfsExecutionHandle {
    account: AccountRef,
}
impl HdfsExecutionHandle {
    fn notify_work_retired(&self, end: ImportEnd) -> Result<(), HdfsExecutionError> {
        let (import, format) = {
            let links = self
                .account
                .retirement
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            (
                links.weak[role_index(Role::OpenImport)].clone(),
                links.weak[role_index(Role::Format)].clone(),
            )
        };
        if let Some(actor) = import.upgrade() {
            actor.work_retired(end)?;
        }
        drop(import); // release its actual Weak backing before final Control
        if let Some(actor) = format.upgrade() {
            actor.work_retired(end)?;
        }
        Ok(())
    }

    fn emit_joined_work_retirement(&self) -> Result<(), HdfsExecutionError> {
        let ready = self.account.update(|state| {
            if state.actual_task_joined
                && state.producer == ProducerPhase::Registered
                && state.used[Domain::Work.index()] == 0
                && state.work_ipc_used == 0
            {
                state.producer = ProducerPhase::Joined;
                Ok(true)
            } else {
                Ok(false)
            }
        })?;
        if ready {
            self.notify_work_retired(ImportEnd::Joined)?;
        }
        Ok(())
    }
    fn emit_import_control_retirement(&self) -> Result<(), HdfsExecutionError> {
        let ready = self.account.update(|state| {
            Ok(matches!(
                state.producer,
                ProducerPhase::Joined | ProducerPhase::RetiredUnlaunched
            ) && state.bootstrap_retired
                && state.used[Domain::OpenControl.index()] == 0
                && state.used[Domain::Work.index()] == 0)
        })?;
        if ready {
            let weak = {
                let mut links = self
                    .account
                    .retirement
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                std::mem::take(&mut links.weak[role_index(Role::OpenImport)])
            };
            let signal = weak.upgrade().map(|actor| actor.changed_signal());
            drop(weak); // real control zero, and no temporary actor strong alias remains
            if let Some(signal) = signal {
                signal.notify_waiters();
            }
        }
        Ok(())
    }

    pub fn begin_native_session_commit<'a>(
        &'a self,
        fence: &crate::source_range::HdfsCompletionFence,
    ) -> Result<NativeHdfsSessionCommit<'a>, HdfsExecutionError> {
        self.validate_completion_fence(fence)?;
        let mut state = match self.account.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                state.fault = true;
                drop(state);
                self.account.shutdown.cancel();
                return Err(HdfsExecutionError::Invariant);
            }
        };
        let now = crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?;
        if state.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        if state.phase != Phase::Completed
            || state.producer != ProducerPhase::Registered
            || state.actual_task_joined
            || state.native_publication != NativePublication::NotAttempted
            || self.account.is_call_cancelled()
            || self.account.shutdown.is_cancelled()
            || state
                .partition
                .is_none_or(|partition| partition.source.validate(now).is_err())
        {
            return Err(HdfsExecutionError::Authority);
        }
        state.native_publication = NativePublication::Publishing;
        Ok(NativeHdfsSessionCommit {
            state: Some(state),
            account: &self.account,
            committed: false,
        })
    }

    pub(crate) fn imported_correlation(
        &self,
    ) -> Result<&prisena_format_plugin_contract::hdfs_reader::Correlation, HdfsExecutionError> {
        self.account
            .imported_correlation
            .get()
            .ok_or(HdfsExecutionError::Invariant)
    }
    pub(crate) fn original_identity(&self) -> usize {
        Arc::as_ptr(self.account.0.as_ref().expect("live original account")) as usize
    }
    pub(crate) fn matches_event_pregrant(
        &self,
        frame: &prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    ) -> bool {
        frame.kind == prisena_format_plugin_contract::reader_pregrant::Kind::Metadata
            && frame.operation_pregrant == self.account.pregrant_nonce
            && self.account.mode.reading().is_ok()
    }
    pub(crate) fn event_source_identity(
        &self,
    ) -> Result<NativeEventSourceIdentity<'_>, HdfsExecutionError> {
        self.account.mode.reading()?;
        Ok(NativeEventSourceIdentity {
            job: self.account.bound_job().ok(),
            worker_epoch: &self.account.worker_epoch,
            source: &self.account.source,
            source_epoch: self.account.source_correlation_epoch,
            deadline_ns: self.account.deadline_ns,
        })
    }
    pub(crate) fn event_identity(&self) -> Result<NativeEventIdentity<'_>, HdfsExecutionError> {
        self.account.mode.reading()?;
        Ok(NativeEventIdentity {
            job: self.account.bound_job()?,
        })
    }
    pub(crate) fn matches_actual_session_id(&self, id: &str) -> bool {
        self.account
            .bound_job()
            .is_ok_and(|job| id.strip_prefix("session-") == Some(job))
    }
    /// Validate only the actual accepted Job's Session ID and the original
    /// immutable header Window. This readonly check supplies no completion,
    /// Source/Ready, base qualification, account or allocation authority.
    /// The SDK separately requires its same-original completion fence.
    pub fn validate_native_session_identity(
        &self,
        session_id: &str,
        window_id: &str,
    ) -> Result<(), HdfsExecutionError> {
        self.account.mode.reading()?;
        if session_id.len() > 128
            || !self.matches_actual_session_id(session_id)
            || window_id != self.account.window.get()
        {
            return Err(HdfsExecutionError::Authority);
        }
        Ok(())
    }
    pub(crate) fn poison_account(&self) {
        let _ = self
            .account
            .update::<()>(|_| Err(HdfsExecutionError::Invariant));
    }
    pub fn retain_original_value<T: crate::OriginalValueRetirement>(
        &self,
        value: T,
    ) -> Result<(), crate::OriginalValueRegistrationRefused<T>> {
        let prepared = (|| {
            self.account.current()?;
            self.account.update(|state| {
                if state.partition.is_none()
                    || !matches!(
                        state.phase,
                        Phase::Executing | Phase::AwaitHostCompletion | Phase::Completed
                    )
                    || state.producer != ProducerPhase::Registered
                {
                    return Err(HdfsExecutionError::Authority);
                }
                Ok(())
            })?;
            let actor = {
                let links = self
                    .account
                    .retirement
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                if links.pending[role_index(Role::Format)].is_some() {
                    return Err(HdfsExecutionError::Authority);
                }
                links.weak[role_index(Role::Format)]
                    .upgrade()
                    .ok_or(HdfsExecutionError::Authority)?
            };
            let backing = self.reserve_retained(Layout::new::<T>())?;
            Ok((actor, backing))
        })();
        let (actor, backing) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                return Err(crate::OriginalValueRegistrationRefused {
                    error,
                    owner: value,
                });
            }
        };
        actor.retain_value(value, backing)
    }

    /// Run the Format role's existing value keeper after releasing this
    /// Job's result and Session. The raw release waits on that same role.
    pub(crate) fn reap_values_for_release(&self) -> Result<(), HdfsExecutionError> {
        let actor = self
            .account
            .retirement
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?
            .weak[role_index(Role::Format)]
        .upgrade();
        if let Some(actor) = actor {
            actor.reap_value()?;
        }
        Ok(())
    }

    pub(crate) fn release_payload_retired(&self) -> Result<bool, HdfsExecutionError> {
        let account_bytes = HdfsExecutionOwner::witness_account_bytes(
            &self.account.source,
            &self.account.worker_epoch,
        )?;
        self.account.update(|state| {
            let witness = state.used[Domain::Witness.index()];
            if witness < account_bytes {
                return Err(HdfsExecutionError::Invariant);
            }
            Ok(witness == account_bytes
                && state.used[Domain::Work.index()] == 0
                && state.used[Domain::Quarantine.index()] == 0
                && state.used[Domain::Values.index()] == 0
                && state.work_ipc_used == 0
                && state.quarantine_ipc_used == 0
                && state.output_ipc_used == 0)
        })
    }

    pub fn is_same_original(&self, other: &Self) -> bool {
        AccountRef::ptr_eq(&self.account, &other.account)
    }
    pub(crate) fn profile(&self) -> Result<HdfsOpenResourceProfile, HdfsExecutionError> {
        self.account.mode.reading()
    }
    /// Validate the genuine completed fence against this exact original account
    /// before native Session-store allocation or publication side effects.
    pub fn validate_completion_fence(
        &self,
        fence: &crate::source_range::HdfsCompletionFence,
    ) -> Result<(), HdfsExecutionError> {
        if !self.is_same_original(fence.original_execution()) {
            return Err(HdfsExecutionError::Authority);
        }
        self.check_completed_current()?;
        self.account.update(|state| {
            let original = state.partition.ok_or(HdfsExecutionError::Invariant)?;
            if self.imported_correlation()? != &original.source.correlation
                || &original.source.correlation != fence.correlation()
            {
                return Err(HdfsExecutionError::Authority);
            }
            Ok(())
        })
    }

    pub fn check_completed_current(&self) -> Result<(), HdfsExecutionError> {
        if self.account.is_call_cancelled() || self.account.shutdown.is_cancelled() {
            return Err(HdfsExecutionError::Authority);
        }
        let now = crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?;
        self.account.update(|state| {
            if state.phase != Phase::Completed
                || !matches!(
                    state.producer,
                    ProducerPhase::Registered | ProducerPhase::Joined
                )
            {
                return Err(HdfsExecutionError::Authority);
            }
            let original = state.partition.ok_or(HdfsExecutionError::Invariant)?;
            original
                .source
                .validate(now)
                .map_err(|_| HdfsExecutionError::Deadline)
        })
    }
    /// Native Job control lifetime only. Completed immutable publication may
    /// outlive the Open I/O deadline/token. This lends the pre-existing event
    /// escrow no I/O, range, reader, reserve or source-publication authority.
    pub(crate) fn native_control_current(&self) -> Result<(), HdfsExecutionError> {
        if self.account.shutdown.is_cancelled() {
            return Err(HdfsExecutionError::Authority);
        }
        let completed = self.account.update(|state| {
            Ok(state.actual_task_joined
                && state.phase == Phase::Completed
                && state.native_publication == NativePublication::Published
                && matches!(
                    state.producer,
                    ProducerPhase::Registered | ProducerPhase::Joined
                ))
        })?;
        if completed {
            Ok(())
        } else {
            self.account.current()
        }
    }
    /// Identity is valid for cleanup even after a genuine canceled/deadline
    /// outcome. It never validates success or grants new I/O/source activity.
    pub(crate) fn validate_completion_identity(
        &self,
        fence: &crate::source_range::HdfsCompletionFence,
    ) -> Result<(), HdfsExecutionError> {
        if !self.is_same_original(fence.original_execution())
            || self.imported_correlation()? != fence.correlation()
        {
            return Err(HdfsExecutionError::Authority);
        }
        Ok(())
    }
    /// Actual post-Join result publication, independent of the consumed native
    /// cancellation token. IO current stays closed. The native Runtime still
    /// holds its SAME Job cancellation/source/owner lock around this check.
    pub(crate) fn validate_joined_completion_fence(
        &self,
        fence: &crate::source_range::HdfsCompletionFence,
    ) -> Result<(), HdfsExecutionError> {
        self.validate_completion_identity(fence)?;
        if self.account.shutdown.is_cancelled() || self.account.cancellation.is_cancelled() {
            return Err(HdfsExecutionError::Authority);
        }
        let now = crate::source_range::monotonic_ns().map_err(|_| HdfsExecutionError::Invariant)?;
        self.account.update(|state| {
            if !state.actual_task_joined
                || state.producer != ProducerPhase::Joined
                || state.phase != Phase::Completed
                || state.native_publication != NativePublication::Published
                || state.used[Domain::Work.index()] != 0
            {
                return Err(HdfsExecutionError::Authority);
            }
            state
                .partition
                .ok_or(HdfsExecutionError::Invariant)?
                .source
                .validate(now)
                .map_err(|_| HdfsExecutionError::Deadline)
        })
    }
    pub fn check_current(&self) -> Result<(), HdfsExecutionError> {
        self.account.current()
    }
    pub(crate) fn check_source_current(&self) -> Result<(), HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            if state.phase == Phase::Executing {
                Ok(())
            } else {
                Err(HdfsExecutionError::Authority)
            }
        })
    }
    /// Real fixed-WORK subdivision on the original registered execution.
    /// The runtime initializes its one scope before handing out Reader input;
    /// callers cannot construct another account, scope, task or total loan.
    pub fn reserve_control(
        &self,
        layout: Layout,
    ) -> Result<crate::HdfsControlLoan, HdfsExecutionError> {
        self.account.current()?;
        let scope = self
            .account
            .control_scope
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        let owner = crate::hdfs_control::ScopeOwner::upgrade(&scope)
            .ok_or(HdfsExecutionError::Authority)?;
        drop(scope);
        owner.reserve(layout)
    }
    pub(crate) fn start_driver_control(
        &self,
        layout: Layout,
    ) -> Result<crate::HdfsControlLoan, HdfsExecutionError> {
        self.account.current()?;
        let mut target = self
            .account
            .control_scope
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if target.upgrade().is_some() {
            return Err(HdfsExecutionError::Invariant);
        }
        let capacity = self.account.mode.reading()?.control_bytes;
        let minimum = crate::hdfs_control::ScopeOwner::layout()?
            .size()
            .checked_add(layout.size())
            .ok_or(HdfsExecutionError::Capacity)?;
        if capacity < minimum {
            return Err(HdfsExecutionError::Capacity);
        }
        let total = self.reserve_driver(
            Layout::from_size_align(capacity, layout.align())
                .map_err(|_| HdfsExecutionError::Capacity)?,
        )?;
        let owner = crate::hdfs_control::ScopeOwner::new(total, capacity)?;
        *target = owner.downgrade();
        // A fallible subloan refusal can destroy this scope and consume its
        // Weak identity; never retain the identity mutex across that finalizer.
        drop(target);
        owner.reserve(layout)
    }
    /// Consume the separately prepaid bootstrap VALUES/IPC share once before
    /// construction. A returned scope may service only its prior sealed escrow
    /// after producer end; it never consults current to reserve new original debt.
    pub fn bootstrap_scope(&self) -> Result<crate::HdfsBootstrapScope, HdfsExecutionError> {
        self.account.current()?;
        let (bytes, ipc) = self.account.update(|state| {
            if state.bootstrap_created || state.bootstrap_sealed || state.phase == Phase::Burned {
                return Err(HdfsExecutionError::Authority);
            }
            let bytes = state.capacity[Domain::BootstrapValues.index()];
            if let OriginalPrejobMode::KnownStructural(requirements) = self.account.mode
                && (bytes != requirements.bootstrap().live_bytes
                    || state.bootstrap_ipc_capacity != requirements.bootstrap().ipc_bytes)
            {
                return Err(HdfsExecutionError::Invariant);
            }
            let ipc = state.bootstrap_ipc_capacity;
            if bytes < crate::HdfsBootstrapScope::requested_layout()?.size() {
                return Err(HdfsExecutionError::Capacity);
            }
            let total = state
                .used
                .iter()
                .try_fold(bytes, |n, v| n.checked_add(*v))
                .ok_or(HdfsExecutionError::Capacity)?;
            state.used[Domain::BootstrapValues.index()] = bytes;
            state.bootstrap_ipc_used = ipc;
            state.bootstrap_created = true;
            state.peak = state.peak.max(total);
            Ok((bytes, ipc))
        })?;
        let original = HdfsAllocationLoan {
            account: self.account.clone(),
            domain: Domain::BootstrapValues,
            bytes,
            ipc_bytes: ipc,
        };
        crate::HdfsBootstrapScope::new(original, bytes, ipc)
    }
    fn seal_bootstrap_after_producer_end(&self) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            if !state.actual_task_joined && state.producer != ProducerPhase::RetiredUnlaunched {
                return Err(HdfsExecutionError::Invariant);
            }
            state.bootstrap_sealed = true;
            Ok(())
        })?;
        self.emit_bootstrap_retirement()
    }
    fn emit_bootstrap_retirement(&self) -> Result<(), HdfsExecutionError> {
        let ready = self.account.update(|state| {
            if !state.bootstrap_sealed
                || state.bootstrap_retired
                || state.used[Domain::BootstrapValues.index()] != 0
                || state.bootstrap_ipc_used != 0
            {
                return Ok(false);
            }
            state.bootstrap_retired = true;
            Ok(true)
        })?;
        if ready {
            let weak = {
                let links = self
                    .account
                    .retirement
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                links.weak[role_index(Role::OpenImport)].clone()
            };
            if let Some(actor) = weak.upgrade() {
                actor.bootstrap_values_retired()?;
            }
            drop(weak);
        }
        self.emit_import_control_retirement()
    }
    pub fn reserve_working(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::Values, layout)
    }
    pub fn reserve_retained(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::Values, layout)
    }
    pub(crate) fn reserve_witness(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::Witness, layout)
    }
    pub(crate) fn reserve_open_control(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::OpenControl, layout)
    }
    pub(crate) fn reserve_driver(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::Work, layout)
    }
    /// An IPC alias of an already original-funded encoded owner. No new live
    /// bytes are created; the SAME original disjoint output share owns this
    /// overlap until the actual alias/control backing has physically retired.
    pub(crate) fn reserve_output_alias_ipc(
        &self,
        bytes: usize,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve_output(Layout::new::<()>(), bytes)
    }
    /// Complete new copied transport backing, paid before its allocation.
    pub fn reserve_output_backing(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve_output(layout, layout.size())
    }
    fn reserve_output(
        &self,
        layout: Layout,
        ipc_bytes: usize,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.account.current()?;
        if ipc_bytes == 0 {
            return Err(HdfsExecutionError::Capacity);
        }
        let bytes = layout.size();
        self.account.update(|state| {
            if state.partition.is_none()
                || !matches!(
                    state.phase,
                    Phase::Executing | Phase::AwaitHostCompletion | Phase::Completed
                )
            {
                return Err(HdfsExecutionError::Authority);
            }
            let next = state.used[Domain::Values.index()]
                .checked_add(bytes)
                .filter(|n| *n <= state.capacity[Domain::Values.index()])
                .ok_or(HdfsExecutionError::Capacity)?;
            let ipc = state
                .output_ipc_used
                .checked_add(ipc_bytes)
                .filter(|n| *n <= state.output_ipc_capacity)
                .ok_or(HdfsExecutionError::Capacity)?;
            let total = state
                .used
                .iter()
                .try_fold(bytes, |n, v| n.checked_add(*v))
                .ok_or(HdfsExecutionError::Capacity)?;
            state.used[Domain::Values.index()] = next;
            state.output_ipc_used = ipc;
            state.peak = state.peak.max(total);
            Ok(())
        })?;
        Ok(HdfsAllocationLoan {
            account: self.account.clone(),
            domain: Domain::Values,
            bytes,
            ipc_bytes,
        })
    }
    pub fn reserve_range_quarantine(
        &self,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.reserve(Domain::Quarantine, layout)
    }
    fn reserve(
        &self,
        domain: Domain,
        layout: Layout,
    ) -> Result<HdfsAllocationLoan, HdfsExecutionError> {
        self.account.current()?;
        let bytes = layout.size();
        self.account.update(|state| {
            let accepted = match domain {
                // Predecode materializes only the authoritative metadata's
                // original Witness values. No accepted Job, OpenControl, work,
                // readiness or Source authority is created in this phase.
                Domain::Witness | Domain::OpenControl => {
                    (domain == Domain::Witness && state.phase == Phase::PreJob)
                        || matches!(
                            state.phase,
                            Phase::Admitted
                                | Phase::Importing
                                | Phase::Ready
                                | Phase::AwaitDescriptor
                                | Phase::Executing
                        )
                }
                Domain::BootstrapValues => false,
                Domain::Values => matches!(
                    state.phase,
                    Phase::Executing | Phase::AwaitHostCompletion | Phase::Completed
                ),
                _ => state.phase == Phase::Executing,
            };
            if !accepted {
                return Err(HdfsExecutionError::Authority);
            }
            let index = domain.index();
            let ipc = match domain {
                Domain::Work => {
                    if bytes != self.account.mode.reading()?.control_bytes {
                        return Err(HdfsExecutionError::Capacity);
                    }
                    self.account.mode.reading()?.control_ipc_bytes
                }
                Domain::Quarantine => bytes,
                _ => 0,
            };
            let ipc_next = match domain {
                Domain::Work => state
                    .work_ipc_used
                    .checked_add(ipc)
                    .filter(|next| *next <= state.work_ipc_capacity),
                Domain::Quarantine => state
                    .quarantine_ipc_used
                    .checked_add(ipc)
                    .filter(|next| *next <= state.quarantine_ipc_capacity),
                _ => Some(0),
            }
            .ok_or(HdfsExecutionError::Capacity)?;
            let next = state.used[index]
                .checked_add(bytes)
                .filter(|value| *value <= state.capacity[index])
                .ok_or(HdfsExecutionError::Capacity)?;
            let total = state
                .used
                .iter()
                .try_fold(bytes, |sum, used| sum.checked_add(*used))
                .ok_or(HdfsExecutionError::Capacity)?;
            state.used[index] = next;
            match domain {
                Domain::Work => state.work_ipc_used = ipc_next,
                Domain::Quarantine => state.quarantine_ipc_used = ipc_next,
                _ => {}
            }
            state.peak = state.peak.max(total);
            Ok(())
        })?;
        Ok(HdfsAllocationLoan {
            account: self.account.clone(),
            domain,
            bytes,
            ipc_bytes: match domain {
                Domain::Work => self.account.mode.reading()?.control_ipc_bytes,
                Domain::Quarantine => bytes,
                _ => 0,
            },
        })
    }
    pub(crate) fn admit_range(
        &self,
        request: &prisena_format_plugin_contract::reader_range::Header,
        maximum_ipc_bytes: u64,
    ) -> Result<(), HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            let grant = state.partition.ok_or(HdfsExecutionError::Authority)?;
            if state.phase != Phase::Executing || request.correlation != grant.source.correlation {
                return Err(HdfsExecutionError::Authority);
            }
            let next = state
                .ipc_assigned
                .checked_add(maximum_ipc_bytes)
                .filter(|value| *value <= grant.source.remaining_ipc_stream_bytes)
                .ok_or(HdfsExecutionError::Capacity)?;
            let admissions = state
                .range_admissions
                .checked_add(1)
                .ok_or(HdfsExecutionError::Capacity)?;
            // One separately paid Finish exchange follows the frozen reads.
            if admissions > grant.source.remaining_range_requests.saturating_add(1) {
                return Err(HdfsExecutionError::Capacity);
            }
            state.ipc_assigned = next;
            state.range_admissions = admissions;
            Ok(())
        })
    }
    pub(crate) fn record_range_ipc(
        &self,
        sent: u64,
        received: u64,
    ) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            let next_sent = state
                .ipc_sent
                .checked_add(sent)
                .ok_or(HdfsExecutionError::Invariant)?;
            let next_received = state
                .ipc_received
                .checked_add(received)
                .ok_or(HdfsExecutionError::Invariant)?;
            // Metadata copies were counted before range assignment. Their
            // separate pregrant does not consume/reset the range stream share.
            let _ = next_sent
                .checked_add(next_received)
                .ok_or(HdfsExecutionError::Invariant)?;
            state.ipc_sent = next_sent;
            state.ipc_received = next_received;
            Ok(())
        })
    }
    pub(crate) fn await_host_completion(&self) -> Result<(), HdfsExecutionError> {
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::Executing {
                return Err(HdfsExecutionError::Authority);
            }
            state.phase = Phase::AwaitHostCompletion;
            Ok(())
        })
    }
    pub(crate) fn check_host_wait(&self) -> Result<(), HdfsExecutionError> {
        if self
            .account
            .update(|state| Ok(state.phase == Phase::Completed))?
        {
            self.check_completed_current()
        } else {
            self.account.current()
        }
    }
    pub(crate) fn validate_imported_partition(
        &self,
        actual: &FormatPartitionGrant,
    ) -> Result<(), HdfsExecutionError> {
        self.account.mode.reading()?;
        self.account.bound_job()?;
        self.account.update(|state| {
            if state.partition.as_ref() != Some(actual) {
                return Err(HdfsExecutionError::Authority);
            }
            Ok(())
        })
    }
    pub(crate) fn accept_host_completion(
        &self,
        receipt: crate::reader_job::BoundHostCompletion,
    ) -> Result<(), HdfsExecutionError> {
        if !receipt.is_success_for(self) {
            return Err(HdfsExecutionError::Authority);
        }
        self.account.current()?;
        self.account.update(|state| {
            if state.phase != Phase::AwaitHostCompletion {
                return Err(HdfsExecutionError::Authority);
            }
            state.phase = Phase::Completed;
            Ok(())
        })
    }
    fn emit_alias_retirement(&self) -> Result<(), HdfsExecutionError> {
        let ready = self.account.update(|state| {
            Ok(matches!(
                state.producer,
                ProducerPhase::Joined | ProducerPhase::RetiredUnlaunched
            ) && state.used[Domain::Values.index()] == 0
                && state.used[Domain::Quarantine.index()] == 0
                && state.output_ipc_used == 0)
        })?;
        if ready {
            let weak = {
                let mut links = self
                    .account
                    .retirement
                    .lock()
                    .map_err(|_| HdfsExecutionError::Invariant)?;
                std::mem::take(&mut links.weak[role_index(Role::Format)])
            };
            if let Some(actor) = weak.upgrade() {
                actor.aliases_retired()?;
            }
            drop(weak); // Source may remain alive; it cannot pin Format control
        }
        Ok(())
    }
    pub fn usage(&self) -> HdfsExecutionUsage {
        let state = self
            .account
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        HdfsExecutionUsage {
            witness_bytes: state.used[0],
            open_control_bytes: state.used[1],
            work_bytes: state.used[2],
            values_bytes: state.used[3],
            quarantine_bytes: state.used[4],
            bootstrap_values_bytes: state.used[Domain::BootstrapValues.index()],
            bootstrap_ipc_bytes: state.bootstrap_ipc_used,
            bootstrap_sealed: state.bootstrap_sealed,
            has_accepted_job: self.account.job.get().is_some(),
            peak_bytes: state.peak,
            ipc_live_bytes: state.work_ipc_used
                + state.quarantine_ipc_used
                + state.output_ipc_used
                + state.bootstrap_ipc_used,
            metadata_received_bytes: state.metadata_received,
            ipc_sent: state.ipc_sent,
            ipc_received: state.ipc_received,
            producer_joined: state.actual_task_joined,
            work_retired: state.producer == ProducerPhase::Joined,
            never_started_retired: state.producer == ProducerPhase::RetiredUnlaunched,
            fault: state.fault,
        }
    }
    pub(crate) fn record_metadata(&self, bytes: usize) -> Result<(), HdfsExecutionError> {
        self.account.update(|state| {
            state.metadata_received = state
                .metadata_received
                .checked_add(bytes as u64)
                .ok_or(HdfsExecutionError::Invariant)?;
            Ok(())
        })
    }
}

/// Move-only original debit, retained through actual allocation destruction.
/// Allocation owners must place this after their backing and must retain/leak
/// it if physical retirement cannot be proved. Expiry never suppresses Drop.
pub struct HdfsAllocationLoan {
    account: AccountRef,
    domain: Domain,
    bytes: usize,
    ipc_bytes: usize,
}
/// No-allocation notification only for the existing SDK Session strong-alias
/// boundary. It exposes no Account, Scope, loan, Source or retirement fact.
/// The SDK drops it only AFTER the actual Arc reference decrement.
pub struct HdfsRetainedAliasDropWake(Option<Arc<tokio::sync::Notify>>);
impl Drop for HdfsRetainedAliasDropWake {
    fn drop(&mut self) {
        if let Some(changed) = self.0.take() {
            changed.notify_waiters();
        }
    }
}
/// Exact temporary controls of that one fixed SDK Drop route. Caller working
/// quotes include this before native use; it creates no financial allowance.
pub fn hdfs_session_alias_drop_working_layout() -> Result<Layout, HdfsExecutionError> {
    Layout::new::<Option<HdfsRetainedAliasDropWake>>()
        .extend(Layout::new::<
            Option<Arc<crate::reader_retirement::ReaderRetirement>>,
        >())
        .and_then(|(layout, _)| {
            layout.extend(Layout::new::<std::sync::MutexGuard<'static, RetirementLinks>>())
        })
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| HdfsExecutionError::Capacity)
}
impl HdfsAllocationLoan {
    /// Wake the SAME prior actor only; no current check, allocation, new loan
    /// or source work is allowed. Account lock leaves before an actor can Drop.
    pub fn retained_alias_drop_wake(&self) -> HdfsRetainedAliasDropWake {
        if self.domain != Domain::Values {
            return HdfsRetainedAliasDropWake(None);
        }
        let actor = {
            let Ok(links) = self.account.retirement.lock() else {
                return HdfsRetainedAliasDropWake(None);
            };
            links.weak[role_index(Role::OpenImport)]
                .upgrade()
                .or_else(|| links.weak[role_index(Role::Format)].upgrade())
                .or_else(|| links.weak[role_index(Role::SourceRoot)].upgrade())
        };
        HdfsRetainedAliasDropWake(actor.map(|actor| actor.changed_signal()))
    }

    /// Read-only identity of the already issued loan; grants no reserve or current.
    pub fn is_for_original(&self, execution: &HdfsExecutionHandle) -> bool {
        self.belongs_to_original(execution)
    }
    pub(crate) fn poison_original(&self) {
        let _ = self
            .account
            .update::<()>(|_| Err(HdfsExecutionError::Invariant));
    }
    pub(crate) fn matches_open_control(
        &self,
        execution: &HdfsExecutionHandle,
        layout: Layout,
    ) -> bool {
        self.belongs_to_original(execution)
            && self.domain == Domain::OpenControl
            && self.bytes == layout.size()
            && self.ipc_bytes == 0
    }
    pub(crate) fn belongs_to_original(&self, execution: &HdfsExecutionHandle) -> bool {
        AccountRef::ptr_eq(&self.account, &execution.account)
    }
    pub(crate) fn clear_control_identity(
        &self,
        identity: *const crate::hdfs_control::ScopeState,
    ) -> Result<(), HdfsExecutionError> {
        let weak = {
            let mut scope = self
                .account
                .control_scope
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            if scope.as_ptr() != identity {
                return Err(HdfsExecutionError::Invariant);
            }
            std::mem::take(&mut *scope)
        };
        // The one private Weak is itself a physical Arc allocation owner.
        // Free its shell before returning any original WORK construction debt.
        drop(weak);
        Ok(())
    }
    pub(crate) fn poison_account(&self) {
        let _ = self
            .account
            .update::<()>(|_| Err(HdfsExecutionError::Invariant));
    }
}
impl Drop for HdfsAllocationLoan {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.account
                .update::<()>(|_| Err(HdfsExecutionError::Invariant))
                .ok();
            return;
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if self.domain == Domain::Values {
            test_original::before_value_credit(
                self.account
                    .0
                    .as_ref()
                    .map_or(0, |account| Arc::as_ptr(account) as usize),
                self.bytes,
            );
        }
        #[cfg(test)]
        if self.domain == Domain::OpenControl {
            crate::reader_job::tests::before_original_control_credit(
                self.account
                    .0
                    .as_ref()
                    .map_or(0, |account| Arc::as_ptr(account) as usize),
                self.bytes,
            );
        }
        let _ = self.account.update(|state| {
            let next = state.used[self.domain.index()]
                .checked_sub(self.bytes)
                .ok_or(HdfsExecutionError::Invariant)?;
            let ipc_next = match self.domain {
                Domain::Work => state.work_ipc_used.checked_sub(self.ipc_bytes),
                Domain::Quarantine => state.quarantine_ipc_used.checked_sub(self.ipc_bytes),
                Domain::Values => state.output_ipc_used.checked_sub(self.ipc_bytes),
                Domain::BootstrapValues => state.bootstrap_ipc_used.checked_sub(self.ipc_bytes),
                _ => Some(0),
            }
            .ok_or(HdfsExecutionError::Invariant)?;
            state.used[self.domain.index()] = next;
            match self.domain {
                Domain::Work => state.work_ipc_used = ipc_next,
                Domain::Quarantine => state.quarantine_ipc_used = ipc_next,
                Domain::Values => state.output_ipc_used = ipc_next,
                Domain::BootstrapValues => state.bootstrap_ipc_used = ipc_next,
                _ => {}
            }
            Ok(())
        });
        let handle = HdfsExecutionHandle {
            account: self.account.clone(),
        };
        let _ = handle.emit_joined_work_retirement();
        let _ = handle.emit_alias_retirement();
        let _ = handle.emit_bootstrap_retirement();
        let _ = handle.emit_import_control_retirement();
        if self.domain == Domain::Witness {
            // A final file-witness loan can outlive the callback. The source
            // actor shares the existing Job driver's wake. End the strong
            // actor alias before notifying so it cannot delay that driver.
            let signal = self
                .account
                .retirement
                .lock()
                .ok()
                .and_then(|links| links.weak[role_index(Role::SourceRoot)].upgrade())
                .map(|actor| actor.changed_signal());
            if let Some(signal) = signal {
                signal.notify_waiters();
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(feature = "hdfs-reader-test-barriers")]
pub(crate) mod test_original;
