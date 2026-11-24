//! Browser selection remains an intention until the native row witness and
//! Root descriptor are checked again at Open.
use super::*;
use crate::source_authority::DelegatedSource;
use crate::{SelectedHostError, SelectedHostErrorCode};
use prisena_format_plugin_host::root_handle::RootHandle;

pub struct BrowserOpenSource {
    document: BrowserDocument,
    entry: EntryWitness,
    backing: OpenBacking,
    #[cfg(feature = "hdfs")]
    require_observed_object: bool,
    _preparation: Reservation,
}

enum OpenBacking {
    Local(Arc<RootHandle>),
    #[cfg(feature = "hdfs")]
    Hdfs,
    #[cfg(feature = "s3")]
    S3,
    #[cfg(feature = "sftp")]
    Sftp,
    #[cfg(feature = "ftps")]
    Ftps,
}

#[cfg(any(feature = "hdfs", feature = "s3"))]
pub(crate) struct BrowserRangeOpen {
    pub selection: crate::RemoteRangeSelection,
    #[cfg(feature = "s3")]
    pub s3_credential_source: Option<crate::application_settings::CredentialSource>,
}

#[cfg(feature = "hdfs")]
#[path = "hdfs_source/open.rs"]
mod hdfs;
#[cfg(feature = "s3")]
#[path = "s3_source/open.rs"]
mod s3;

impl BrowserOpenSource {
    pub fn is_directory(&self) -> bool {
        matches!(self.entry.native.kind, BrowserEntryKind::Directory)
    }

    pub fn is_remote_range(&self) -> bool {
        match self.backing {
            OpenBacking::Local(_) => false,
            #[cfg(feature = "hdfs")]
            OpenBacking::Hdfs => true,
            #[cfg(feature = "s3")]
            OpenBacking::S3 => true,
            #[cfg(feature = "sftp")]
            OpenBacking::Sftp => false,
            #[cfg(feature = "ftps")]
            OpenBacking::Ftps => false,
        }
    }

    #[cfg(feature = "s3")]
    pub fn is_s3(&self) -> bool {
        matches!(self.backing, OpenBacking::S3)
    }

    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub fn is_captured_copy(&self) -> bool {
        match self.backing {
            #[cfg(feature = "sftp")]
            OpenBacking::Sftp => true,
            #[cfg(feature = "ftps")]
            OpenBacking::Ftps => true,
            _ => false,
        }
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn range_selection(
        &self,
        workspace: &crate::workspace_root::SelectedWorkspaceRegistry,
    ) -> Result<BrowserRangeOpen, SelectedHostError> {
        match self.backing {
            #[cfg(feature = "hdfs")]
            OpenBacking::Hdfs => Ok(BrowserRangeOpen {
                selection: self.hdfs_range_selection(workspace)?,
                #[cfg(feature = "s3")]
                s3_credential_source: None,
            }),
            #[cfg(feature = "s3")]
            OpenBacking::S3 => self.s3_range_selection(workspace),
            OpenBacking::Local(_) => Err(open_error(BrowserCommandRefusal::StaleDirectoryBinding)),
            #[cfg(feature = "sftp")]
            OpenBacking::Sftp => Err(open_error(BrowserCommandRefusal::StaleDirectoryBinding)),
            #[cfg(feature = "ftps")]
            OpenBacking::Ftps => Err(open_error(BrowserCommandRefusal::StaleDirectoryBinding)),
        }
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn retained_owner(&self) -> Arc<dyn Send + Sync> {
        self.entry.retained_owner()
    }

    pub(crate) fn delegated(
        &self,
        reference: String,
    ) -> Result<DelegatedSource, SelectedHostError> {
        #[cfg(not(any(feature = "hdfs", feature = "s3", feature = "sftp", feature = "ftps")))]
        let OpenBacking::Local(local) = &self.backing;
        #[cfg(any(feature = "hdfs", feature = "s3", feature = "sftp", feature = "ftps"))]
        let local = match &self.backing {
            OpenBacking::Local(root) => root,
            _ => {
                return Err(open_error(BrowserCommandRefusal::StaleDirectoryBinding));
            }
        };
        let candidate =
            super::recognition::local_candidate(local, &self.entry).map_err(open_error)?;
        DelegatedSource::local_held(reference, Arc::new(candidate))
            .map(|source| source.with_browser_owner(self.entry.retained_owner()))
    }
}

impl ApplicationBrowser {
    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn capture_intent(
        &self,
        workspace: &crate::workspace_root::SelectedWorkspaceRegistry,
        source: BrowserOpenSource,
        check: crate::CopyBindingCheck,
    ) -> Result<Arc<crate::captured_copy::CopyIntent>, SelectedHostError> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::path::Path;

        use crate::captured_copy::{CopyIntent, CopyMount, copy_failure, copy_storage_failure};

        let (mount, locator, account) = self.accept_open(&source, || {
            let root = &source.entry.directory.root.0;
            let mount = match source.backing {
                #[cfg(feature = "sftp")]
                OpenBacking::Sftp => workspace.sftp_source(root)?.map(CopyMount::Sftp),
                #[cfg(feature = "ftps")]
                OpenBacking::Ftps => workspace.ftps_source(root)?.map(CopyMount::Ftps),
                _ => return Err(copy_failure("unsupportedPath")),
            }
            .ok_or_else(|| copy_failure("connectionChanged"))?;
            let binding = source
                .entry
                .binding
                .as_ref()
                .ok_or_else(|| copy_failure("connectionChanged"))?;
            let key = mount.key();
            if binding.connection != key.connection_id
                || binding.revision != key.connection_revision
                || binding.binding != key.credential_binding
                || binding.trust_epoch != key.trust_epoch
            {
                return Err(copy_failure("connectionChanged"));
            }
            let relative = Path::new(OsStr::from_bytes(source.entry.locator.bytes()));
            let locator = mount.locator(relative).map_err(copy_storage_failure)?;
            let account = Account::observation(&source.entry.directory, Some(binding));
            Ok((mount, locator, account))
        })?;
        CopyIntent::new(
            mount,
            locator,
            check,
            self.runtime.scheduler.clone(),
            account,
            source.entry.retained_owner(),
        )
        .map(Arc::new)
    }

    pub fn prepare_open(
        &self,
        document: &BrowserDocument,
        selection: &BrowserOpenSelection,
    ) -> Result<BrowserOpenSource, BrowserCommandRefusal> {
        selection.validate()?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        let (view, display) = match selection {
            BrowserOpenSelection::CurrentNameBinding { view, display_id }
            | BrowserOpenSelection::SameObservedObject {
                view, display_id, ..
            } => (view, display_id),
        };
        #[cfg(any(feature = "sftp", feature = "ftps"))]
        let current_name_file = |entry: &EntryWitness| {
            entry.native.kind == BrowserEntryKind::File
                && matches!(selection, BrowserOpenSelection::CurrentNameBinding { .. })
        };
        let engine = state
            .engine
            .as_ref()
            .ok_or(BrowserCommandRefusal::UnknownLease)?;
        let entry = with_engine!(
            engine,
            browser,
            browser.entry_witness(&document.0, view, display)
        )?;
        if !matches!(
            entry.native.kind,
            BrowserEntryKind::File | BrowserEntryKind::Directory
        ) {
            return Err(unavailable(BrowserErrorCode::UnsupportedPath));
        }
        if let BrowserOpenSelection::SameObservedObject {
            observation_generation,
            ..
        } = selection
            && (entry.native.identity.is_none()
                || entry.evidence.entry_generation
                    != Some(ObservationGeneration(*observation_generation)))
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let (backing, file_descriptors) = match engine {
            Engine::Local(_) => (
                OpenBacking::Local(
                    state
                        .local_handle
                        .clone()
                        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?,
                ),
                self.runtime
                    .scheduler
                    .policy()
                    .scheduler
                    .per_pass
                    .file_descriptors,
            ),
            #[cfg(feature = "hdfs")]
            Engine::Hdfs(_) if entry.native.kind == BrowserEntryKind::File => {
                (OpenBacking::Hdfs, 0)
            }
            #[cfg(feature = "hdfs")]
            Engine::Hdfs(_) => return Err(unavailable(BrowserErrorCode::UnsupportedPath)),
            #[cfg(feature = "s3")]
            Engine::S3(_) if entry.native.kind == BrowserEntryKind::File => (OpenBacking::S3, 0),
            #[cfg(feature = "s3")]
            Engine::S3(_) => return Err(unavailable(BrowserErrorCode::UnsupportedPath)),
            #[cfg(feature = "sftp")]
            Engine::Sftp(_) if current_name_file(&entry) => (OpenBacking::Sftp, 0),
            #[cfg(feature = "sftp")]
            Engine::Sftp(_) => return Err(unavailable(BrowserErrorCode::UnsupportedPath)),
            #[cfg(feature = "ftps")]
            Engine::Ftps(_) if current_name_file(&entry) => (OpenBacking::Ftps, 0),
            #[cfg(feature = "ftps")]
            Engine::Ftps(_) => return Err(unavailable(BrowserErrorCode::UnsupportedPath)),
        };
        let policy = self.runtime.scheduler.policy();
        let preparation = self
            .runtime
            .scheduler
            .reserve(
                Account::observation(&entry.directory, entry.binding.as_ref()),
                LiveResources {
                    bytes: policy.lease_bytes().map_err(refusal)?,
                    file_descriptors,
                    tasks: 1,
                    ..Default::default()
                },
            )
            .map_err(refusal)?;
        Ok(BrowserOpenSource {
            document: document.clone(),
            entry,
            backing,
            #[cfg(feature = "hdfs")]
            require_observed_object: matches!(
                selection,
                BrowserOpenSelection::SameObservedObject { .. }
            ),
            _preparation: preparation,
        })
    }

    pub(crate) fn accept_open<T>(
        &self,
        source: &BrowserOpenSource,
        accept: impl FnOnce() -> Result<T, SelectedHostError>,
    ) -> Result<T, SelectedHostError> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, &source.document).map_err(open_error)?;
        let engine = state
            .engine
            .as_ref()
            .ok_or_else(|| open_error(BrowserCommandRefusal::UnknownLease))?;
        with_engine!(
            engine,
            browser,
            browser.validate_entry(&source.document.0, &source.entry)
        )
        .map_err(open_error)?;
        accept()
    }
    pub fn selected_entry(
        &self,
        document: &BrowserDocument,
        selection: &BrowserOpenSelection,
    ) -> Result<(BrowserRootId, BrowserEntry), BrowserCommandRefusal> {
        let source = self.prepare_open(document, selection)?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let engine = state
            .engine
            .as_ref()
            .ok_or(BrowserCommandRefusal::UnknownLease)?;
        with_engine!(engine, browser, {
            browser.validate_entry(&document.0, &source.entry)?;
            browser
                .view(&document.0, &source.entry.view)?
                .0
                .by_id(&source.entry.display)
                .map(|row| (source.entry.directory.root.clone(), row.wire.clone()))
                .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)
        })
    }
}
fn open_error(_: BrowserCommandRefusal) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "browser-entry")
}

/// Bounded command error codes, never provider diagnostics.
pub fn open_refusal_code(refusal: &BrowserCommandRefusal) -> &'static str {
    match refusal {
        BrowserCommandRefusal::Unavailable { issue } => match issue.code {
            BrowserErrorCode::Limit => "storageBrowserCapacityUnavailable",
            BrowserErrorCode::Revoked => "storageBrowserRevoked",
            BrowserErrorCode::HdfsErasureCoded => "storageBrowserErasureCoded",
            BrowserErrorCode::HdfsEncryptionZone => "storageBrowserEncryptionZone",
            _ => "storageBrowserOpenUnavailable",
        },
        _ => "storageBrowserEntryChanged",
    }
}
