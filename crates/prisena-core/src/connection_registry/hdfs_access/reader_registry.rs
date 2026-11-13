//! Narrow native registry crossings. Requests own the real original reading
//! account/source or the genuine confined preparation; callbacks cannot mint
//! those owners, credentials, qualification or another operation allowance.
use super::reader_preparation::{
    BoundReaderPreparation, PreparedReaderServices, ReservedReaderPreparation,
};
use super::supervisor::HdfsReaderPreparationCompletion;
use super::*;
use crate::Workbench;
use crate::hdfs_account::reading::ReadingOperationAccount;
use crate::hdfs_reader_export::HdfsRetainedSourceOwner;
use std::{future::Future, pin::Pin};

/// The native application adapter only locks its existing registry and uses
/// the sealed request entrances. Success values cannot be built from a DTO.
pub trait ReaderRegistryAccess: Send + Sync + 'static {
    fn reserve_reader(&self, request: ReaderReservationRequest) -> Result<ReaderReservationWait>;
    fn prepare_reader(&self, request: ReaderPreparationRequest) -> Result<ReaderPreparationWait>;
}

pub struct ReaderReservationRequest {
    reading: ReadingOperationAccount,
    source: HdfsRetainedSourceOwner,
    _payment: ledger::Permit,
}
pub struct ReaderReservationReady {
    reading: ReadingOperationAccount,
    reserved: ReservedReaderPreparation,
}
impl ReaderReservationReady {
    pub(crate) fn into_parts(self) -> (ReadingOperationAccount, ReservedReaderPreparation) {
        (self.reading, self.reserved)
    }
}
impl ReaderReservationRequest {
    pub(crate) fn new(
        reading: ReadingOperationAccount,
        source: HdfsRetainedSourceOwner,
    ) -> Result<Self> {
        let payment = reading
            .preparation_account()
            .reserve_owned(std::mem::size_of::<Self>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            reading,
            source,
            _payment: payment,
        })
    }
    /// Called only under the actual application registry's existing mutex.
    pub fn begin_native(
        self,
        authority: &mut ConnectionAuthority,
    ) -> Result<ReaderReservationReady> {
        let reserved = authority.reserve_reader_preparation(&self.reading, &self.source)?;
        Ok(ReaderReservationReady {
            reading: self.reading,
            reserved,
        })
    }
    /// The exact native async closure is prepaid BEFORE its constructor runs.
    pub fn prepare<F>(self, make: impl FnOnce(Self) -> F) -> Result<ReaderReservationWait>
    where
        F: Future<Output = Result<ReaderReservationReady>> + Send + 'static,
    {
        let payment = self
            .reading
            .preparation_account()
            .reserve_owned(std::mem::size_of::<F>() + std::mem::size_of::<ReaderReservationWait>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(ReaderReservationWait {
            future: Box::pin(make(self)),
            _payment: payment,
        })
    }
}
pub struct ReaderReservationWait {
    future: Pin<Box<dyn Future<Output = Result<ReaderReservationReady>> + Send>>,
    _payment: ledger::Permit,
}
impl Future for ReaderReservationWait {
    type Output = Result<ReaderReservationReady>;
    fn poll(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        self.future.as_mut().poll(cx)
    }
}

pub struct ReaderPreparationRequest {
    owner: Arc<Workbench>,
    bound: BoundReaderPreparation,
    _payment: ledger::Permit,
}
pub struct ReaderPreparationCompletion(HdfsReaderPreparationCompletion);
pub struct ReaderPreparationReady(PreparedReaderServices);
impl ReaderPreparationReady {
    pub(crate) fn into_services(self) -> PreparedReaderServices {
        self.0
    }
}
impl ReaderPreparationCompletion {
    /// After the real producer/vault/NN drain, publish under the same actual
    /// registry. No callback can replace the result's current identity/expiry.
    pub fn publish(self, authority: &ConnectionAuthority) -> Result<ReaderPreparationReady> {
        self.0
            .publish(authority, |services| Ok(ReaderPreparationReady(services)))
    }
}
impl ReaderPreparationRequest {
    pub(crate) fn new(owner: Arc<Workbench>, bound: BoundReaderPreparation) -> Result<Self> {
        let payment = bound
            .operation
            .account
            .reserve_owned(std::mem::size_of::<Self>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            owner,
            bound,
            _payment: payment,
        })
    }
    /// Uses the existing process-owned 32-slot driver and actual drain.
    pub async fn run_native(
        self,
        submitter: &crate::connection_registry::HdfsConnectionCheckSubmitter,
    ) -> Result<ReaderPreparationCompletion> {
        submitter
            .prepare_reader(self.owner, self.bound)
            .await
            .map(ReaderPreparationCompletion)
    }
    pub fn prepare<F>(self, make: impl FnOnce(Self) -> F) -> Result<ReaderPreparationWait>
    where
        F: Future<Output = Result<ReaderPreparationReady>> + Send + 'static,
    {
        let payment = self
            .bound
            .operation
            .account
            .reserve_owned(std::mem::size_of::<F>() + std::mem::size_of::<ReaderPreparationWait>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(ReaderPreparationWait {
            future: Box::pin(make(self)),
            _payment: payment,
        })
    }
}
pub struct ReaderPreparationWait {
    future: Pin<Box<dyn Future<Output = Result<ReaderPreparationReady>> + Send>>,
    _payment: ledger::Permit,
}
impl Future for ReaderPreparationWait {
    type Output = Result<ReaderPreparationReady>;
    fn poll(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        self.future.as_mut().poll(cx)
    }
}

/// Exact native adapter backing is admitted before its Box exists. Its real
/// successes remain sealed reservation/drain owners, never `Ok(())` authority.
pub(crate) struct ReaderRegistry {
    access: Box<dyn ReaderRegistryAccess>,
    _payment: ledger::Permit,
}
impl ReaderRegistry {
    pub(crate) fn new<R: ReaderRegistryAccess>(
        access: R,
        original: &ledger::OperationAccount,
    ) -> Result<Self> {
        let payment = original
            .reserve_owned(std::mem::size_of::<R>() + std::mem::size_of::<Self>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            access: Box::new(access),
            _payment: payment,
        })
    }
    pub(crate) fn reserve(
        &self,
        request: ReaderReservationRequest,
    ) -> Result<ReaderReservationWait> {
        self.access.reserve_reader(request)
    }
    pub(crate) fn prepare(
        &self,
        request: ReaderPreparationRequest,
    ) -> Result<ReaderPreparationWait> {
        self.access.prepare_reader(request)
    }
}
