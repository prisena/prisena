//! Lazy fresh-operation source. Construction is memory-only; the S3
//! Driver invokes this factory only inside its paid prepare lifecycle.
use super::super::driver::s3::access::AcquiredLease;
use super::*;
use std::{future::Future, pin::Pin};

impl ApplicationBrowser {
    pub fn credentials_locked(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let requires_vault = state
            .mounted_lease
            .as_ref()
            .is_some_and(|lease| lease.session_reacquire_intent().uses_vault_credentials());
        if requires_vault && let Some(Engine::S3(browser)) = &mut state.engine {
            browser.credentials_locked();
        }
        // HDFS always acquires from its original vault-owned keytab Binding.
        // Lock pauses future calibration, never an already issued operation.
        if let Some(Engine::Hdfs(browser)) = &mut state.engine {
            browser.credentials_locked();
        }
        self.wake.notify_one();
    }
    pub fn credentials_available(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        match &mut state.engine {
            Some(Engine::S3(browser)) => browser.credentials_available(),
            // SFTP acquires per operation: unlock resumes its paused work.
            Some(Engine::Sftp(browser)) => browser.credentials_available(),
            #[cfg(test)]
            Some(Engine::SftpScripted(browser)) => browser.credentials_available(),
            // So does FTPS (WP11b).
            Some(Engine::Ftps(browser)) => browser.credentials_available(),
            // HD-7: unlock is only a hint; native Binding/budget acquisition
            // still decides. It cannot clear an authentication/revocation pause.
            Some(Engine::Hdfs(browser)) => browser.credentials_available(),
            _ => {}
        }
        self.wake.notify_one();
    }
}

pub(super) type MountFactory = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<Arc<AccessLease>, MountFailure>> + Send>>
        + Send
        + Sync,
>;
pub(super) struct MountFailure {
    pub failure: BrowserFailure,
    pub acquired: bool,
}
impl From<BrowserFailure> for MountFailure {
    fn from(failure: BrowserFailure) -> Self {
        Self {
            failure,
            acquired: false,
        }
    }
}
impl MountFailure {
    pub fn acquired(failure: BrowserFailure) -> Self {
        Self {
            failure,
            acquired: true,
        }
    }
}

pub(super) type MountCheck =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), BrowserFailure>> + Send>> + Send + Sync>;

pub(super) type PoolReserve =
    Arc<dyn Fn() -> Result<Box<dyn RetainedOwnership>, BrowserFailure> + Send + Sync>;

pub(super) struct MountedS3Source {
    pub binding: BindingRevision,
    pub endpoint: EndpointKind,
    pub prefix: Vec<u8>,
    pub factory: MountFactory,
    pub check: Option<MountCheck>,
    pub reacquire: Option<super::super::driver::s3::access::ReacquireLease>,
    pub initial_is_fresh: bool,
    pub pool_reserve: PoolReserve,
    pub clock: Arc<dyn BrowserClock>,
    pub policy: Policy,
    pub ready: tokio::sync::OnceCell<AccessLeaseSource>,
}
impl LeaseSource for MountedS3Source {
    fn acquisition(&self) -> BrowserLeaseAcquisition {
        BrowserLeaseAcquisition::MountedRootGeneration
    }
    fn accepts_acquisition(&self, mode: BrowserLeaseAcquisition) -> bool {
        mode == BrowserLeaseAcquisition::MountedRootGeneration
            || (mode == BrowserLeaseAcquisition::FreshPerOperation && self.reacquire.is_some())
    }
    fn binding(&self) -> &BindingRevision {
        &self.binding
    }
    fn endpoint(&self) -> EndpointKind {
        self.endpoint
    }
    fn prefix(&self) -> &[u8] {
        &self.prefix
    }
    async fn acquire(&self) -> Result<AcquiredLease, BrowserFailure> {
        self.acquire_for(self.acquisition(), &mut WorkCost::default())
            .await
    }
    async fn acquire_for(
        &self,
        mode: BrowserLeaseAcquisition,
        cost: &mut WorkCost,
    ) -> Result<AcquiredLease, BrowserFailure> {
        if let Some(check) = &self.check {
            check().await?;
        }
        let mut initial = None;
        let source = self
            .ready
            .get_or_try_init(|| async {
                // Retain the idle HTTP pool's Root reservation separately
                // from memory-only checkpoints and finite-operation permits.
                let pool = (self.pool_reserve)()?;
                let lease = (self.factory)().await.map_err(|error| {
                    cost.authentications = u64::from(error.acquired);
                    error.failure
                })?;
                if self.initial_is_fresh {
                    cost.authentications = 1;
                }
                let source = AccessLeaseSource::new(
                    lease,
                    self.binding.clone(),
                    self.clock.clone(),
                    self.reacquire.clone().unwrap_or_else(|| {
                        Arc::new(|_| {
                            Box::pin(async {
                                Err(failure(BrowserErrorCode::CredentialUnavailable))
                            })
                        })
                    }),
                    Some(self.acquisition()),
                    self.policy.slice.connect,
                )?
                .retain_pool(pool);
                if self.initial_is_fresh {
                    initial = Some(source.initial()?);
                }
                Ok::<_, BrowserFailure>(source)
            })
            .await?;
        if let Some(initial) = initial {
            Ok(initial)
        } else {
            source.acquire_for(mode, cost).await
        }
    }
}
