//! HD-5: the shared vault/NN-only acquisition and one production command loop.
use super::*;
use crate::workspace_browser::driver::hdfs::runtime::{
    Command, DiscoveryLimits, DiscoveryProtocol, Exchange, NativeProtocol, Reply,
};
use crate::workspace_browser::driver::hdfs::{ListInput, leaf_pages::LeafListing};
use krb5::checked::CheckedServiceCredential;
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsMountedRootV1};
use prisena_hdfs_nn::{DiscoveryScope, NameNodeBinding, NnClient, ScopeId};

async fn nn_wait<T>(
    control: &AuthorityControl,
    future: impl std::future::Future<Output = prisena_hdfs_nn::Result<T>>,
) -> prisena_hdfs_nn::Result<T> {
    tokio::select! {
        biased;
        _ = control.changed() => Err(control.checkpoint().err().unwrap_or(NnFailure::Canceled)),
        result = future => result,
    }
}
impl ConnectionAuthority {
    pub(crate) fn begin_hdfs_discovery(
        &mut self,
        connection: &str,
        revision: &str,
        binding: &str,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        admission: Option<HdfsAcquisitionAdmission>,
    ) -> Result<HdfsCheckOperation> {
        if kind == HdfsAcquisitionKind::ConnectionCheck {
            return Err(HdfsAccessFailure::Authority);
        }
        if let Some(refusal) = self.hdfs_kdc_budget(connection, revision, kind)?.refusal
            && refusal != HdfsKdcRefusal::RateLimited
        {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        let mut operation = self.reserve_hdfs_operation(connection, revision, kind, account)?;
        if operation.identity.credential_binding_id != binding {
            return Err(HdfsAccessFailure::Authority);
        }
        operation.acquisition_admission = admission;
        if let Some(admission) = &mut operation.acquisition_admission {
            admission.renew_for_operation(operation.control.deadline)?;
        }
        Ok(operation)
    }
}

/// One formula for the real NN and the in-process transport double.
fn nn_allowance(
    limits: &DiscoveryLimits,
    assigned: ledger::AssignedSnapshot,
) -> Result<prisena_hdfs_nn::ConnectionAllowance> {
    let max_calls = limits.calls.min(ledger::NN_CALL_CEILING).min(
        limits
            .attempts
            .saturating_sub(assigned.physical_attempts)
            .saturating_sub(1),
    );
    if max_calls == 0 {
        return Err(HdfsAccessFailure::DiscoveryLimit(
            HdfsDiscoveryLimit::Requests,
        ));
    }
    let stream = limits
        .stream_bytes
        .saturating_sub(assigned.kdc_stream_bytes)
        .min(ledger::NN_STREAM_CEILING);
    if stream == 0 {
        return Err(HdfsAccessFailure::DiscoveryLimit(HdfsDiscoveryLimit::Bytes));
    }
    Ok(prisena_hdfs_nn::ConnectionAllowance {
        max_calls,
        max_stream_bytes: stream,
        max_admitted_logical_bytes: 64 * 1024 * 1024,
    })
}
fn credential_expiry(
    control: &AuthorityControl,
    credential: &CheckedServiceCredential,
) -> Result<Instant> {
    let base = Instant::now();
    let now = control.check()?;
    let lifetime = credential
        .endtime()
        .checked_sub(now.seconds())
        .and_then(|n| u64::try_from(n).ok())
        .and_then(|n| {
            Duration::from_secs(n).checked_sub(Duration::from_micros(u64::from(now.microseconds())))
        })
        .ok_or(HdfsAccessFailure::NameNode(NnFailure::Expired))?;
    base.checked_add(lifetime).ok_or(HdfsAccessFailure::Clock)
}

trait Session<P: DiscoveryProtocol>: Send + Sized {
    fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> impl std::future::Future<Output = prisena_hdfs_nn::Result<P::Directory>> + Send;
    fn list_first(
        &mut self,
        directory: P::Directory,
    ) -> impl std::future::Future<Output = prisena_hdfs_nn::Result<P::Listing>> + Send;
    fn continue_listing(
        &mut self,
        cursor: P::Cursor,
    ) -> impl std::future::Future<Output = prisena_hdfs_nn::Result<P::Listing>> + Send;
    fn close(self);
}
enum Factory<'a> {
    Native(std::marker::PhantomData<&'a ()>),
    #[cfg(test)]
    Test(&'a TestBackend),
}
struct NativeSession<'a> {
    client: NnClient<'a, AuthorityControl, ledger::NnFunding>,
    funding: &'a ledger::NnFunding,
}
// Inline in the already measured actor future; boxing would require another
// allocation. The smaller transport variant exists only in unit tests.
#[cfg_attr(test, allow(clippy::large_enum_variant))]
enum ConnectedSession<'a> {
    Native(NativeSession<'a>),
    #[cfg(test)]
    Test(TestSession<'a>),
}
impl Factory<'_> {
    async fn connect<'a>(
        &'a self,
        binding: NameNodeBinding<'a>,
        scope: DiscoveryScope<'a>,
        credential: &CheckedServiceCredential,
        control: &'a AuthorityControl,
        funding: &'a ledger::NnFunding,
        limits: prisena_hdfs_nn::Limits,
    ) -> prisena_hdfs_nn::Result<ConnectedSession<'a>> {
        match self {
            Self::Native(_) => Ok(ConnectedSession::Native(NativeSession {
                client: NnClient::connect(
                    binding,
                    Some(scope),
                    credential,
                    control,
                    funding,
                    limits,
                )
                .await?,
                funding,
            })),
            #[cfg(test)]
            Self::Test(backend) => {
                TestSession::connect(backend, credential, funding, scope, limits)
                    .await
                    .map(ConnectedSession::Test)
            }
        }
    }
}
impl Session<NativeProtocol> for ConnectedSession<'_> {
    async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> prisena_hdfs_nn::Result<prisena_hdfs_nn::Directory<ledger::Permit>> {
        match self {
            Self::Native(c) => c.open_directory(path).await,
            #[cfg(test)]
            Self::Test(c) => c.open_directory(path).await,
        }
    }
    async fn list_first(
        &mut self,
        directory: prisena_hdfs_nn::Directory<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        match self {
            Self::Native(c) => c.list_first(directory).await,
            #[cfg(test)]
            Self::Test(c) => c.list_first(directory).await,
        }
    }
    async fn continue_listing(
        &mut self,
        cursor: prisena_hdfs_nn::ServerCursor<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        match self {
            Self::Native(c) => c.continue_listing(cursor).await,
            #[cfg(test)]
            Self::Test(c) => c.continue_listing(cursor).await,
        }
    }
    fn close(self) {
        match self {
            Self::Native(c) => c.close(),
            #[cfg(test)]
            Self::Test(c) => c.close(),
        }
    }
}
impl Session<NativeProtocol> for NativeSession<'_> {
    async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> prisena_hdfs_nn::Result<prisena_hdfs_nn::Directory<ledger::Permit>> {
        self.client.open_directory(path).await
    }
    async fn list_first(
        &mut self,
        directory: prisena_hdfs_nn::Directory<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        LeafListing::from_batch(self.client.list_first(directory).await?, self.funding)
    }
    async fn continue_listing(
        &mut self,
        cursor: prisena_hdfs_nn::ServerCursor<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        LeafListing::from_batch(self.client.continue_listing(cursor).await?, self.funding)
    }
    fn close(self) {
        let _ = self.client.close();
        self.funding.connection_closed();
    }
}

/// Real production loop, also exercised with an in-process protocol double.
/// It alone owns attempt deadlines, reply publication, terminal retention and
/// close ordering; the double supplies only RPC responses, never this policy.
async fn command_loop<P: DiscoveryProtocol, S: Session<P>>(
    mut client: S,
    control: &AuthorityControl,
    exchange: &Exchange<P>,
    expires: Instant,
) -> Result<()> {
    control.set_nn_deadline(control.deadline.min(expires))?;
    exchange.publish(Reply::Ready(Ok(expires)))?;
    let mut published_failure = false;
    let result = async {
        loop {
            let command = tokio::select! {
                biased;
                _ = control.changed() => return Err(control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
                command = exchange.command() => command,
            };
            let Some(command) = command else { break };
            let reply = match command {
                Command::Open { path, deadline, _path_payment } => {
                    control.set_nn_deadline(deadline)?;
                    Reply::Opened(nn_wait(control, client.open_directory(&path)).await)
                },
                Command::List { input, deadline } => {
                    control.set_nn_deadline(deadline)?;
                    Reply::Listed(match input {
                        ListInput::First(directory) => nn_wait(control, client.list_first(directory)).await,
                        ListInput::Continue(cursor) => nn_wait(control, client.continue_listing(cursor)).await,
                    })
                },
            };
            let failure = reply.failure();
            if failure.is_none() { control.set_nn_deadline(control.deadline.min(expires))?; }
            exchange.publish(reply)?;
            if let Some(error) = failure {
                exchange.terminal(Err(error)); published_failure = true; break;
            }
        }
        Ok(())
    }.await;
    client.close();
    if published_failure {
        // Projection still needs original funding. NN has already closed and
        // released its channel; finish or the original wall ends this wait.
        control.changed().await;
    }
    result
}

impl HdfsCheckOperation {
    pub(crate) async fn serve_discovery(
        &mut self,
        root: &HdfsMountedRootV1,
        mut scope: ScopeId,
        limits: DiscoveryLimits,
        channel: Arc<ledger::NnChannelReservation>,
        exchange: &Exchange,
    ) -> Result<()> {
        scope.authorization_nonce = self.identity.generation;
        let control = self.control.clone();
        let account = self.account.clone();
        // Separate selected quote for this simultaneously live immutable copy.
        let _config_payment = account
            .reserve_kerberos_owned(256 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let config = self.config.clone();
        #[cfg(test)]
        if let Some(backend) = self.discovery_backend.clone() {
            return self
                .serve_with(
                    &config,
                    &control,
                    root,
                    scope,
                    limits,
                    channel,
                    exchange,
                    &backend.io,
                    &Factory::Test(&backend),
                )
                .await;
        }
        let _io_payment = account
            .reserve_kerberos_owned(std::mem::size_of::<kdc::KdcIo<'_>>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let mut io = kdc::KdcIo::new(config.config(), &control, &account)?;
        io.limit_discovery(limits.stream_bytes, limits.attempts.saturating_sub(1));
        let result = self
            .serve_with(
                &config,
                &control,
                root,
                scope,
                limits,
                channel,
                exchange,
                &io,
                &Factory::Native(std::marker::PhantomData),
            )
            .await;
        if matches!(
            result,
            Err(HdfsAccessFailure::Authentication(AuthFailure::Provider(
                krb5::host::HostFailure::Budget
            )))
        ) && let Some(reason) = io.discovery_limit()
        {
            return Err(HdfsAccessFailure::DiscoveryLimit(reason));
        }
        result
    }
    #[allow(clippy::too_many_arguments)]
    async fn serve_with<I: dispatch::TrackedIo>(
        &mut self,
        config: &HdfsConnectionSettingsV1,
        control: &AuthorityControl,
        root: &HdfsMountedRootV1,
        scope: ScopeId,
        limits: DiscoveryLimits,
        channel: Arc<ledger::NnChannelReservation>,
        exchange: &Exchange,
        io: &I,
        factory: &Factory<'_>,
    ) -> Result<()> {
        let services = self.acquire_services(config, io).await?;
        let allowance = nn_allowance(&limits, self.account.snapshot().assigned)?;
        let funding = self
            .account
            .begin_nn_reserved(allowance, channel)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let credential = services.credential(0).ok_or(HdfsAccessFailure::Authority)?;
        let expires = credential_expiry(control, credential)?;
        control.set_nn_deadline(
            Instant::now()
                .checked_add(limits.connect)
                .ok_or(HdfsAccessFailure::Clock)?
                .min(control.deadline),
        )?;
        let client = nn_wait(
            control,
            factory.connect(
                NameNodeBinding {
                    config: config.config(),
                    numeric: self.numeric_nn,
                },
                DiscoveryScope {
                    id: scope,
                    mounted_root: root,
                },
                credential,
                control,
                &funding,
                prisena_hdfs_nn::Limits {
                    deadline: control.deadline.min(expires),
                    connection: allowance,
                    traversal_entries: prisena_hdfs_nn::TraversalEntryCeilings {
                        max_inspected_entries: 10_000,
                        max_directory_entries: limits.entries.min(5_000),
                    },
                },
            ),
        )
        .await
        .map_err(HdfsAccessFailure::NameNode)?;
        drop(services);
        command_loop(client, control, exchange, expires).await
    }
    pub(crate) async fn drain_discovery(&mut self) -> Result<()> {
        // Pre-vault synchronization is not an uncertain dispatched KDC result.
        // Release it before waiting for a late native vault producer.
        self.acquisition_admission = None;
        #[cfg(test)]
        if let Some(backend) = self.discovery_backend.take()
            && backend.retire_hold.load(Ordering::Acquire)
        {
            backend.reached.store(5, Ordering::Release);
            backend.retire_gate.wait().await;
        }
        let report = supervisor::caught(self.drain()).await?;
        if !report.vault_owner_retired {
            if let Some(watch) = self.vault_retired.clone() {
                std::future::poll_fn(move |cx| watch.poll_retired(cx)).await;
            }
            supervisor::caught(self.drain()).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) struct TestBackend {
    pub io: super::tests::peer::Peer,
    pub gate: super::tests::Gate,
    pub stage: usize,
    pub reached: AtomicUsize,
    pub calls: AtomicUsize,
    pub failure: NnFailure,
    pub retire_hold: AtomicBool,
    pub retire_gate: super::tests::Gate,
    pub listing: Option<Arc<TestListingScript>>,
}
#[cfg(test)]
pub(super) struct TestListingScript {
    pub directory: std::result::Result<Vec<u8>, NnFailure>,
    pub batches: Vec<std::result::Result<Vec<u8>, NnFailure>>,
    pub open_calls: AtomicUsize,
    pub list_calls: AtomicUsize,
    // Actual typed First calls carry no ServerCursor/startAfter marker. Record
    // the first name decoded by the leaf for the application retry regression.
    pub first_pages: Mutex<Vec<Option<String>>>,
}
#[cfg(test)]
struct TestSession<'a> {
    backend: &'a TestBackend,
    funding: &'a ledger::NnFunding,
    connection: ledger::Permit,
    scope: DiscoveryScope<'a>,
    limits: prisena_hdfs_nn::Limits,
    listing_ordinal: usize,
}
#[cfg(test)]
impl<'a> TestSession<'a> {
    async fn connect(
        backend: &'a TestBackend,
        credential: &CheckedServiceCredential,
        funding: &'a ledger::NnFunding,
        scope: DiscoveryScope<'a>,
        limits: prisena_hdfs_nn::Limits,
    ) -> prisena_hdfs_nn::Result<Self> {
        use prisena_hdfs_nn::Funding;
        assert_eq!(credential.service().components, ["nn", "fixture.test"]);
        backend.reached.store(3, Ordering::Release);
        if backend.stage == 3 {
            backend.gate.wait().await;
        }
        backend
            .calls
            .store(funding.allowance().max_calls as usize, Ordering::Release);
        let connection = funding.reserve_connection(
            prisena_hdfs_nn::Claim {
                kind: prisena_hdfs_nn::ResourceKind::Connection,
                bytes: prisena_hdfs_nn::CONNECTION_PLATFORM_BYTES
                    + prisena_hdfs_nn::CONNECTION_RUST_OWNER_BYTES,
                channels: 1,
                directories: 0,
                entries: 0,
                cursors: 0,
            },
            funding.allowance(),
        )?;
        Ok(Self {
            backend,
            funding,
            connection,
            scope,
            limits,
            listing_ordinal: 0,
        })
    }
}
#[cfg(test)]
impl Session<NativeProtocol> for TestSession<'_> {
    async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> prisena_hdfs_nn::Result<prisena_hdfs_nn::Directory<ledger::Permit>> {
        self.backend.reached.store(4, Ordering::Release);
        if self.backend.stage == 4 {
            self.backend.gate.wait().await;
        }
        if let Some(script) = &self.backend.listing {
            script.open_calls.fetch_add(1, Ordering::SeqCst);
            let raw = script.directory.as_ref().map_err(|error| *error)?;
            prisena_hdfs_nn::test_support::directory(
                raw,
                self.scope,
                path,
                self.limits,
                self.funding,
            )
        } else {
            Err(self.backend.failure)
        }
    }
    async fn list_first(
        &mut self,
        directory: prisena_hdfs_nn::Directory<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        if let Some(script) = &self.backend.listing {
            script.list_calls.fetch_add(1, Ordering::SeqCst);
            let ordinal = self.listing_ordinal;
            self.listing_ordinal += 1;
            self.backend.reached.store(6, Ordering::Release);
            if self.backend.stage == 6 {
                self.backend.gate.wait().await;
            }
            let raw = script
                .batches
                .get(ordinal)
                .ok_or(NnFailure::WrongOperation)?
                .as_ref()
                .map_err(|error| *error)?;
            let listing = LeafListing::from_batch(
                prisena_hdfs_nn::test_support::listing(raw, directory, self.funding)?,
                self.funding,
            )?;
            script.first_pages.lock().unwrap().push(
                crate::workspace_browser::driver::hdfs::leaf_pages::Listing::entries(&listing)
                    .first()
                    .map(|entry| entry.name.clone()),
            );
            Ok(listing)
        } else {
            Err(self.backend.failure)
        }
    }
    async fn continue_listing(
        &mut self,
        cursor: prisena_hdfs_nn::ServerCursor<ledger::Permit>,
    ) -> prisena_hdfs_nn::Result<LeafListing<ledger::Permit>> {
        if let Some(script) = &self.backend.listing {
            script.list_calls.fetch_add(1, Ordering::SeqCst);
            let ordinal = self.listing_ordinal;
            self.listing_ordinal += 1;
            let raw = script
                .batches
                .get(ordinal)
                .ok_or(NnFailure::WrongOperation)?
                .as_ref()
                .map_err(|error| *error)?;
            LeafListing::from_batch(
                prisena_hdfs_nn::test_support::continue_listing(raw, cursor, self.funding)?,
                self.funding,
            )
        } else {
            Err(self.backend.failure)
        }
    }
    fn close(self) {
        drop(self.connection);
        self.funding.connection_closed();
    }
}
#[cfg(test)]
mod tests;
