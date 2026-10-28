//! Compile-only API examples. No runtime, credentials, fixture, or test target.
#![forbid(unsafe_code)]
use krb5::checked::CheckedServiceCredential;
use prisena_hdfs_contract::HdfsAbsolutePath;
use prisena_hdfs_nn::{
    CheckProof, CloseReport, ConnectionAllowance, Control, DiscoveryScope, Funding, Limits,
    ListingPages, NameNodeBinding, NnClient, Result, ServerCursor, TraversalEntryCeilings,
};

/// The caller drives this actual socket-owned connection future directly. It
/// must not detach a blocking/task owner behind a timeout wrapper.
pub async fn connect_owned<'a, C: Control, F: Funding>(
    binding: NameNodeBinding<'a>,
    scope: Option<DiscoveryScope<'a>>,
    credential: &CheckedServiceCredential,
    control: &'a C,
    funding: &'a F,
    limits: Limits,
) -> Result<NnClient<'a, C, F>> {
    NnClient::connect(binding, scope, credential, control, funding, limits).await
}

/// A completed Check immediately closes the native owner; this proves only the
/// actual NN authentication/protection observations represented by CheckProof.
pub fn finish_check<C: Control, F: Funding>(
    mut client: NnClient<'_, C, F>,
) -> Result<(CheckProof, CloseReport)> {
    let proof = client.check_proof()?;
    Ok((proof, client.close()))
}

/// The native owner lives outside this borrowed operation future. If the future
/// is abandoned, the caller closes/drops the owner before admitting replacement
/// activity. The same original scope-bound funder pays pages/cursors.
pub async fn first_directory_page<C: Control, F: Funding>(
    client: &mut NnClient<'_, C, F>,
    path: &HdfsAbsolutePath,
    funding: &F,
) -> Result<ListingPages<F::Permit>> {
    let directory = client.open_directory(path).await?;
    let batch = client.list_first(directory).await?;
    batch.into_pages(funding)
}

/// Server continuation consumes its opaque one-use cursor. Public local page
/// cursors move independently and expose at most 500 retained entries per page.
pub async fn next_server_batch<C: Control, F: Funding>(
    client: &mut NnClient<'_, C, F>,
    cursor: ServerCursor<F::Permit>,
    funding: &F,
) -> Result<ListingPages<F::Permit>> {
    client.continue_listing(cursor).await?.into_pages(funding)
}

pub fn next_local_page<P>(
    cursor: prisena_hdfs_nn::PageCursor<P>,
) -> (
    prisena_hdfs_nn::ListingPage<P>,
    Option<prisena_hdfs_nn::PageCursor<P>>,
) {
    cursor.next_page()
}

/// Native async executors may require Send. Its actual permit type must also be
/// Sync because retained pages share an Arc; no unsafe blanket implementation.
pub fn connect_future_is_send<'a, C: Control, F: Funding>(
    binding: NameNodeBinding<'a>,
    scope: Option<DiscoveryScope<'a>>,
    credential: &'a CheckedServiceCredential,
    control: &'a C,
    funding: &'a F,
    limits: Limits,
) where
    F::Permit: Sync,
{
    fn require_send<T: Send>(_: T) {}
    require_send(NnClient::connect(
        binding, scope, credential, control, funding, limits,
    ));
}

pub fn discovery_future_is_send<C: Control, F: Funding>(
    client: &mut NnClient<'_, C, F>,
    path: &HdfsAbsolutePath,
    funding: &F,
) where
    F::Permit: Sync,
{
    fn require_send<T: Send>(_: T) {}
    require_send(first_directory_page(client, path, funding));
}

/// Source-only construction example: replacement connection budgets are a new
/// disjoint remaining share, while entry ceilings are the unchanged originals.
/// The native owner clamps original_deadline to15s at operation creation, before
/// queueing/KDC work; passing now+15s on every reconnect would extend authority.
pub fn original_limits(
    original_deadline: std::time::Instant,
    remaining_connection_share: ConnectionAllowance,
    unchanged_original_entries: TraversalEntryCeilings,
) -> Limits {
    Limits {
        deadline: original_deadline,
        connection: remaining_connection_share,
        traversal_entries: unchanged_original_entries,
    }
}
