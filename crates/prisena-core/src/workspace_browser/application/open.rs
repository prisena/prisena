//! Browser selection remains an intention until the native row witness and
//! original Root descriptor/current S3 binding are checked again at Open.
use super::*;
use crate::connection_registry::SessionSourceAuthority;
use crate::source_authority::{DelegatedSource, RemoteSourceSelection};
use crate::{SelectedHostError, SelectedHostErrorCode};
use prisena_format_plugin_host::root_handle::{HeldCandidate, RootHandle};

pub struct BrowserOpenSource {
    document: BrowserDocument,
    entry: EntryWitness,
    local: Option<Arc<RootHandle>>,
    remote: Option<Arc<AccessLease>>,
    capture: Option<super::captured_open::CaptureSeed>,
    _preparation: Reservation,
}
impl BrowserOpenSource {
    pub fn is_captured_copy(&self) -> bool {
        self.capture.is_some()
    }
    pub(crate) fn capture_seed(&self) -> Option<&super::captured_open::CaptureSeed> {
        self.capture.as_ref()
    }

    pub(crate) async fn bind_capture(
        &mut self,
        mount: &str,
        registry: &impl BrowserMountAccess,
        probe: super::captured_open::OpenCopyBindingProbe,
    ) -> Result<Arc<super::captured_open::CapturedOpenIntent>, SelectedHostError> {
        let mut seed = self
            .capture
            .take()
            .ok_or_else(|| open_error(BrowserCommandRefusal::InvalidRequest))?;
        seed.owner = Arc::new((seed.owner.clone(), self._preparation.clone()));
        super::captured_open::CapturedOpenIntent::bind(seed, mount, registry, probe).await
    }

    pub fn validate_copy_consent(
        &self,
        copy: Option<crate::host_api::BrowserSourceCopy>,
    ) -> Result<(), BrowserCommandRefusal> {
        crate::host_api::BrowserSourceRequest::validate_copy_consent(
            copy,
            if self.is_captured_copy() {
                crate::workspace_root::RemoteRootFileOpen::captured_copy()
            } else {
                crate::workspace_root::RemoteRootFileOpen::Direct
            },
        )
    }

    pub(crate) fn root_id(&self) -> &str {
        &self.entry.directory.root.0
    }
    pub fn remote_intent(&self) -> Option<crate::connection_registry::AccessIntent> {
        self.remote.as_ref().map(|lease| {
            let material = lease.remote_material();
            crate::connection_registry::AccessIntent {
                connection_id: material.connection_id,
                connection_revision: material.connection_revision,
                target: crate::connection_registry::RegistryDerivedTarget::MountedRoot {
                    mount_id: material.mount_id,
                },
            }
        })
    }
    pub fn is_directory(&self) -> bool {
        matches!(
            self.entry.native.kind,
            BrowserEntryKind::Directory | BrowserEntryKind::Prefix
        )
    }
    pub(crate) fn delegated(
        &self,
        reference: String,
        authority: Option<Arc<SessionSourceAuthority>>,
    ) -> Result<DelegatedSource, SelectedHostError> {
        if let Some(root) = &self.local {
            let candidate: HeldCandidate =
                super::recognition::local_candidate(root, &self.entry).map_err(open_error)?;
            return DelegatedSource::local_held(reference, Arc::new(candidate))
                .map(|source| source.with_browser_owner(self.entry.retained_owner()));
        }
        let lease = self
            .remote
            .as_ref()
            .ok_or_else(|| open_error(BrowserCommandRefusal::StaleDirectoryBinding))?;
        lease
            .authorize_request()
            .map_err(|_| open_error(BrowserCommandRefusal::StaleDirectoryBinding))?;
        let authority =
            authority.ok_or_else(|| open_error(BrowserCommandRefusal::StaleDirectoryBinding))?;
        let current = authority.remote_binding();
        let original = lease.remote_material();
        if current.connection_revision != original.connection_revision
            || current.credential_binding_id != original.credential_binding_id
            || current.mount_id != original.mount_id
            || current.bucket != original.bucket
            || current.prefix != original.prefix
        {
            return Err(open_error(BrowserCommandRefusal::StaleDirectoryBinding));
        }
        let relative = std::str::from_utf8(self.entry.locator.bytes())
            .map_err(|_| open_error(BrowserCommandRefusal::InvalidRequest))?
            .to_owned();
        DelegatedSource::remote(
            reference,
            authority,
            if self.is_directory() {
                RemoteSourceSelection::Table {
                    relative_root: relative,
                }
            } else {
                RemoteSourceSelection::Object {
                    relative_key: relative,
                }
            },
        )
        .map(|source| source.with_browser_owner(self.entry.retained_owner()))
    }
}

impl ApplicationBrowser {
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
            BrowserEntryKind::File | BrowserEntryKind::Directory | BrowserEntryKind::Prefix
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
        let capture = if state.remote_root.is_some() {
            if !matches!(selection, BrowserOpenSelection::CurrentNameBinding { .. }) {
                return Err(unavailable(BrowserErrorCode::UnsupportedPath));
            }
            Some(super::captured_open::seed(&state, &entry, &self.runtime)?)
        } else {
            None
        };
        if capture.is_none() && state.local_handle.is_none() && state.mounted_lease.is_none() {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        let policy = self.runtime.scheduler.policy();
        let preparation = self
            .runtime
            .scheduler
            .reserve(
                Account::observation(&entry.directory, entry.binding.as_ref()),
                LiveResources {
                    bytes: policy.lease_bytes().map_err(refusal)?,
                    file_descriptors: if state.local_handle.is_some() {
                        policy.scheduler.per_pass.file_descriptors
                    } else {
                        0
                    },
                    tasks: 1,
                    ..Default::default()
                },
            )
            .map_err(refusal)?;
        Ok(BrowserOpenSource {
            document: document.clone(),
            entry,
            local: state.local_handle.clone(),
            remote: state.mounted_lease.clone(),
            capture,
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
        BrowserCommandRefusal::Unavailable { issue } if issue.code == BrowserErrorCode::Limit => {
            "storageBrowserCapacityUnavailable"
        }
        BrowserCommandRefusal::Unavailable { issue } if issue.code == BrowserErrorCode::Revoked => {
            "storageBrowserRevoked"
        }
        BrowserCommandRefusal::Unavailable { .. } => "storageBrowserOpenUnavailable",
        _ => "storageBrowserEntryChanged",
    }
}
