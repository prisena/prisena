//! Compile-only external caller surface; no functions are executed.
#![forbid(unsafe_code)]

use krb5::host::{HostFunding, HostIo};
use prisena_hdfs_auth::{
    AcquisitionIo, AcquisitionLimits, AuthAcquisition, AuthResult, AuthServiceSet, PreparedAuth,
};
use prisena_hdfs_contract::{HdfsConnectionConfigV1, ServiceBinding};

pub fn prepare_compile_only<'config, 'key, F: HostFunding>(
    config: &'config HdfsConnectionConfigV1,
    raw: &'key [u8],
    subset: &[&'config ServiceBinding],
    funding: &F,
) -> AuthResult<PreparedAuth<'config, 'key, F::Permit>> {
    prisena_hdfs_auth::prepare(config, raw, subset, funding)
}

pub fn begin_compile_only<'owner, 'config, 'key, P, I: HostIo, F: HostFunding>(
    prepared: &'owner mut PreparedAuth<'config, 'key, P>,
    io: &'owner AcquisitionIo<I>,
    funding: &'owner F,
    limits: AcquisitionLimits,
) -> AuthResult<AuthAcquisition<'owner, 'config, I, F>> {
    prepared.begin(io, funding, limits)
}

// The owner lives outside this future, retaining actual payment on abandonment.
pub async fn run_compile_only<'config, I: HostIo, F: HostFunding>(
    owner: &mut AuthAcquisition<'_, 'config, I, F>,
) -> AuthResult<AuthServiceSet<'config, F::Permit>> {
    owner.run().await
}

// Issued service-only output does not need PreparedAuth or its keytab borrow.
// The real caller first retires its actual acquisition/IO, then releases prep.
pub fn release_preparation_compile_only<'config, 'key, P, Q>(
    output: AuthServiceSet<'config, Q>,
    prepared: PreparedAuth<'config, 'key, P>,
) -> AuthServiceSet<'config, Q> {
    drop(prepared);
    output
}

// The owning handoff erases no lifetime: its concrete fields own the original
// provider outputs/payment and contain no config reference. This compiles only
// if the actual result can outlive the borrowed config and remain Send.
pub fn own_service_output_compile_only<P: Send + 'static>(
    output: AuthServiceSet<'_, P>,
) -> prisena_hdfs_auth::OwnedAuthServices<P> {
    fn require_owned<T: Send + 'static>(value: T) -> T {
        value
    }
    require_owned(output.into_owned())
}

// Native import confirms the complete borrowed keytab before vault staging.
pub fn confirm_keytab_compile_only(
    client: &prisena_hdfs_contract::Principal,
    raw: &[u8],
) -> AuthResult<prisena_hdfs_auth::KeyConfirmation> {
    prisena_hdfs_auth::confirm_keytab(client, raw)
}

pub mod provider;
