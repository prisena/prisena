//! Lazy mounted-generation source. Construction is memory-only; the S3
//! Driver invokes this factory only inside its paid prepare lifecycle.
use super::super::driver::s3::access::AcquiredLease;
use super::*;
use std::{future::Future, pin::Pin};

pub(super) type MountFactory = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<Arc<AccessLease>, BrowserFailure>> + Send>>
        + Send
        + Sync,
>;

pub(super) type MountCheck =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), BrowserFailure>> + Send>> + Send + Sync>;

pub(super) struct MountedS3Source {
    pub binding: BindingRevision,
    pub endpoint: EndpointKind,
    pub prefix: Vec<u8>,
    pub factory: MountFactory,
    pub check: Option<MountCheck>,
    pub clock: Arc<dyn BrowserClock>,
    pub policy: Policy,
    pub ready: tokio::sync::OnceCell<AccessLeaseSource>,
}
impl LeaseSource for MountedS3Source {
    fn acquisition(&self) -> BrowserLeaseAcquisition {
        BrowserLeaseAcquisition::MountedRootGeneration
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
        if let Some(check) = &self.check {
            check().await?;
        }
        let source = self
            .ready
            .get_or_try_init(|| async {
                let lease = (self.factory)().await?;
                browsing_s3_source(lease, self.binding.clone(), self.clock.clone(), self.policy)
            })
            .await?;
        source.acquire().await
    }
}
