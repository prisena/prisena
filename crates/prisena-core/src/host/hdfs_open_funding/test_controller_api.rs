//! Actual Window/Job lookup before accessing the same original runner slot.
//! No second controller, registry, Source constructor or account is introduced.
use super::*;
use crate::connection_registry::hdfs_access::reader_runner::{
    HdfsReaderRunners, ReaderTestJobRef, ReaderTestReached,
};
use crate::host_api::HdfsReaderTestEcho;
use tokio::sync::Notify;
impl Workbench {
    fn with_reader_test_job<T>(
        &self,
        job_id: &str,
        f: impl FnOnce(&ReaderTestJobRef) -> Result<T, SelectedHostError>,
    ) -> Result<Option<T>, SelectedHostError> {
        native_ensure_open(self)?;
        if !self.hdfs_owner_current() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let state = lock(&self.state)?;
        let job = state
            .job(job_id)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        ensure_source_not_revoked(job.source.as_ref(), &state.revoked_connection_revisions)?;
        if !job.route.connection.is_live() || job.settled || job.generation_publication_fenced {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let reference = job.reader_test_controller.clone();
        drop(job);
        drop(state);
        // Native construction/callbacks cannot run under either state lock.
        reference.as_ref().map(f).transpose()
    }
    pub fn hdfs_reader_test_channel_is_current(
        &self,
        job_id: &str,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> bool {
        self.with_reader_test_job(job_id, |reference| {
            Ok(reference.matches_channel_original(original))
        })
        .ok()
        .flatten()
        .unwrap_or(false)
    }
    /// Before any Submitted encoding or native Channel ownership. Actual
    /// Window/Job/source/connection lookup and the same runner original gate
    /// scope the payer; finance alone grants no Reader Source/Ready authority.
    pub fn with_hdfs_reader_test_channel_adoption<T>(
        &self,
        job_id: &str,
        runners: &HdfsReaderRunners,
        build: impl FnOnce(
            crate::hdfs_account::NativeReaderTestChannelAdoptionPayer,
        ) -> Result<T, SelectedHostError>,
    ) -> Result<Option<T>, SelectedHostError> {
        self.with_reader_test_job(job_id, |reference| {
            runners
                .with_test_channel_adoption(reference, build)
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?
        })
    }
    pub fn wake_hdfs_reader_test_channel(
        &self,
        job_id: &str,
        runners: &HdfsReaderRunners,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> Result<(), SelectedHostError> {
        self.with_reader_test_job(job_id, |reference| {
            if !reference.matches_channel_original(original) {
                return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
            }
            runners
                .wake_test_watch(reference)
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))
        })?
        .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))
    }
    pub fn bind_hdfs_reader_test_watch(
        &self,
        job_id: &str,
        runners: &HdfsReaderRunners,
        wake: &Arc<Notify>,
    ) -> Result<(), SelectedHostError> {
        self.with_reader_test_job(job_id, |reference| {
            runners
                .bind_test_watch(reference, wake)
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))
        })?;
        Ok(())
    }
    pub fn take_hdfs_reader_test_reached(
        &self,
        job_id: &str,
        runners: &HdfsReaderRunners,
    ) -> Result<Option<ReaderTestReached>, SelectedHostError> {
        Ok(self
            .with_reader_test_job(job_id, |reference| {
                runners
                    .take_test_reached(reference)
                    .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))
            })?
            .flatten())
    }
}

impl Workbench {
    /// Source-selected before-owned release only. No source qualification is
    /// created here. Real Window, actual Job/source and original Controller
    /// lookup precede borrowed complete echo matching and independent Task
    /// finance. Concrete native callbacks run outside both WB/funding locks.
    pub fn with_native_hdfs_reader_release<T>(
        &self,
        runners: &HdfsReaderRunners,
        matches_job: impl Fn(&str) -> bool,
        matches_echo: impl FnOnce(&HdfsReaderTestEcho) -> bool,
        matches_source: impl FnOnce(&dyn NativeHdfsMetadataCloseSignal) -> bool,
        build:impl FnOnce(Option<&crate::connection_registry::hdfs_access::reader_runner::NativeReaderTestReleasePayer>,bool,&dyn NativeHdfsMetadataCloseSignal)->T,
    ) -> Result<Option<T>, SelectedHostError> {
        native_ensure_open(self)?;
        if !self.hdfs_owner_current() {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let pair = {
            let state = lock(&self.state)?;
            let Some(job) = state.jobs().find(|job| matches_job(job.id())) else {
                return Ok(None);
            };
            ensure_source_not_revoked(job.source.as_ref(), &state.revoked_connection_revisions)?;
            if job.settled || job.generation_publication_fenced || !job.route.connection.is_live() {
                return Ok(None);
            }
            let Some(reference) = job.reader_test_controller.as_ref() else {
                return Ok(None);
            };
            let Some(native) = job.native_metadata() else {
                return Ok(None);
            };
            let Some(close) = native.close else {
                return Ok(None);
            };
            if native.funding.identity().window != self.window_id
                || !reference.matches_channel_original(close.signal().original())
                || !close
                    .signal()
                    .original()
                    .belongs_to(native.funding.0.original_job())
                || job.source.as_ref().is_none_or(|source| {
                    source.source_reference() != native.funding.identity().source
                })
            {
                return Ok(None);
            }
            (reference.clone(), close.clone())
        };
        let (reference, close) = pair;
        if !matches_source(close.signal()) {
            return Ok(None);
        }
        let mut build = Some(build);
        match runners.with_test_release_input(&reference, matches_echo, |payer, reply| {
            build.take().expect("one actual release callback")(payer, reply, close.signal())
        }) {
            Ok(result) => Ok(Some(result)),
            Err(_) => Ok(Some(build
                .take()
                .expect("no callback ran on refused actual Controller")(
                None,
                false,
                close.signal(),
            ))),
        }
    }
}
