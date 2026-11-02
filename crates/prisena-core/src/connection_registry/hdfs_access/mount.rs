//! Native per-Mount edit fences. Scope A -> B -> A never revives A's owner.
//! This is metadata authority for an original Root, not a credential or lease.
use super::*;
use prisena_hdfs_contract::HdfsMountedRootV1;
use std::alloc::Layout;
use std::sync::OnceLock;

// The existing application-settings maximum, not a new discovery allowance.
const MOUNT_SLOTS: usize = 1024;

/// Original native action scope, captured while holding the same registry lock
/// as its configuration snapshot, before any credential-unlock await. It owns
/// metadata payment only: no credential, network operation, or Browser lease.
/// Moving it into Open Root or Root Check never re-captures the current scope.
pub struct HdfsMountedRootCapture {
    scope: HdfsMountScope,
    account: ledger::RootAccount,
    _payment: ledger::RootReservation,
}
impl HdfsMountedRootCapture {
    pub fn is_current(&self) -> bool {
        self.scope.is_current()
    }
    pub fn matches(
        &self,
        mount: &MountedRootProjection,
        connection: &ConnectionProjection,
    ) -> bool {
        self.scope.matches(
            &mount.mount_id,
            &connection.connection_id,
            &connection.connection_revision,
            &connection.credential_binding_id,
        ) && matches!(&mount.root, MountedRootScopeV1::Hdfs(root) if root.root() == self.scope.root())
    }
    pub(crate) fn scope(&self) -> &HdfsMountScope {
        &self.scope
    }
    pub(crate) fn account(&self) -> &ledger::RootAccount {
        &self.account
    }
}
struct ScopeOwner {
    namespace: u64,
    mount: String,
    connection: String,
    revision: String,
    binding: String,
    root: HdfsMountedRootV1,
    valid: AtomicBool,
    changed: Notify,
    _payment: ledger::RootReservation,
}
impl ScopeOwner {
    fn invalidate(&self) {
        if self.valid.swap(false, Ordering::AcqRel) {
            self.changed.notify_waiters();
        }
    }
}
struct ScopeTable {
    slots: Mutex<[Option<ControlArc<ScopeOwner>>; MOUNT_SLOTS]>,
    next_namespace: AtomicU64,
    failed: AtomicBool,
    _payment: ledger::PersistentReservation,
}
static SCOPES: OnceLock<ScopeTable> = OnceLock::new();
static INIT: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub(in crate::connection_registry) struct HdfsMountNamespace(Option<u64>);
impl Drop for HdfsMountNamespace {
    fn drop(&mut self) {
        let (Some(namespace), Some(table)) = (self.0, SCOPES.get()) else {
            return;
        };
        let slots = table.slots.lock().unwrap_or_else(|poison| {
            table.failed.store(true, Ordering::Release);
            poison.into_inner()
        });
        for owner in slots
            .iter()
            .flatten()
            .filter(|owner| owner.namespace == namespace)
        {
            owner.invalidate();
        }
    }
}

fn table() -> Result<&'static ScopeTable> {
    if let Some(table) = SCOPES.get() {
        return Ok(table);
    }
    let layout = Layout::from_size_align(
        std::mem::size_of::<OnceLock<ScopeTable>>()
            + std::mem::size_of::<Mutex<()>>()
            + ledger::MUTEX_BACKING_BYTES * 2,
        8,
    )
    .map_err(|_| HdfsAccessFailure::Funding)?;
    let mut payment = ledger::HdfsAggregate::global()
        .reserve_persistent_owned(layout)
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let _init = match INIT.lock() {
        Ok(guard) => guard,
        Err(_) => {
            payment.retired_after_owned_drop();
            return Err(HdfsAccessFailure::Funding);
        }
    };
    if let Some(table) = SCOPES.get() {
        payment.retired_after_owned_drop();
        return Ok(table);
    }
    let value = ScopeTable {
        slots: Mutex::new(std::array::from_fn(|_| None)),
        next_namespace: AtomicU64::new(1),
        failed: AtomicBool::new(false),
        _payment: payment,
    };
    SCOPES.set(value).map_err(|_| HdfsAccessFailure::Funding)?;
    SCOPES.get().ok_or(HdfsAccessFailure::Funding)
}
fn same_owner(left: &ControlArc<ScopeOwner>, right: &ControlArc<ScopeOwner>) -> bool {
    Arc::ptr_eq(
        left.0.as_ref().expect("live scope"),
        right.0.as_ref().expect("live scope"),
    )
}

/// Move/clone only within native code. The last external alias removes its
/// table slot synchronously; no Weak allocation or unlimited history survives.
pub struct HdfsMountScope {
    owner: Option<ControlArc<ScopeOwner>>,
    slot: usize,
}
impl Clone for HdfsMountScope {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            slot: self.slot,
        }
    }
}
impl HdfsMountScope {
    pub(crate) fn matches_root(&self, mount: &str, connection: &str, revision: &str) -> bool {
        self.is_current()
            && self.owner.as_ref().is_some_and(|owner| {
                owner.mount == mount && owner.connection == connection && owner.revision == revision
            })
    }
    pub fn is_current(&self) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| owner.valid.load(Ordering::Acquire))
            && SCOPES
                .get()
                .is_some_and(|table| !table.failed.load(Ordering::Acquire))
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.is_current()
            && other.is_current()
            && self
                .owner
                .as_ref()
                .zip(other.owner.as_ref())
                .is_some_and(|(a, b)| same_owner(a, b))
    }
    pub(crate) fn root(&self) -> &HdfsMountedRootV1 {
        &self.owner.as_ref().expect("live scope").root
    }
    pub(crate) fn matches(
        &self,
        mount: &str,
        connection: &str,
        revision: &str,
        binding: &str,
    ) -> bool {
        self.is_current()
            && self.owner.as_ref().is_some_and(|owner| {
                owner.mount == mount
                    && owner.connection == connection
                    && owner.revision == revision
                    && owner.binding == binding
            })
    }
    pub(crate) async fn changed(&self) {
        let owner = self.owner.as_ref().expect("live scope");
        loop {
            let changed = owner.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if !self.is_current() {
                return;
            }
            changed.await;
        }
    }
}
impl Drop for HdfsMountScope {
    fn drop(&mut self) {
        let Some(owner) = self.owner.take() else {
            return;
        };
        if let Some(table) = SCOPES.get() {
            let mut slots = table.slots.lock().unwrap_or_else(|poison| {
                table.failed.store(true, Ordering::Release);
                poison.into_inner()
            });
            if slots[self.slot]
                .as_ref()
                .is_some_and(|stored| same_owner(stored, &owner))
                && Arc::strong_count(owner.0.as_ref().expect("live scope")) == 2
            {
                drop(slots[self.slot].take());
            }
            // Serialize the external decrement with the last-alias check.
            // Otherwise two concurrent final Drops could both see three refs
            // and leave a registry-only slot behind after unlocking.
            drop(owner);
            return;
        }
        // ControlArc destroys the final Arc backing before ScopeOwner's owned
        // strings and original Root payment. The table itself is process-paid.
        drop(owner);
    }
}

impl ConnectionAuthority {
    pub fn capture_hdfs_mounted_root(
        &mut self,
        mount_id: &str,
        revision: &str,
    ) -> Result<HdfsMountedRootCapture> {
        let account = ledger::HdfsAggregate::global()
            .begin_root()
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let payment = account
            .reserve_owned(std::mem::size_of::<HdfsMountedRootCapture>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let scope = self.capture_hdfs_mount_scope(mount_id, revision, &account)?;
        Ok(HdfsMountedRootCapture {
            scope,
            account,
            _payment: payment,
        })
    }

    pub fn capture_hdfs_mount_scope(
        &mut self,
        mount_id: &str,
        revision: &str,
        account: &ledger::RootAccount,
    ) -> Result<HdfsMountScope> {
        let table = table()?;
        if table.failed.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Funding);
        }
        let namespace = match self.hdfs_mount_namespace.0 {
            Some(value) => value,
            None => {
                let value = table
                    .next_namespace
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                        value.checked_add(1)
                    })
                    .map_err(|_| HdfsAccessFailure::Funding)?;
                self.hdfs_mount_namespace.0 = Some(value);
                value
            }
        };
        let mount = self
            .require_mounted_root(mount_id)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        let connection = self
            .require_connection(&mount.connection_id)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        ensure_connection_revision(connection, revision)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        let MountedRootScopeV1::Hdfs(root) = &mount.root else {
            return Err(HdfsAccessFailure::UnsupportedPath);
        };
        if !matches!(&connection.access, ConnectionAccessV1::Hdfs(_)) {
            return Err(HdfsAccessFailure::UnsupportedPath);
        }
        let mut slots = table.slots.lock().map_err(|_| {
            table.failed.store(true, Ordering::Release);
            HdfsAccessFailure::Funding
        })?;
        if let Some((slot, owner)) = slots.iter().enumerate().find_map(|(slot, owner)| {
            owner
                .as_ref()
                .filter(|owner| {
                    owner.namespace == namespace
                        && owner.mount == mount_id
                        && owner.connection == connection.connection_id
                        && owner.revision == revision
                        && owner.binding == connection.credential_binding.binding_id
                        && owner.root == *root.root()
                        && owner.valid.load(Ordering::Acquire)
                })
                .map(|owner| (slot, owner.clone()))
        }) {
            return Ok(HdfsMountScope {
                owner: Some(owner),
                slot,
            });
        }
        let slot = slots
            .iter()
            .position(Option::is_none)
            .ok_or(HdfsAccessFailure::Funding)?;
        let payment = account
            .reserve_owned(
                std::mem::size_of::<ScopeOwner>()
                    + 2 * std::mem::size_of::<usize>()
                    + mount_id.len()
                    + connection.connection_id.len()
                    + revision.len()
                    + connection.credential_binding.binding_id.len()
                    + root.root().absolute_path().as_str().len(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let owner = ScopeOwner {
            namespace,
            mount: mount_id.to_owned(),
            connection: connection.connection_id.clone(),
            revision: revision.to_owned(),
            binding: connection.credential_binding.binding_id.clone(),
            root: root.root().clone(),
            valid: AtomicBool::new(true),
            changed: Notify::new(),
            _payment: payment,
        };
        let owner = ControlArc::new(owner);
        slots[slot] = Some(owner.clone());
        Ok(HdfsMountScope {
            owner: Some(owner),
            slot,
        })
    }

    /// Called synchronously under the registry mutex after each mutation. A
    /// successful presentation-only edit does not invalidate a source scope.
    pub(in crate::connection_registry) fn sync_hdfs_mount_scopes(&self, uncertain: bool) {
        let (Some(namespace), Some(table)) = (self.hdfs_mount_namespace.0, SCOPES.get()) else {
            return;
        };
        let slots = table.slots.lock().unwrap_or_else(|poison| {
            table.failed.store(true, Ordering::Release);
            poison.into_inner()
        });
        for owner in slots
            .iter()
            .flatten()
            .filter(|owner| owner.namespace == namespace)
        {
            let current = self.require_mounted_root(&owner.mount).ok().is_some_and(|mount|
                mount.connection_id == owner.connection
                && matches!(&mount.root, MountedRootScopeV1::Hdfs(root) if root.root() == &owner.root)
                && self.require_connection(&owner.connection).ok().is_some_and(|connection|
                    connection.connection_revision == owner.revision
                    && connection.credential_binding.binding_id == owner.binding
                    && matches!(&connection.access, ConnectionAccessV1::Hdfs(_))));
            if uncertain || !current {
                owner.invalidate();
            }
        }
    }
    pub(in crate::connection_registry) fn invalidate_hdfs_mount_scopes(&self) {
        self.sync_hdfs_mount_scopes(true);
    }
    pub(in crate::connection_registry) fn invalidate_hdfs_mount_revisions(
        &self,
        connection: &str,
        keep_revision: Option<&str>,
    ) {
        let (Some(namespace), Some(table)) = (self.hdfs_mount_namespace.0, SCOPES.get()) else {
            return;
        };
        let slots = table.slots.lock().unwrap_or_else(|poison| {
            table.failed.store(true, Ordering::Release);
            poison.into_inner()
        });
        for owner in slots.iter().flatten().filter(|owner| {
            owner.namespace == namespace
                && owner.connection == connection
                && keep_revision != Some(owner.revision.as_str())
        }) {
            owner.invalidate();
        }
    }
}

#[cfg(test)]
mod tests;
