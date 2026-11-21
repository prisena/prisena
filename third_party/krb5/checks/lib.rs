//! Compile-only public API surface; no runtime authentication or crypto.
#![forbid(unsafe_code)]

pub use krb5::Credentials;
#[cfg(feature = "strict")]
pub use krb5::checked::{
    CheckedError, CheckedServiceCredential, CheckedTime, ServiceCredentialParts,
};

#[cfg(feature = "host")]
pub use krb5::host::{
    AcquisitionRequest, AllocationKind, ClientKey, ExchangeAllowance, FailureCheckpoint,
    FailureDiagnostic, HostAcquisition, HostFailure, HostFunding, HostIo, KdcPhase, ServiceSet,
};

/// Compiled only; caller owns this acquisition outside its cancellable future.
#[cfg(feature = "host")]
pub fn prepare_compile_only<'a, I: HostIo, F: HostFunding>(
    request: AcquisitionRequest<'a>,
    io: &'a I,
    funding: &'a F,
) -> Result<HostAcquisition<'a, I, F>, HostFailure> {
    HostAcquisition::new(request, io, funding)
}

/// Compiled only; dropping this borrow does not drop the caller's owner/payment.
#[cfg(feature = "host")]
pub async fn acquire_compile_only<I: HostIo, F: HostFunding>(
    acquisition: &mut HostAcquisition<'_, I, F>,
) -> Result<ServiceSet<F::Permit>, HostFailure> {
    acquisition.run().await
}

/// Compiled only; demonstrates the exact checked mechanism entry without keys.
#[cfg(feature = "host")]
pub fn start_checked_compile_only(
    credential: &CheckedServiceCredential,
    now: CheckedTime,
) -> krb5::client::Result<(krb5::InitiatorContext, Vec<u8>)> {
    krb5::InitiatorContext::new_checked(credential, now)
}

/// Compile-only safe diagnostic read; never formats provider/peer values.
#[cfg(feature = "host")]
pub fn diagnostic_compile_only<I: HostIo, F: HostFunding>(
    acquisition: &HostAcquisition<'_, I, F>,
) -> Option<FailureDiagnostic> {
    acquisition.failure_diagnostic()
}
