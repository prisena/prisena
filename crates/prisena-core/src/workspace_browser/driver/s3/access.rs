//! Original-Binding acquisition. The Host supplies a resolver which reserves
//! with begin_reacquire_session under its short registry lock, then awaits
//! resolve outside it. No UI prompt or mutable-current-Revision lookup here.

use super::*;
use crate::connection_registry::{AccessLease, SessionAccessIntent};
use std::{future::Future, pin::Pin, sync::atomic::AtomicU64, time::SystemTime};

pub(crate) type LeaseFuture =
    Pin<Box<dyn Future<Output = Result<AccessLease, BrowserFailure>> + Send>>;
pub(crate) type ReacquireLease = Arc<dyn Fn(SessionAccessIntent) -> LeaseFuture + Send + Sync>;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn generation_id() -> Result<GenerationId, BrowserFailure> {
    NEXT_GENERATION
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |id| {
            (id < MAX_BROWSER_SEQUENCE).then_some(id + 1)
        })
        .map(GenerationId)
        .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))
}

pub(crate) struct AcquiredLease {
    pub(super) client: Arc<S3DiscoveryClient>,
    pub(super) generation: Generation,
}

pub(crate) trait LeaseSource: Send + Sync {
    fn acquisition(&self) -> BrowserLeaseAcquisition;
    fn binding(&self) -> &BindingRevision;
    fn endpoint(&self) -> EndpointKind;
    fn prefix(&self) -> &[u8];
    fn acquire(&self) -> impl Future<Output = Result<AcquiredLease, BrowserFailure>> + Send;
    fn accepts_acquisition(&self, mode: BrowserLeaseAcquisition) -> bool {
        mode == self.acquisition()
    }
    fn acquire_for(
        &self,
        mode: BrowserLeaseAcquisition,
        cost: &mut WorkCost,
    ) -> impl Future<Output = Result<AcquiredLease, BrowserFailure>> + Send {
        async move {
            let lease = self.acquire().await?;
            cost.authentications = u64::from(mode == BrowserLeaseAcquisition::FreshPerOperation);
            Ok(lease)
        }
    }
}

pub(crate) struct AccessLeaseSource {
    root: Arc<AccessLease>,
    client: Arc<S3DiscoveryClient>,
    root_generation: Generation,
    binding: BindingRevision,
    acquisition: BrowserLeaseAcquisition,
    reacquire: ReacquireLease,
    clock: Arc<dyn BrowserClock>,
    _pool_payment: Option<Box<dyn RetainedOwnership>>,
}

impl AccessLeaseSource {
    pub(crate) fn retain_pool(mut self, payment: Box<dyn RetainedOwnership>) -> Self {
        self._pool_payment = Some(payment);
        self
    }
    pub(crate) fn initial(&self) -> Result<AcquiredLease, BrowserFailure> {
        self.client
            .authorize_browser_attempt()
            .map_err(remote_failure)?;
        Ok(AcquiredLease {
            client: self.client.clone(),
            generation: self.root_generation,
        })
    }
    /// Standalone callers choose a default mode. Native browsing passes the
    /// mounted mode and selects fresh acquisition only for background work.
    pub fn new(
        root: Arc<AccessLease>,
        binding: BindingRevision,
        clock: Arc<dyn BrowserClock>,
        reacquire: ReacquireLease,
        acquisition: Option<BrowserLeaseAcquisition>,
        connect_timeout: Duration,
    ) -> Result<Self, BrowserFailure> {
        let acquisition = acquisition.unwrap_or(BrowserLeaseAcquisition::FreshPerOperation);
        if acquisition == BrowserLeaseAcquisition::NoCredential {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let material = root.remote_material();
        if binding.connection != material.connection_id
            || binding.revision != material.connection_revision
            || binding.binding != material.credential_binding_id
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let generation = freeze_generation(material.credential_expires_at, clock.now())?;
        let client = Arc::new(
            S3DiscoveryClient::for_browser(Arc::clone(&root), connect_timeout)
                .map_err(remote_failure)?,
        );
        Ok(Self {
            root,
            client,
            root_generation: generation,
            binding,
            acquisition,
            reacquire,
            clock,
            _pool_payment: None,
        })
    }
}

fn freeze_generation(expires: Option<SystemTime>, now: Tick) -> Result<Generation, BrowserFailure> {
    let expires = expires
        .map(|expiry| {
            let remaining = expiry
                .duration_since(SystemTime::now())
                .map_err(|_| failure(BrowserErrorCode::Expired))?;
            let millis = u64::try_from(remaining.as_millis())
                .map_err(|_| limited(BrowserLimitReason::Deadline))?;
            now.0
                .checked_add(millis)
                .map(Tick)
                .ok_or_else(|| limited(BrowserLimitReason::Deadline))
        })
        .transpose()?;
    Ok(Generation {
        id: generation_id()?,
        expires,
    })
}

impl LeaseSource for AccessLeaseSource {
    fn accepts_acquisition(&self, mode: BrowserLeaseAcquisition) -> bool {
        matches!(
            mode,
            BrowserLeaseAcquisition::MountedRootGeneration
                | BrowserLeaseAcquisition::FreshPerOperation
        )
    }
    fn acquisition(&self) -> BrowserLeaseAcquisition {
        self.acquisition
    }
    fn binding(&self) -> &BindingRevision {
        &self.binding
    }
    fn endpoint(&self) -> EndpointKind {
        match self.client.bucket_kind() {
            crate::remote_discovery::S3BucketKind::AwsGeneral => EndpointKind::S3GeneralBucket,
            crate::remote_discovery::S3BucketKind::AwsDirectory => EndpointKind::S3DirectoryBucket,
            crate::remote_discovery::S3BucketKind::Compatible => EndpointKind::S3Compatible,
        }
    }
    fn prefix(&self) -> &[u8] {
        self.client.prefix().as_bytes()
    }

    async fn acquire(&self) -> Result<AcquiredLease, BrowserFailure> {
        self.acquire_for(self.acquisition, &mut WorkCost::default())
            .await
    }
    async fn acquire_for(
        &self,
        mode: BrowserLeaseAcquisition,
        cost: &mut WorkCost,
    ) -> Result<AcquiredLease, BrowserFailure> {
        if mode == BrowserLeaseAcquisition::MountedRootGeneration {
            self.client
                .authorize_browser_attempt()
                .map_err(remote_failure)?;
            return Ok(AcquiredLease {
                client: Arc::clone(&self.client),
                generation: self.root_generation,
            });
        }
        let lease = (self.reacquire)(self.root.session_reacquire_intent()).await?;
        cost.authentications = 1;
        let original = self.root.remote_material();
        let fresh = lease.remote_material();
        if original.connection_id != fresh.connection_id
            || original.connection_revision != fresh.connection_revision
            || original.credential_binding_id != fresh.credential_binding_id
            || original.mount_id != fresh.mount_id
            || original.bucket != fresh.bucket
            || original.prefix != fresh.prefix
            || original.endpoint != fresh.endpoint
            || original.addressing != fresh.addressing
            || original.transport != fresh.transport
            || original.region_binding != fresh.region_binding
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let generation = freeze_generation(fresh.credential_expires_at, self.clock.now())?;
        let client = Arc::new(
            self.client
                .with_access_lease(Arc::new(lease))
                .map_err(remote_failure)?,
        );
        Ok(AcquiredLease { client, generation })
    }
}

pub(super) fn remote_failure(
    error: crate::remote_discovery::RemoteDiscoveryError,
) -> BrowserFailure {
    use crate::remote_discovery::RemoteDiscoveryErrorCode as R;
    failure(match error.code() {
        R::CredentialUnavailable => BrowserErrorCode::CredentialUnavailable,
        R::Revoked => BrowserErrorCode::Revoked,
        R::Expired => BrowserErrorCode::Expired,
        R::EndpointUnavailable | R::OperationExpired => BrowserErrorCode::EndpointUnavailable,
        R::Unauthorized => BrowserErrorCode::Unauthorized,
        R::NotFound => BrowserErrorCode::NotFound,
        R::Throttled => BrowserErrorCode::Throttled,
        R::ProtocolViolation => BrowserErrorCode::Protocol,
        R::ResponseTooLarge => BrowserErrorCode::Limit,
        R::InvalidRequest | R::Unsupported => BrowserErrorCode::UnsupportedPath,
    })
}
