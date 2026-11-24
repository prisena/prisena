use std::collections::HashMap;
#[cfg(feature = "hdfs-kerberos")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use tokio::runtime::Handle;
use tokio::sync::{Notify, Semaphore};
use tokio_util::sync::CancellationToken;

#[cfg(feature = "hdfs-kerberos")]
use crate::IoContext;
use crate::budget::{OperationBudget, RangeCapacity};
use crate::{
    Backend, OperationEnvelope, OperationId, RequestScope, StorageFailure, StorageSessionHandle,
    StorageSessionKey, lock, next_id,
};

#[derive(Default)]
pub(crate) struct Sessions(Mutex<Registry>);

#[derive(Default)]
struct Registry {
    vault_locked: bool,
    #[cfg(feature = "hdfs-kerberos")]
    settings_authority_revoked: bool,
    active: HashMap<StorageSessionKey, StorageSessionHandle>,
    sessions: HashMap<StorageSessionHandle, Arc<Session>>,
    operations: HashMap<OperationId, Arc<Operation>>,
    sign_in_gates: HashMap<StorageSessionKey, Weak<Semaphore>>,
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    file_transfer_operations: HashMap<(String, String), Weak<Semaphore>>,
    #[cfg(feature = "hdfs-kerberos")]
    hdfs_authentication: HashMap<String, HashMap<String, AuthenticationDecision>>,
}

#[cfg(feature = "hdfs-kerberos")]
struct AuthenticationDecision {
    attempt: u64,
    paused: bool,
}

impl Sessions {
    pub(crate) fn get_or_create<B: Backend>(
        self: &Arc<Self>,
        runtime: &Handle,
        key: StorageSessionKey,
        make_backend: impl FnOnce() -> B,
        idle_timeout: Duration,
        vault_admission: VaultAdmission,
    ) -> Result<StorageSessionHandle, StorageFailure> {
        {
            let mut entries = lock(&self.0);
            entries.authorize_admission(vault_admission)?;
            entries.authorize_binding(&key)?;
            if let Some(handle) = entries.reusable(&key, idle_timeout, vault_admission)? {
                return Ok(handle);
            }
        }
        let backend = Box::new(make_backend());
        let mut entries = lock(&self.0);
        entries.authorize_admission(vault_admission)?;
        entries.authorize_binding(&key)?;
        if let Some(handle) = entries.reusable(&key, idle_timeout, vault_admission)? {
            return Ok(handle);
        }
        self.insert_session(
            runtime,
            entries,
            key,
            backend,
            SessionAdmission {
                phase: Phase::Active,
                vault_admission,
            },
            idle_timeout,
        )
    }

    pub(crate) fn create_check<B: Backend>(
        self: &Arc<Self>,
        runtime: &Handle,
        key: StorageSessionKey,
        backend: B,
        idle_timeout: Duration,
    ) -> Result<StorageSessionHandle, StorageFailure> {
        let entries = lock(&self.0);
        entries.authorize_admission(VaultAdmission::Required)?;
        self.insert_session(
            runtime,
            entries,
            key,
            Box::new(backend),
            SessionAdmission {
                phase: Phase::Checking,
                vault_admission: VaultAdmission::Required,
            },
            idle_timeout,
        )
    }

    fn insert_session(
        self: &Arc<Self>,
        runtime: &Handle,
        mut entries: std::sync::MutexGuard<'_, Registry>,
        key: StorageSessionKey,
        backend: Box<dyn Backend>,
        admission: SessionAdmission,
        idle_timeout: Duration,
    ) -> Result<StorageSessionHandle, StorageFailure> {
        let handle = StorageSessionHandle {
            serial: next_id()?,
            vault_admission: admission.vault_admission,
        };
        let sign_in = entries.sign_in_gate(&key);
        #[cfg(any(feature = "ftps", feature = "sftp"))]
        let file_transfer_operations = admission
            .vault_admission
            .is_file_transfer()
            .then(|| entries.file_transfer_gate(&key));
        let session = Arc::new(Session {
            key: key.clone(),
            handle,
            backend,
            sign_in,
            state: Mutex::new(SessionState {
                phase: admission.phase,
                vault_lock_drain: false,
                operations: 0,
                idle_since: Instant::now(),
            }),
            changed: Notify::new(),
            #[cfg(any(feature = "ftps", feature = "sftp"))]
            revoked: CancellationToken::new(),
            #[cfg(any(feature = "ftps", feature = "sftp"))]
            file_transfer_operations,
        });
        if admission.phase == Phase::Active {
            entries.active.insert(key, handle);
        }
        entries.sessions.insert(handle, session.clone());
        drop(entries);

        let sessions = Arc::downgrade(self);
        runtime.spawn(async move {
            loop {
                let changed = session.changed.notified();
                match session.next_idle_action(idle_timeout) {
                    IdleAction::Closed => break,
                    IdleAction::Wait => changed.await,
                    IdleAction::WaitUntil(deadline) => {
                        tokio::select! {
                            _ = changed => {}
                            _ = tokio::time::sleep_until(deadline.into()) => {
                                let Some(sessions) = sessions.upgrade() else { break };
                                if sessions.retire_idle(&session, idle_timeout) {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        });
        Ok(handle)
    }

    pub(crate) fn promote_check(
        &self,
        handle: StorageSessionHandle,
        authentication: crate::AuthenticationMethod,
        attempt: Option<u64>,
    ) -> Result<(), StorageFailure> {
        let previous = {
            let mut entries = lock(&self.0);
            entries.authorize_admission(VaultAdmission::Required)?;
            let candidate = entries
                .sessions
                .get(&handle)
                .ok_or(StorageFailure::Revoked)?
                .clone();
            {
                let mut state = lock(&candidate.state);
                if state.phase == Phase::Draining {
                    return Err(StorageFailure::CredentialUnavailable);
                }
                if state.phase != Phase::Checking || state.operations != 0 {
                    return Err(StorageFailure::Protocol);
                }
                #[cfg(feature = "hdfs-kerberos")]
                if authentication == crate::AuthenticationMethod::Kerberos {
                    entries.record_authentication(
                        &candidate.key,
                        attempt.ok_or(StorageFailure::Protocol)?,
                        false,
                    )?;
                }
                #[cfg(not(feature = "hdfs-kerberos"))]
                let _ = (authentication, attempt);
                state.phase = Phase::Active;
            }
            candidate.changed.notify_waiters();
            let previous = entries
                .active
                .insert(candidate.key.clone(), handle)
                .and_then(|handle| entries.sessions.get(&handle).cloned());
            if let Some(previous) = &previous {
                previous.set_phase(Phase::Draining);
            }
            previous
        };
        if let Some(previous) = previous {
            previous.backend.drain();
        }
        Ok(())
    }

    pub(crate) fn begin(
        self: &Arc<Self>,
        runtime: &Handle,
        handle: StorageSessionHandle,
        envelope: OperationEnvelope,
        caller_deadline: Option<Instant>,
        idle_timeout: Duration,
        checking: bool,
    ) -> Result<OperationId, StorageFailure> {
        let now = Instant::now();
        let ceiling = now + envelope.wall_time();
        let deadline = caller_deadline.map_or(ceiling, |deadline| ceiling.min(deadline));
        if deadline <= now {
            return Err(StorageFailure::Deadline);
        }

        let mut entries = lock(&self.0);
        entries.authorize_admission(handle.vault_admission)?;
        let session = entries
            .sessions
            .get(&handle)
            .ok_or(StorageFailure::Revoked)?
            .clone();
        if !checking {
            entries.authorize_binding(&session.key)?;
        }
        let id = OperationId {
            serial: next_id()?,
            deadline,
        };
        #[cfg(any(feature = "ftps", feature = "sftp"))]
        let file_transfer_slot = session
            .file_transfer_operations
            .as_ref()
            .map(|gate| {
                Arc::clone(gate)
                    .try_acquire_owned()
                    .map_err(|_| StorageFailure::Limit(crate::LimitAxis::ProcessQueue))
            })
            .transpose()?;
        session.begin(idle_timeout, checking)?;
        let operation = Arc::new(Operation {
            session,
            budget: OperationBudget::new(envelope),
            ranges: RangeCapacity::job(),
            id,
            stopped: CancellationToken::new(),
            lifecycle: Mutex::default(),
            #[cfg(feature = "hdfs")]
            hdfs: std::sync::OnceLock::new(),
            #[cfg(feature = "s3")]
            s3: std::sync::OnceLock::new(),
            #[cfg(feature = "sftp")]
            sftp: tokio::sync::Mutex::default(),
            #[cfg(feature = "ftps")]
            ftps: tokio::sync::Mutex::default(),
            #[cfg(any(feature = "ftps", feature = "sftp"))]
            _file_transfer_slot: file_transfer_slot,
            #[cfg(feature = "hdfs-kerberos")]
            registry: Arc::downgrade(self),
            #[cfg(feature = "hdfs-kerberos")]
            latest_sign_in: AtomicU64::new(0),
        });
        let stopped = operation.stopped.clone();
        entries.operations.insert(id, operation);
        drop(entries);

        let sessions = Arc::downgrade(self);
        runtime.spawn(async move {
            tokio::select! {
                _ = stopped.cancelled() => {}
                _ = tokio::time::sleep_until(deadline.into()) => {
                    if let Some(sessions) = sessions.upgrade() {
                        sessions.end(id, StorageFailure::Deadline);
                    }
                }
            }
        });
        Ok(id)
    }

    pub(crate) fn key(&self, handle: StorageSessionHandle) -> Option<StorageSessionKey> {
        lock(&self.0)
            .sessions
            .get(&handle)
            .map(|session| session.key.clone())
    }

    pub(crate) fn operation(&self, scope: RequestScope) -> Result<Arc<Operation>, StorageFailure> {
        let entries = lock(&self.0);
        let operation = entries.operations.get(&scope.operation).ok_or_else(|| {
            if Instant::now() >= scope.operation.deadline() {
                StorageFailure::Deadline
            } else {
                StorageFailure::Canceled
            }
        })?;
        if operation.session.handle != scope.session {
            return Err(StorageFailure::PermissionDenied);
        }
        if let Some(reason) = operation.stop_reason() {
            return Err(reason);
        }
        Ok(operation.clone())
    }

    pub(crate) fn end(&self, id: OperationId, reason: StorageFailure) {
        let mut entries = lock(&self.0);
        if let Some(operation) = entries.operations.remove(&id) {
            operation.stop(reason);
        }
    }

    pub(crate) fn finish(&self, id: OperationId) {
        let operation = lock(&self.0).operations.remove(&id);
        if let Some(operation) = operation {
            operation.finish();
        }
    }

    pub(crate) fn set_vault_locked(&self, locked: bool) {
        let mut entries = lock(&self.0);
        if entries.vault_locked == locked {
            return;
        }
        entries.vault_locked = locked;
        if !locked {
            return;
        }
        let draining: Vec<_> = entries
            .sessions
            .values()
            .filter(|session| session.handle.vault_admission.locked_failure().is_some())
            .cloned()
            .collect();
        for session in &draining {
            entries.remove_active(session);
            session.drain_for_vault_lock();
        }
        drop(entries);
        for session in draining {
            session.backend.drain();
        }
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn revoke_settings_authority(&self) {
        let mut entries = lock(&self.0);
        entries.settings_authority_revoked = true;
        Self::close_sessions(entries, |_| true, StorageFailure::Revoked);
    }

    pub(crate) fn drain(&self, handle: StorageSessionHandle) {
        let mut entries = lock(&self.0);
        let Some(session) = entries.sessions.get(&handle).cloned() else {
            return;
        };
        entries.remove_active(&session);
        session.set_phase(Phase::Draining);
        drop(entries);
        session.backend.drain();
    }

    pub(crate) fn drain_key(&self, key: &StorageSessionKey) {
        let session = {
            let mut entries = lock(&self.0);
            let Some(handle) = entries.active.remove(key) else {
                return;
            };
            let Some(session) = entries.sessions.get(&handle).cloned() else {
                return;
            };
            session.set_phase(Phase::Draining);
            session
        };
        session.backend.drain();
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn pause_hdfs_authentication(
        &self,
        key: &StorageSessionKey,
        attempt: u64,
        owner: Option<&IoContext>,
    ) -> bool {
        let draining = {
            let mut entries = lock(&self.0);
            if let Some(owner) = owner {
                // Operation retirement and this publication share the registry guard.
                let operation = owner.operation();
                let registered = entries
                    .operations
                    .get(&operation.id)
                    .is_some_and(|current| std::ptr::eq(current.as_ref(), operation));
                if !registered
                    || owner.checkpoint().is_err()
                    || entries.active.get(key) != Some(&operation.session.handle)
                {
                    return false;
                }
            }
            if entries.record_authentication(key, attempt, true).is_err() {
                return false;
            }
            let handles: Vec<_> = entries
                .active
                .extract_if(|candidate, _| {
                    candidate.connection_id == key.connection_id
                        && candidate.credential_binding == key.credential_binding
                })
                .map(|(_, handle)| handle)
                .collect();
            let draining: Vec<_> = handles
                .into_iter()
                .filter_map(|handle| entries.sessions.get(&handle).cloned())
                .collect();
            for session in &draining {
                session.set_phase(Phase::Draining);
            }
            draining
        };
        for session in draining {
            session.backend.drain();
        }
        true
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn forget_hdfs_authentication(&self, key: &StorageSessionKey) {
        lock(&self.0).forget_authentication(key);
    }

    pub(crate) fn close(&self, handle: StorageSessionHandle, reason: StorageFailure) {
        self.close_matching(|session| session.handle == handle, reason);
    }

    pub(crate) fn close_key(&self, key: &StorageSessionKey, reason: StorageFailure) {
        self.close_matching(|session| session.key == *key, reason);
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn revoke_connection(&self, connection: &str) {
        self.close_matching(
            |session| session.key.connection_id == connection,
            StorageFailure::Revoked,
        );
        #[cfg(feature = "hdfs-kerberos")]
        lock(&self.0).hdfs_authentication.remove(connection);
    }

    #[cfg(feature = "s3")]
    pub(crate) fn revoke_credential_binding(&self, connection: &str, binding: &str) {
        self.close_matching(
            |session| {
                session.key.connection_id == connection && session.key.credential_binding == binding
            },
            StorageFailure::Revoked,
        );
    }

    fn close_matching(&self, matches: impl Fn(&Session) -> bool, reason: StorageFailure) {
        Self::close_sessions(lock(&self.0), matches, reason);
    }

    fn close_sessions(
        mut entries: std::sync::MutexGuard<'_, Registry>,
        matches: impl Fn(&Session) -> bool,
        reason: StorageFailure,
    ) {
        let closed: Vec<_> = entries
            .sessions
            .extract_if(|_, session| matches(session))
            .map(|(_, session)| session)
            .collect();
        for session in &closed {
            entries.remove_active(session);
            session.set_phase(Phase::Closed);
        }
        entries.operations.retain(|_, operation| {
            if !matches(&operation.session) {
                return true;
            }
            operation.stop(reason.clone());
            false
        });
        drop(entries);
        for session in closed {
            session.backend.drain();
        }
    }

    fn retire_idle(&self, session: &Session, idle_timeout: Duration) -> bool {
        let mut entries = lock(&self.0);
        if !session.close_if_idle(idle_timeout) {
            return false;
        }
        entries.remove_active(session);
        entries.sessions.remove(&session.handle);
        true
    }

    pub(crate) fn shutdown(&self) {
        let entries = std::mem::take(&mut *lock(&self.0));
        for operation in entries.operations.values() {
            operation.stop(StorageFailure::Canceled);
        }
        for session in entries.sessions.values() {
            session.set_phase(Phase::Closed);
            session.backend.drain();
        }
    }
}

impl Registry {
    fn authorize_admission(&self, vault_admission: VaultAdmission) -> Result<(), StorageFailure> {
        #[cfg(feature = "hdfs-kerberos")]
        if self.settings_authority_revoked {
            return Err(StorageFailure::Revoked);
        }
        if self.vault_locked
            && let Some(failure) = vault_admission.locked_failure()
        {
            return Err(failure);
        }
        Ok(())
    }

    fn authorize_binding(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        #[cfg(feature = "hdfs-kerberos")]
        if self
            .hdfs_authentication
            .get(&key.connection_id)
            .and_then(|bindings| bindings.get(&key.credential_binding))
            .is_some_and(|decision| decision.paused)
        {
            return Err(StorageFailure::Unauthorized {
                method_mismatch: false,
            });
        }
        #[cfg(not(feature = "hdfs-kerberos"))]
        let _ = key;
        Ok(())
    }

    #[cfg(feature = "hdfs-kerberos")]
    fn record_authentication(
        &mut self,
        key: &StorageSessionKey,
        attempt: u64,
        paused: bool,
    ) -> Result<(), StorageFailure> {
        let bindings = self
            .hdfs_authentication
            .entry(key.connection_id.clone())
            .or_default();
        if let Some(current) = bindings.get(&key.credential_binding)
            && current.attempt >= attempt
        {
            return Err(if current.paused {
                StorageFailure::Unauthorized {
                    method_mismatch: false,
                }
            } else {
                StorageFailure::Revoked
            });
        }
        bindings.insert(
            key.credential_binding.clone(),
            AuthenticationDecision { attempt, paused },
        );
        Ok(())
    }

    #[cfg(feature = "hdfs-kerberos")]
    fn forget_authentication(&mut self, key: &StorageSessionKey) {
        if let Some(bindings) = self.hdfs_authentication.get_mut(&key.connection_id) {
            bindings.remove(&key.credential_binding);
            if bindings.is_empty() {
                self.hdfs_authentication.remove(&key.connection_id);
            }
        }
    }

    fn reusable(
        &mut self,
        key: &StorageSessionKey,
        idle_timeout: Duration,
        vault_admission: VaultAdmission,
    ) -> Result<Option<StorageSessionHandle>, StorageFailure> {
        let Some((handle, session)) = self
            .active
            .get(key)
            .and_then(|handle| self.sessions.get(handle).map(|session| (*handle, session)))
        else {
            return Ok(None);
        };
        if session.handle.vault_admission != vault_admission {
            return Err(StorageFailure::PermissionDenied);
        }
        if !session.close_if_idle(idle_timeout) {
            return Ok(Some(handle));
        }
        self.active.remove(key);
        self.sessions.remove(&handle);
        Ok(None)
    }

    fn sign_in_gate(&mut self, key: &StorageSessionKey) -> Arc<Semaphore> {
        self.sign_in_gates
            .retain(|_, gate| gate.strong_count() != 0);
        if let Some(gate) = self.sign_in_gates.get(key).and_then(Weak::upgrade) {
            return gate;
        }
        let gate = Arc::new(Semaphore::new(1));
        self.sign_in_gates
            .insert(key.clone(), Arc::downgrade(&gate));
        gate
    }

    #[cfg(any(feature = "ftps", feature = "sftp"))]
    fn file_transfer_gate(&mut self, key: &StorageSessionKey) -> Arc<Semaphore> {
        self.file_transfer_operations
            .retain(|_, gate| gate.strong_count() != 0);
        let binding = (key.connection_id.clone(), key.credential_binding.clone());
        if let Some(gate) = self
            .file_transfer_operations
            .get(&binding)
            .and_then(Weak::upgrade)
        {
            return gate;
        }
        let gate = Arc::new(Semaphore::new(2));
        self.file_transfer_operations
            .insert(binding, Arc::downgrade(&gate));
        gate
    }

    fn remove_active(&mut self, session: &Session) {
        if self.active.get(&session.key) == Some(&session.handle) {
            self.active.remove(&session.key);
        }
    }
}

pub(crate) struct Session {
    pub(crate) key: StorageSessionKey,
    handle: StorageSessionHandle,
    pub(crate) backend: Box<dyn Backend>,
    pub(crate) sign_in: Arc<Semaphore>,
    state: Mutex<SessionState>,
    changed: Notify,
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    pub(crate) revoked: CancellationToken,
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    file_transfer_operations: Option<Arc<Semaphore>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Active,
    Checking,
    Draining,
    Closed,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum VaultAdmission {
    Required,
    #[cfg(feature = "sftp")]
    Sftp,
    #[cfg(feature = "ftps")]
    FtpsPassword,
    #[cfg(feature = "ftps")]
    FtpsFirstContact,
}

impl VaultAdmission {
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    fn is_file_transfer(self) -> bool {
        self != Self::Required
    }

    fn locked_failure(self) -> Option<StorageFailure> {
        match self {
            Self::Required => Some(StorageFailure::CredentialUnavailable),
            #[cfg(feature = "sftp")]
            Self::Sftp => Some(StorageFailure::CredentialUnavailable),
            #[cfg(feature = "ftps")]
            Self::FtpsPassword => Some(StorageFailure::Ftps(crate::FtpsFailure::VaultLocked)),
            #[cfg(feature = "ftps")]
            Self::FtpsFirstContact => None,
        }
    }
}

struct SessionAdmission {
    phase: Phase,
    vault_admission: VaultAdmission,
}

struct SessionState {
    phase: Phase,
    vault_lock_drain: bool,
    operations: usize,
    idle_since: Instant,
}

enum IdleAction {
    Closed,
    Wait,
    WaitUntil(Instant),
}

impl Session {
    fn begin(&self, idle_timeout: Duration, checking: bool) -> Result<(), StorageFailure> {
        let mut state = lock(&self.state);
        let phase = if checking {
            Phase::Checking
        } else {
            Phase::Active
        };
        if state.phase != phase {
            return Err(self.acquisition_refusal(&state));
        }
        if state.operations == 0 && state.idle_since.elapsed() >= idle_timeout {
            return Err(StorageFailure::Revoked);
        }
        state.operations += 1;
        self.changed.notify_waiters();
        Ok(())
    }

    fn end(&self) {
        let mut state = lock(&self.state);
        state.operations -= 1;
        if state.operations == 0 {
            state.idle_since = Instant::now();
            self.changed.notify_waiters();
        }
    }

    fn set_phase(&self, phase: Phase) {
        lock(&self.state).phase = phase;
        #[cfg(any(feature = "ftps", feature = "sftp"))]
        if phase == Phase::Closed {
            self.revoked.cancel();
        }
        self.changed.notify_waiters();
    }

    fn drain_for_vault_lock(&self) {
        let mut state = lock(&self.state);
        if matches!(state.phase, Phase::Active | Phase::Checking) {
            state.phase = Phase::Draining;
            state.vault_lock_drain = true;
            self.changed.notify_waiters();
        }
    }

    fn acquisition_refusal(&self, state: &SessionState) -> StorageFailure {
        if state.phase == Phase::Draining
            && state.vault_lock_drain
            && let Some(failure) = self.handle.vault_admission.locked_failure()
        {
            return failure;
        }
        StorageFailure::CredentialUnavailable
    }

    fn next_idle_action(&self, idle_timeout: Duration) -> IdleAction {
        let state = lock(&self.state);
        match state.phase {
            Phase::Closed => IdleAction::Closed,
            _ if state.operations > 0 => IdleAction::Wait,
            Phase::Active | Phase::Checking => {
                IdleAction::WaitUntil(state.idle_since + idle_timeout)
            }
            Phase::Draining => IdleAction::WaitUntil(state.idle_since),
        }
    }

    fn close_if_idle(&self, idle_timeout: Duration) -> bool {
        let mut state = lock(&self.state);
        if state.operations > 0 {
            return false;
        }
        if matches!(state.phase, Phase::Active | Phase::Checking)
            && state.idle_since.elapsed() < idle_timeout
        {
            return false;
        }
        state.phase = Phase::Closed;
        self.changed.notify_waiters();
        true
    }

    pub(crate) fn authorize_credential_acquisition<T>(
        &self,
        admit: impl FnOnce() -> Result<T, StorageFailure>,
    ) -> Result<T, StorageFailure> {
        let state = lock(&self.state);
        if !matches!(state.phase, Phase::Active | Phase::Checking) {
            return Err(self.acquisition_refusal(&state));
        }
        admit()
    }

    pub(crate) async fn wait_until_draining(&self) -> StorageFailure {
        loop {
            let changed = self.changed.notified();
            {
                let state = lock(&self.state);
                if state.phase == Phase::Draining {
                    return self.acquisition_refusal(&state);
                }
            }
            changed.await;
        }
    }
}

pub(crate) struct Operation {
    pub(crate) session: Arc<Session>,
    pub(crate) budget: OperationBudget,
    pub(crate) ranges: RangeCapacity,
    pub(crate) id: OperationId,
    pub(crate) stopped: CancellationToken,
    lifecycle: Mutex<OperationLifecycle>,
    #[cfg(feature = "hdfs")]
    pub(crate) hdfs: std::sync::OnceLock<crate::hdfs::OperationState>,
    #[cfg(feature = "s3")]
    pub(crate) s3: std::sync::OnceLock<crate::s3::OperationState>,
    #[cfg(feature = "sftp")]
    pub(crate) sftp: tokio::sync::Mutex<crate::sftp::OperationCredentials>,
    #[cfg(feature = "ftps")]
    pub(crate) ftps: tokio::sync::Mutex<crate::ftps::OperationCredentials>,
    #[cfg(any(feature = "ftps", feature = "sftp"))]
    _file_transfer_slot: Option<tokio::sync::OwnedSemaphorePermit>,
    #[cfg(feature = "hdfs-kerberos")]
    registry: Weak<Sessions>,
    #[cfg(feature = "hdfs-kerberos")]
    latest_sign_in: AtomicU64,
}

#[derive(Default)]
struct OperationLifecycle {
    failure: Option<StorageFailure>,
    active_calls: usize,
    call_failed: bool,
    clean_finish: bool,
}

pub(crate) struct BackendCall {
    operation: Arc<Operation>,
    succeeded: bool,
}

impl BackendCall {
    pub(crate) fn succeed(&mut self) {
        self.succeeded = true;
    }
}

impl Drop for BackendCall {
    fn drop(&mut self) {
        let mut lifecycle = lock(&self.operation.lifecycle);
        lifecycle.active_calls -= 1;
        lifecycle.call_failed |= !self.succeeded;
    }
}

impl Operation {
    pub(crate) fn begin_call(self: &Arc<Self>) -> Result<BackendCall, StorageFailure> {
        let mut lifecycle = lock(&self.lifecycle);
        if let Some(reason) = &lifecycle.failure {
            return Err(reason.clone());
        }
        if Instant::now() >= self.id.deadline() {
            return Err(StorageFailure::Deadline);
        }
        lifecycle.active_calls += 1;
        Ok(BackendCall {
            operation: Arc::clone(self),
            succeeded: false,
        })
    }

    fn stop(&self, reason: StorageFailure) {
        let mut lifecycle = lock(&self.lifecycle);
        if lifecycle.failure.is_none() {
            lifecycle.failure = Some(reason);
            self.stopped.cancel();
        }
    }

    fn finish(&self) {
        let mut lifecycle = lock(&self.lifecycle);
        if lifecycle.failure.is_none() {
            lifecycle.clean_finish = lifecycle.active_calls == 0
                && !lifecycle.call_failed
                && Instant::now() < self.id.deadline();
            lifecycle.failure = Some(StorageFailure::Canceled);
            self.stopped.cancel();
        }
    }

    pub(crate) fn stop_reason(&self) -> Option<StorageFailure> {
        lock(&self.lifecycle)
            .failure
            .clone()
            .or_else(|| (Instant::now() >= self.id.deadline()).then_some(StorageFailure::Deadline))
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        #[cfg(feature = "hdfs")]
        if let Some(hdfs) = self.hdfs.get() {
            let clean = lock(&self.lifecycle).clean_finish;
            hdfs.retire(clean);
        }
        self.session.end();
    }
}

#[cfg(feature = "hdfs-kerberos")]
impl Operation {
    pub(crate) fn record_sign_in(&self, attempt: u64) {
        self.latest_sign_in.store(attempt, Ordering::Release);
    }

    pub(crate) fn latest_sign_in(&self) -> Option<u64> {
        let attempt = self.latest_sign_in.load(Ordering::Acquire);
        (attempt != 0).then_some(attempt)
    }

    pub(crate) fn pause_rejected_hdfs_authentication(&self, attempt: u64, owner: &IoContext) {
        if let Some(registry) = self.registry.upgrade() {
            registry.pause_hdfs_authentication(&self.session.key, attempt, Some(owner));
        }
    }
}
