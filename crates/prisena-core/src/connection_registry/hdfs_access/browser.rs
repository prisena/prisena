//! HD-6 native registry seam. A scheduling snapshot is not acquisition authority.
//! Every async admission returns to the registry's current Revision/Binding and
//! Mount before an operation can reach the vault. No value is a WebView DTO.
use super::*;
use prisena_hdfs_contract::HdfsMountedRootV1;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

/// A read-only view of the original Binding's process budget. It can reserve a
/// preparation slot, but cannot read credentials or construct an operation.
pub struct HdfsDiscoveryBudget {
    connection: String,
    revision: String,
    binding: String,
    gate: Arc<RevocationGate>,
    _payment: ledger::RootReservation,
}
impl HdfsDiscoveryBudget {
    pub(crate) fn matches(&self, connection: &str, revision: &str, binding: &str) -> bool {
        self.connection == connection && self.revision == revision && self.binding == binding
    }
    fn live(&self) -> Result<()> {
        if self.gate.revoked.load(Ordering::Acquire) {
            Err(HdfsAccessFailure::Revoked)
        } else {
            Ok(())
        }
    }
    pub(crate) fn snapshot(&self, kind: HdfsAcquisitionKind) -> Result<HdfsKdcBudgetSnapshot> {
        self.live()?;
        budget::snapshot_binding(&self.binding, kind)
    }
    pub(crate) fn reserve(
        &self,
        kind: HdfsAcquisitionKind,
        deadline: Instant,
    ) -> Result<HdfsAcquisitionAdmission> {
        self.live()?;
        budget::reserve_preparation(&self.binding, kind, deadline)
    }
}

impl ConnectionAuthority {
    /// Called under the registry lock, with the Root's existing account. No
    /// vault read or network action occurs. Edits do not make this an authority
    /// for an old Revision: begin_native below checks the current registry again.
    pub fn hdfs_discovery_budget(
        &mut self,
        connection: &str,
        revision: &str,
        binding: &str,
        account: &ledger::RootAccount,
    ) -> Result<HdfsDiscoveryBudget> {
        self.validate_hdfs_discovery_configuration(connection, revision, binding)?;
        self.hdfs_kdc_budget(connection, revision, HdfsAcquisitionKind::ForegroundDirect)?;
        let payment = account
            .reserve_owned(
                std::mem::size_of::<HdfsDiscoveryBudget>()
                    + 2 * std::mem::size_of::<usize>()
                    + connection.len()
                    + revision.len()
                    + binding.len(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(HdfsDiscoveryBudget {
            connection: connection.to_owned(),
            revision: revision.to_owned(),
            binding: binding.to_owned(),
            gate: self.revision_gate_for(connection, revision, binding),
            _payment: payment,
        })
    }
}

/// Root/Window identity fence supplied by the native Browser, paid before the
/// closure and its captured owned strings are constructed. Both allocations
/// retire before the original Root payment (ControlArc has no escaping Weak).
pub(crate) struct HdfsCurrentRoot {
    check: Box<dyn Fn() -> Result<()> + Send + Sync>,
    _payment: ledger::RootReservation,
}
impl HdfsCurrentRoot {
    pub(crate) fn new<F>(
        account: &ledger::RootAccount,
        copied_bytes: usize,
        make: impl FnOnce() -> F,
    ) -> Result<ControlArc<Self>>
    where
        F: Fn() -> Result<()> + Send + Sync + 'static,
    {
        let payment = account
            .reserve_owned(
                std::mem::size_of::<Self>()
                    + std::mem::size_of::<F>()
                    + 2 * std::mem::size_of::<usize>()
                    + copied_bytes,
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(ControlArc::new(Self {
            check: Box::new(make()),
            _payment: payment,
        }))
    }
    pub(crate) fn check(&self) -> Result<()> {
        (self.check)()
    }
}

/// An owned request to reserve one native operation after awaiting the registry.
/// The only constructor is crate-private. The shell may await its mutex and
/// call begin_native; it cannot substitute identity, account, kind or admission.
pub struct HdfsDiscoveryRequest {
    connection: String,
    revision: String,
    binding: String,
    kind: HdfsAcquisitionKind,
    account: ledger::OperationAccount,
    admission: Option<HdfsAcquisitionAdmission>,
    mount: Option<(String, HdfsMountedRootV1)>,
    mount_scope: Option<HdfsMountScope>,
    current_root: Option<ControlArc<HdfsCurrentRoot>>,
    _payment: ledger::Permit,
    mount_payment: Option<ledger::Permit>,
}
impl HdfsDiscoveryRequest {
    pub(crate) fn new(
        connection: &str,
        revision: &str,
        binding: &str,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<Self> {
        let payment = account
            .reserve_owned(
                std::mem::size_of::<Self>() + connection.len() + revision.len() + binding.len(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            connection: connection.to_owned(),
            revision: revision.to_owned(),
            binding: binding.to_owned(),
            kind,
            account,
            admission,
            mount: None,
            mount_scope: None,
            current_root: None,
            _payment: payment,
            mount_payment: None,
        })
    }
    pub(crate) fn with_mount(
        mut self,
        mount: &str,
        root: &HdfsMountedRootV1,
        current: Option<ControlArc<HdfsCurrentRoot>>,
        scope: HdfsMountScope,
    ) -> Result<Self> {
        self.mount_payment = Some(
            self.account
                .reserve_owned(mount.len() + root.absolute_path().as_str().len())
                .map_err(|_| HdfsAccessFailure::Funding)?,
        );
        self.mount = Some((mount.to_owned(), root.clone()));
        self.mount_scope = Some(scope);
        self.current_root = current;
        Ok(self)
    }
    /// Must be called while holding the application's registry mutex. A stale
    /// budget snapshot or an old retained Session gate never permits new IO.
    pub fn begin_native(
        mut self,
        authority: &mut ConnectionAuthority,
    ) -> Result<HdfsCheckOperation> {
        if Instant::now() >= self.account.deadline() {
            return Err(HdfsAccessFailure::Deadline);
        }
        if let Some(current) = &self.current_root {
            current.check()?;
        }
        if let Some((id, expected)) = &self.mount {
            if self.mount_scope.as_ref().is_none_or(|scope| {
                !scope.matches(id, &self.connection, &self.revision, &self.binding)
                    || scope.root() != expected
            }) {
                return Err(HdfsAccessFailure::Authority);
            }
            let mount = authority
                .require_mounted_root(id)
                .map_err(|_| HdfsAccessFailure::Authority)?;
            if mount.connection_id != self.connection
                || !matches!(&mount.root, MountedRootScopeV1::Hdfs(root) if root.root() == expected)
            {
                return Err(HdfsAccessFailure::Authority);
            }
        }
        let operation = authority.begin_hdfs_discovery(
            &self.connection,
            &self.revision,
            &self.binding,
            self.kind,
            self.account.clone(),
            self.admission.take(),
        )?;
        if let Some(scope) = self.mount_scope.take() {
            operation
                .control
                .mount_scope
                .set(scope)
                .map_err(|_| HdfsAccessFailure::Authority)?;
        }
        Ok(operation)
    }
    /// Quote the actual native future before boxing it. Waiting for the registry
    /// performs no IO; cancellation may drop this wait before operation launch.
    pub fn prepare<F>(self, make: impl FnOnce(Self) -> F) -> Result<HdfsDiscoveryBegin>
    where
        F: Future<Output = Result<HdfsCheckOperation>> + Send + 'static,
    {
        let account = self.account.clone();
        HdfsDiscoveryBegin::new(make(self), &account)
    }
}

/// The future backing is destroyed before its original account payment.
pub struct HdfsDiscoveryBegin {
    future: Pin<Box<dyn Future<Output = Result<HdfsCheckOperation>> + Send>>,
    _payment: ledger::Permit,
}
impl HdfsDiscoveryBegin {
    pub(crate) fn new<F>(future: F, account: &ledger::OperationAccount) -> Result<Self>
    where
        F: Future<Output = Result<HdfsCheckOperation>> + Send + 'static,
    {
        let payment = account
            .reserve_owned(std::mem::size_of::<F>() + std::mem::size_of::<Self>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            future: Box::pin(future),
            _payment: payment,
        })
    }
}
impl Future for HdfsDiscoveryBegin {
    type Output = Result<HdfsCheckOperation>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.future.as_mut().poll(cx)
    }
}

#[cfg(test)]
mod tests;
