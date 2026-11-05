use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance;
use prisena_format_plugin_contract::grpc::{
    valid_descriptor_ticket, valid_sandbox_extension, valid_wire_id,
};
use prisena_format_plugin_contract::grpc_wire::{
    CapturedCopySourceAuthority, LocalSourceAuthority, LocalSourceForm, RemoteAddressing,
    RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority,
    RemoteTransportSecurity, SourceAuthority, remote_endpoint, remote_region_binding,
    source_authority,
};
use prisena_format_plugin_contract::{
    MAX_REMOTE_ENDPOINT_BYTES, MAX_REMOTE_LOCATION_BYTES, MAX_SOURCE_PATH_BYTES,
};
use tonic::Status;

use crate::AdapterFailure;
#[cfg(test)]
use crate::descriptor_lane::DescriptorInbox;
use crate::local_tree::{
    self, LocalSourceDirectory, LocalSourceDirectoryListing, LocalSourceTreeLimits,
};
use crate::sandbox::SandboxExtension;

#[derive(Clone)]
pub struct AdapterSourceAuthority {
    inner: SourceOwner,
}

#[derive(Clone)]
struct SourceOwner(Option<Arc<SourceGrant>>);
impl SourceOwner {
    fn new(source: SourceGrant) -> Self {
        if matches!(source.scope, AdapterSourceScope::Reader(_)) {
            // Reader construction already holds the exact original witness
            // control loan. Warm its selected native mutex before any alias.
            drop(
                source
                    .resources
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
        }
        Self(Some(Arc::new(source)))
    }
}
impl std::ops::Deref for SourceOwner {
    type Target = SourceGrant;
    fn deref(&self) -> &SourceGrant {
        self.0.as_deref().expect("live source owner")
    }
}
impl Drop for SourceOwner {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take()
            && let Some(source) = Arc::into_inner(owner)
        {
            let SourceGrant {
                reference,
                scope,
                resources,
                ..
            } = source;
            drop(resources);
            drop(reference);
            match scope {
                AdapterSourceScope::Reader(reader) => {
                    // Consuming this Box is an allocation-release barrier:
                    // its backing must die before the moved final loan drops.
                    #[allow(clippy::boxed_local)]
                    fn unbox<T>(value: Box<T>) -> T {
                        *value
                    }
                    let crate::reader_job::ReaderWitness {
                        info,
                        buffer,
                        _control,
                        _info_payment,
                        ..
                    } = unbox(reader);
                    drop(info);
                    drop(buffer);
                    drop(_info_payment);
                    drop(_control);
                }
                other => drop(other),
            }
        }
    }
}

struct SourceGrant {
    reference: String,
    scope: AdapterSourceScope,
    revoked: AtomicBool,
    released: AtomicBool,
    /// Grant-owned resources retire independently of stale Job/authority holds.
    resources: Mutex<SourceResources>,
}

#[derive(Default)]
struct SourceResources {
    descriptor: Option<Arc<File>>,
    extension: Option<SandboxExtension>,
}

enum AdapterSourceScope {
    Local(LocalScope),
    Remote(Box<RemoteScope>),
    /// A Host-captured copy (ADR-0242): its read-only, unnamed descriptor is
    /// a grant resource like a local file's, beside display provenance.
    CapturedCopy(Box<CapturedCopyProvenance>),
    Reader(Box<crate::reader_job::ReaderWitness>),
}

enum LocalScope {
    StandaloneFile {
        path: PathBuf,
    },
    TableRoot {
        root: PathBuf,
        metadata: Option<PathBuf>,
    },
}

/// One local file a grant reads: the descriptor the Host opened and
/// delivered (ADR-0165), and the canonical path it opened it at, which is
/// display text only. The Worker never opens, stats or resolves a local path.
/// A captured copy has no name, so its path is empty: display its
/// [`CapturedCopyProvenance`] instead, never a local path.
#[derive(Clone)]
pub struct LocalSourceFile {
    descriptor: Arc<File>,
    path: PathBuf,
}

impl LocalSourceFile {
    /// The opened file. Every Job of a Session shares this descriptor, and so
    /// its offset: read it only at explicit positions (`FileExt::read_at`).
    pub fn descriptor(&self) -> &Arc<File> {
        &self.descriptor
    }

    /// The canonical path the Host opened, for display only; empty for a
    /// captured copy, which has no local name.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl fmt::Debug for LocalSourceFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LocalSourceFile([REDACTED])")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdapterLocalSourceForm {
    StandaloneFile,
    TableRoot,
    TableRootWithMetadata,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdapterRemoteSelectionKind {
    Object,
    Table,
}

struct RemoteScope {
    wire: RemoteSourceAuthority,
    selection_kind: AdapterRemoteSelectionKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdapterSourceAccessError {
    Revoked,
    Released,
    OutsideScope,
    SourceChanged,
}

impl AdapterSourceAuthority {
    /// The trusted Host owns negative namespace observations and the OFD
    /// acquisition. This independently checks the declared static file cap and
    /// received access mode, without acquiring a parent or claiming Host metadata
    /// is the Worker's later observed Session Revision.
    pub(crate) fn validate_file_read_lease_installation(
        &self,
        policy: &prisena_format_plugin_contract::LocalFileReadLeasePolicyV1,
    ) -> Result<(), Status> {
        if !prisena_format_plugin_contract::valid_local_file_read_lease_policy_v1(policy) {
            return Err(Status::invalid_argument(
                "local file read lease policy is invalid",
            ));
        }
        let file = self.local_standalone_file().map_err(|_| {
            Status::permission_denied("file read lease requires a standalone source")
        })?;
        let flags = unsafe { libc::fcntl(file.descriptor.as_raw_fd(), libc::F_GETFL) };
        let metadata = file
            .descriptor
            .metadata()
            .map_err(|_| Status::failed_precondition("leased source metadata is unavailable"))?;
        if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY || !metadata.is_file() {
            return Err(Status::failed_precondition(
                "leased source must be a read-only regular file",
            ));
        }
        if metadata.len() > policy.maximum_source_bytes {
            return Err(Status::resource_exhausted(
                "leased source exceeds the declared source byte limit",
            ));
        }
        Ok(())
    }
    /// Decode a grant, claiming the descriptor a local one names from
    /// `descriptors`.
    #[cfg(test)]
    pub(crate) fn decode(
        wire: SourceAuthority,
        descriptors: &DescriptorInbox,
    ) -> Result<Self, Status> {
        let ticket = match wire.scope.as_ref() {
            Some(source_authority::Scope::Local(local)) => {
                Some((local.descriptor_ticket.as_deref(), "local source"))
            }
            Some(source_authority::Scope::CapturedCopy(copy)) => {
                Some((copy.descriptor_ticket.as_deref(), "captured copy"))
            }
            Some(source_authority::Scope::ReaderRange(reader)) => Some((
                reader.metadata_descriptor_ticket.as_deref(),
                "Reader metadata",
            )),
            _ => None,
        };
        let descriptor = match ticket {
            Some((ticket, subject)) => {
                let ticket = ticket.unwrap_or_default();
                let claimed = descriptors.claim(ticket);
                if !valid_descriptor_ticket(ticket) {
                    return Err(Status::invalid_argument(format!(
                        "{subject} descriptor ticket is required"
                    )));
                }
                Some(claimed.map_err(|_| {
                    Status::failed_precondition(format!("delegated {subject} is unavailable"))
                })?)
            }
            None => None,
        };
        Self::decode_claimed(wire, descriptor)
    }

    /// Install a grant from its already claimed, move-only descriptor. Submit
    /// owns that claim before validating any other request field.
    pub(crate) fn decode_claimed(
        wire: SourceAuthority,
        descriptor: Option<OwnedFd>,
    ) -> Result<Self, Status> {
        let reference = wire
            .source_reference
            .as_deref()
            .filter(|value| valid_wire_id(value, 96))
            .ok_or_else(|| Status::invalid_argument("source reference is invalid"))?
            .to_owned();
        let (scope, resources) = match wire.scope {
            Some(source_authority::Scope::Local(local)) => {
                let (local, resources) = decode_local(local, descriptor)?;
                (AdapterSourceScope::Local(local), resources)
            }
            Some(source_authority::Scope::Remote(remote)) => (
                AdapterSourceScope::Remote(Box::new(decode_remote(*remote)?)),
                SourceResources::default(),
            ),
            Some(source_authority::Scope::CapturedCopy(copy)) => {
                let (provenance, resources) = decode_captured_copy(*copy, descriptor)?;
                (
                    AdapterSourceScope::CapturedCopy(Box::new(provenance)),
                    resources,
                )
            }
            Some(source_authority::Scope::ReaderRange(_)) => {
                // Ordinary Local/S3/copy decoding must not turn metadata or a
                // descriptive predebit into an authorized Reader source.
                return Err(Status::failed_precondition(
                    "Reader source requires its original Open admission",
                ));
            }
            None => return Err(Status::invalid_argument("source scope is required")),
        };
        Ok(Self {
            inner: SourceOwner::new(SourceGrant {
                reference,
                scope,
                revoked: AtomicBool::new(false),
                released: AtomicBool::new(false),
                resources: Mutex::new(resources),
            }),
        })
    }

    /// Runtime-only installation after the paid complete metadata read and the
    /// current original Job/source/epoch fence. A raw FD or digest cannot call
    /// this constructor; ordinary source decoding still refuses ReaderRange.
    pub(crate) fn install_reader_witness(witness: crate::reader_job::ReaderWitness) -> Self {
        Self {
            inner: SourceOwner::new(SourceGrant {
                reference: witness.info.source_reference.clone(),
                scope: AdapterSourceScope::Reader(Box::new(witness)),
                revoked: AtomicBool::new(false),
                released: AtomicBool::new(false),
                resources: Mutex::new(SourceResources::default()),
            }),
        }
    }

    pub fn is_reader_range(&self) -> bool {
        matches!(self.inner.scope, AdapterSourceScope::Reader(_))
    }

    /// Borrow only the original native display provenance. These strings are
    /// not URLs/paths to open, source grants, credentials or new allocations.
    pub fn reader_display(&self) -> Result<(&str, &str), AdapterSourceAccessError> {
        self.authorize_live()?;
        match &self.inner.scope {
            AdapterSourceScope::Reader(reader) => {
                Ok((&reader.info.display_name, &reader.info.display_path))
            }
            _ => Err(AdapterSourceAccessError::OutsideScope),
        }
    }

    /// Borrow the actual complete immutable token-free baseline. No raw owning
    /// buffer, source replacement, credential, endpoint or path opener escapes.
    pub fn reader_content_witness(
        &self,
    ) -> Result<
        prisena_format_plugin_contract::hdfs_source_metadata::MetadataView<'_>,
        AdapterSourceAccessError,
    > {
        self.authorize_live()?;
        let AdapterSourceScope::Reader(reader) = &self.inner.scope else {
            return Err(AdapterSourceAccessError::OutsideScope);
        };
        prisena_format_plugin_contract::hdfs_source_metadata::MetadataView::decode(
            &reader.buffer.bytes,
            &reader.info.witness_fingerprint,
        )
        .map_err(|_| AdapterSourceAccessError::SourceChanged)
    }

    pub(crate) fn reader_content_length(&self) -> Result<u64, AdapterSourceAccessError> {
        self.authorize_live()?;
        match &self.inner.scope {
            AdapterSourceScope::Reader(reader) => Ok(reader.length),
            _ => Err(AdapterSourceAccessError::OutsideScope),
        }
    }

    pub(crate) fn reader_control_quote<T: crate::source_metadata::SourceText>(
        info: &crate::source_metadata::SourceInfo<T>,
    ) -> Result<std::alloc::Layout, crate::hdfs_execution::HdfsExecutionError> {
        let strings = [
            &info.source_reference,
            &info.connection_revision,
            &info.connection_id,
            &info.credential_binding_id,
            &info.window,
            &info.worker_epoch,
            &info.display_name,
            &info.display_path,
        ];
        prisena_format_plugin_contract::reader_open_requirements::validate_source_capacities(
            strings.map(|s| s.backing_capacity()),
        )
        .map_err(|_| crate::hdfs_execution::HdfsExecutionError::Capacity)?;
        let bytes = strings
            .into_iter()
            .try_fold(0usize, |bytes, string| {
                bytes.checked_add(string.backing_capacity())
            })
            .and_then(|bytes| bytes.checked_add(info.source_reference.as_ref().len()))
            .and_then(|bytes| bytes.checked_add(info.source_reference.as_ref().len()))
            .and_then(|bytes| bytes.checked_add(info.connection_revision.as_ref().len()))
            .and_then(|bytes| bytes.checked_add(Self::reader_fixed_control_layout().ok()?.size()))
            .ok_or(crate::hdfs_execution::HdfsExecutionError::Capacity)?;
        std::alloc::Layout::from_size_align(bytes, align_of::<SourceGrant>())
            .map_err(|_| crate::hdfs_execution::HdfsExecutionError::Capacity)
    }

    pub(crate) fn reader_fixed_control_layout()
    -> Result<std::alloc::Layout, crate::hdfs_execution::HdfsExecutionError> {
        let bytes = size_of::<SourceGrant>()
            .checked_add(size_of::<crate::reader_job::ReaderWitness>())
            .and_then(|v| v.checked_add(2 * size_of::<usize>() + 71))
            .ok_or(crate::hdfs_execution::HdfsExecutionError::Capacity)?;
        std::alloc::Layout::from_size_align(bytes, align_of::<SourceGrant>())
            .map_err(|_| crate::hdfs_execution::HdfsExecutionError::Capacity)
    }

    pub fn source_reference(&self) -> &str {
        &self.inner.reference
    }

    /// Bind a current local table delegation to this original held target.
    /// Current liveness is checked first. References, source form and exact
    /// selected metadata must agree; both already-held root descriptors must
    /// name the same directory device/inode. Display paths are never opened,
    /// statted or resolved, and no descriptor/member/source grant is created.
    /// Required namespace/member revision fences remain separate obligations.
    pub fn require_same_local_table_target(
        &self,
        current: &Self,
    ) -> Result<(), AdapterSourceAccessError> {
        current.authorize_live()?;
        self.authorize_live()?;
        if self.source_reference() != current.source_reference()
            || self.local_form() != current.local_form()
        {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        if !matches!(
            (&self.inner.scope, &current.inner.scope),
            (
                AdapterSourceScope::Local(LocalScope::TableRoot { .. }),
                AdapterSourceScope::Local(LocalScope::TableRoot { .. })
            )
        ) {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        if self.explicit_metadata_relative_path() != current.explicit_metadata_relative_path() {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        let original = self
            .local_descriptor()?
            .metadata()
            .map_err(|_| AdapterSourceAccessError::SourceChanged)?;
        let delegated = current
            .local_descriptor()?
            .metadata()
            .map_err(|_| AdapterSourceAccessError::SourceChanged)?;
        if !original.is_dir()
            || !delegated.is_dir()
            || original.dev() != delegated.dev()
            || original.ino() != delegated.ino()
        {
            return Err(AdapterSourceAccessError::SourceChanged);
        }
        current.authorize_live()?;
        self.authorize_live()
    }

    /// The Connection Revision a remote grant reads under. A captured copy
    /// binds no remote authority: revoking or editing its Connection never
    /// fences the published copy (ADR-0242).
    pub fn connection_revision(&self) -> Option<&str> {
        match &self.inner.scope {
            AdapterSourceScope::Local(_) | AdapterSourceScope::CapturedCopy(_) => None,
            AdapterSourceScope::Reader(reader) => Some(&reader.info.connection_revision),
            AdapterSourceScope::Remote(remote) => remote.wire.connection_revision.as_deref(),
        }
    }

    pub fn credential_binding_id(&self) -> Option<&str> {
        match &self.inner.scope {
            AdapterSourceScope::Local(_) | AdapterSourceScope::CapturedCopy(_) => None,
            AdapterSourceScope::Reader(reader) => Some(&reader.info.credential_binding_id),
            AdapterSourceScope::Remote(remote) => remote.wire.credential_binding_id.as_deref(),
        }
    }

    /// Whether this grant reads remote objects through Job credentials. A
    /// captured copy is not remote: its bytes are already local.
    pub fn is_remote(&self) -> bool {
        matches!(self.inner.scope, AdapterSourceScope::Remote(_))
    }

    /// Whether this grant is a Host-captured copy (ADR-0242).
    pub fn is_captured_copy(&self) -> bool {
        matches!(self.inner.scope, AdapterSourceScope::CapturedCopy(_))
    }

    pub fn local_form(&self) -> Option<AdapterLocalSourceForm> {
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::StandaloneFile { .. }) => {
                Some(AdapterLocalSourceForm::StandaloneFile)
            }
            AdapterSourceScope::Local(LocalScope::TableRoot { metadata: None, .. }) => {
                Some(AdapterLocalSourceForm::TableRoot)
            }
            AdapterSourceScope::Local(LocalScope::TableRoot {
                metadata: Some(_), ..
            }) => Some(AdapterLocalSourceForm::TableRootWithMetadata),
            AdapterSourceScope::Remote(_)
            | AdapterSourceScope::CapturedCopy(_)
            | AdapterSourceScope::Reader(_) => None,
        }
    }

    pub fn explicit_metadata_path(&self) -> Option<&Path> {
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::TableRoot { metadata, .. }) => {
                metadata.as_deref()
            }
            _ => None,
        }
    }

    /// The standalone file this grant reads: the descriptor the Host opened,
    /// while the grant is live. Adapter request payloads never carry a path.
    pub fn local_standalone_file(&self) -> Result<LocalSourceFile, AdapterSourceAccessError> {
        self.authorize_live()?;
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::StandaloneFile { path }) => {
                let file = LocalSourceFile {
                    descriptor: self.local_descriptor()?,
                    path: path.clone(),
                };
                self.authorize_live()?;
                Ok(file)
            }
            AdapterSourceScope::Local(LocalScope::TableRoot { .. })
            | AdapterSourceScope::Remote(_)
            | AdapterSourceScope::CapturedCopy(_)
            | AdapterSourceScope::Reader(_) => Err(AdapterSourceAccessError::OutsideScope),
        }
    }

    /// The captured copy this grant reads (ADR-0242): its read-only, unnamed
    /// descriptor as a [`LocalSourceFile`] whose path is empty, and its
    /// provenance, while the grant is live. Reads, the descriptor witness and
    /// release behave exactly as for a standalone local file; the provenance
    /// is display evidence, never an address to open.
    pub fn captured_copy_file(
        &self,
    ) -> Result<(LocalSourceFile, CapturedCopyProvenance), AdapterSourceAccessError> {
        self.authorize_live()?;
        let AdapterSourceScope::CapturedCopy(provenance) = &self.inner.scope else {
            return Err(AdapterSourceAccessError::OutsideScope);
        };
        let file = LocalSourceFile {
            descriptor: self.local_descriptor()?,
            path: PathBuf::new(),
        };
        self.authorize_live()?;
        Ok((file, (**provenance).clone()))
    }

    /// Open one member below this grant's table root, component by component
    /// relative to the root's descriptor and following no symbolic link, so
    /// no path outside the root can be reached. `relative` is a format-native
    /// child reference: no root, no `.` or `..`. The local counterpart to
    /// [`Self::authorize_remote_key`].
    pub fn open_local_table_member(
        &self,
        relative: &Path,
    ) -> Result<LocalSourceFile, AdapterSourceAccessError> {
        self.open_local_table_member_checked(relative, || Ok(()))
            .map_err(local_tree::access_error)
    }

    /// The same descriptor-relative open, retaining exact checkpoint and I/O
    /// classification instead of the compatibility access-error projection.
    pub fn open_local_table_member_checked(
        &self,
        relative: &Path,
        checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<LocalSourceFile, AdapterFailure> {
        self.authorize_live().map_err(local_tree::access_failure)?;
        let AdapterSourceScope::Local(LocalScope::TableRoot { root, .. }) = &self.inner.scope
        else {
            return Err(local_tree::access_failure(
                AdapterSourceAccessError::OutsideScope,
            ));
        };
        let directory = self
            .local_descriptor()
            .map_err(local_tree::access_failure)?;
        let member = local_tree::open_member(self, &directory, relative, checkpoint)?;
        self.authorize_live().map_err(local_tree::access_failure)?;
        Ok(LocalSourceFile {
            descriptor: member,
            path: root.join(relative),
        })
    }

    /// The Host's accepted table-root label, for Overview/provenance only.
    /// Members still open through the retained descriptor, never this path.
    pub fn local_table_root_path(&self) -> Option<&Path> {
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::TableRoot { root, .. }) => Some(root),
            _ => None,
        }
    }

    /// Exact native selected metadata member, never a root inferred from data.
    pub fn explicit_metadata_relative_path(&self) -> Option<&Path> {
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::TableRoot {
                root,
                metadata: Some(metadata),
                ..
            }) => metadata.strip_prefix(root).ok(),
            _ => None,
        }
    }

    /// Convert only a normal relative reference or an absolute path under the
    /// Host's exact accepted root. This never opens a display path or grows scope.
    /// This is a filesystem reference; format URI parsing belongs to its leaf.
    pub fn local_table_relative_reference(
        &self,
        reference: &Path,
    ) -> Result<PathBuf, AdapterFailure> {
        self.authorize_live().map_err(local_tree::access_failure)?;
        let AdapterSourceScope::Local(LocalScope::TableRoot { root, .. }) = &self.inner.scope
        else {
            return Err(local_tree::access_failure(
                AdapterSourceAccessError::OutsideScope,
            ));
        };
        let text = reference
            .to_str()
            .ok_or_else(|| local_tree::access_failure(AdapterSourceAccessError::OutsideScope))?;
        let components = text.strip_prefix('/').unwrap_or(text);
        if text.len() > MAX_SOURCE_PATH_BYTES
            || components
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(local_tree::access_failure(
                AdapterSourceAccessError::OutsideScope,
            ));
        }
        let relative = if reference.is_absolute() {
            reference
                .strip_prefix(root)
                .map_err(|_| local_tree::access_failure(AdapterSourceAccessError::OutsideScope))?
        } else {
            reference
        };
        local_tree::validate_relative(relative)?;
        Ok(relative.to_owned())
    }

    /// Capture a complete bounded immediate directory listing. The checkpoint
    /// retains its exact cancellation/deadline failure. No path or offset is
    /// supplied by a WebView and no listing cursor escapes this native call.
    pub fn list_local_table_directory(
        &self,
        directory: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
        checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        self.authorize_live().map_err(local_tree::access_failure)?;
        let AdapterSourceScope::Local(LocalScope::TableRoot { .. }) = &self.inner.scope else {
            return Err(local_tree::access_failure(
                AdapterSourceAccessError::OutsideScope,
            ));
        };
        let root = self
            .local_descriptor()
            .map_err(local_tree::access_failure)?;
        local_tree::list_directory(self, &root, directory, limits, checkpoint)
    }

    /// Authorizes a key relative to the retained Mounted Root and returns the
    /// exact bucket-relative key an adapter may pass to its object client.
    pub fn authorize_remote_key(&self, key: &str) -> Result<String, AdapterSourceAccessError> {
        self.authorize_live()?;
        let AdapterSourceScope::Remote(remote) = &self.inner.scope else {
            return Err(AdapterSourceAccessError::OutsideScope);
        };
        if !valid_remote_path(key, true) {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        let selected = remote.wire.selected_key.as_deref().unwrap_or_default();
        let authorized = match remote.selection_kind {
            AdapterRemoteSelectionKind::Object => key == selected,
            AdapterRemoteSelectionKind::Table => {
                key == selected
                    || (!selected.is_empty()
                        && key
                            .strip_prefix(selected)
                            .is_some_and(|suffix| suffix.starts_with('/')))
                    || selected.is_empty()
            }
        };
        if !authorized {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        scoped_remote_key(
            remote.wire.authorized_prefix.as_deref().unwrap_or_default(),
            key,
        )
        .ok_or(AdapterSourceAccessError::OutsideScope)
    }

    pub fn remote_binding(&self) -> Option<&RemoteSourceAuthority> {
        match &self.inner.scope {
            AdapterSourceScope::Remote(remote) => Some(&remote.wire),
            AdapterSourceScope::Local(_)
            | AdapterSourceScope::CapturedCopy(_)
            | AdapterSourceScope::Reader(_) => None,
        }
    }

    pub(crate) fn install_revocation(&self) {
        self.inner.revoked.store(true, Ordering::Release);
        self.retire_extension();
    }

    pub(crate) fn release(&self) {
        self.inner.released.store(true, Ordering::Release);
        let resources = std::mem::take(
            &mut *self
                .inner
                .resources
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        // Already issued LocalSourceFile/reader Arcs retain their exact opened
        // object until actual cleanup. A terminal Job's grant retains no FD.
        drop(resources);
    }

    fn retire_extension(&self) {
        let extension = self
            .inner
            .resources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extension
            .take();
        drop(extension);
    }

    fn local_descriptor(&self) -> Result<Arc<File>, AdapterSourceAccessError> {
        let resources = self
            .inner
            .resources
            .lock()
            .map_err(|_| AdapterSourceAccessError::Released)?;
        self.authorize_live()?;
        resources
            .descriptor
            .as_ref()
            .cloned()
            .ok_or(AdapterSourceAccessError::Released)
    }

    /// Pure liveness fence for readers of already-held descriptors. It grants
    /// no descriptor, path, token, or new source authority.
    pub fn authorize_live(&self) -> Result<(), AdapterSourceAccessError> {
        if self.inner.released.load(Ordering::Acquire) {
            Err(AdapterSourceAccessError::Released)
        } else if self.inner.revoked.load(Ordering::Acquire) {
            Err(AdapterSourceAccessError::Revoked)
        } else {
            Ok(())
        }
    }

    pub(crate) fn admit_completion(&self) -> bool {
        self.authorize_live().is_ok()
    }
}

impl fmt::Debug for AdapterSourceAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AdapterSourceAuthority([REDACTED])")
    }
}

fn decode_local(
    wire: LocalSourceAuthority,
    descriptor: Option<OwnedFd>,
) -> Result<(LocalScope, SourceResources), Status> {
    let form = LocalSourceForm::try_from(wire.form)
        .ok()
        .filter(|form| *form != LocalSourceForm::Unspecified)
        .ok_or_else(|| Status::invalid_argument("local source form is required"))?;
    let path = decode_path(wire.canonical_path, "local source path")?;
    wire.descriptor_ticket
        .as_deref()
        .filter(|ticket| valid_descriptor_ticket(ticket))
        .ok_or_else(|| Status::invalid_argument("local source descriptor ticket is required"))?;
    let descriptor = File::from(
        descriptor
            .ok_or_else(|| Status::failed_precondition("delegated local source is unavailable"))?,
    );
    let directory = form != LocalSourceForm::StandaloneFile;
    if !descriptor
        .metadata()
        .is_ok_and(|metadata| metadata.is_dir() == directory && (directory || metadata.is_file()))
    {
        return Err(Status::failed_precondition(
            "delegated local source changed before installation",
        ));
    }
    let descriptor = Arc::new(descriptor);
    let scope = match form {
        LocalSourceForm::StandaloneFile => {
            if !wire.canonical_metadata_path.is_empty() {
                return Err(Status::invalid_argument(
                    "standalone source carries metadata path",
                ));
            }
            if wire.sandbox_extension.is_some() {
                return Err(Status::invalid_argument(
                    "standalone source carries a sandbox extension",
                ));
            }
            LocalScope::StandaloneFile { path }
        }
        LocalSourceForm::TableRoot => {
            if !wire.canonical_metadata_path.is_empty() {
                return Err(Status::invalid_argument(
                    "table root source carries metadata path",
                ));
            }
            LocalScope::TableRoot {
                root: path,
                metadata: None,
            }
        }
        LocalSourceForm::TableRootWithMetadata => {
            let metadata = decode_path(wire.canonical_metadata_path, "metadata path")?;
            if metadata == path || !metadata.starts_with(&path) {
                return Err(Status::invalid_argument(
                    "metadata path is outside the table root",
                ));
            }
            let relative = metadata
                .strip_prefix(&path)
                .map_err(|_| Status::invalid_argument("metadata path is outside the table root"))?;
            local_tree::validate_relative(relative).map_err(|_| {
                Status::invalid_argument("metadata path is not a bounded table member")
            })?;
            LocalScope::TableRoot {
                root: path,
                metadata: Some(metadata),
            }
        }
        LocalSourceForm::Unspecified => unreachable!(),
    };
    let extension = if directory {
        match wire.sandbox_extension.as_deref() {
            Some(token) if valid_sandbox_extension(token) => {
                Some(SandboxExtension::consume(token).ok_or_else(|| {
                    Status::failed_precondition(
                        "delegated table source sandbox extension is unavailable",
                    )
                })?)
            }
            Some(_) => {
                return Err(Status::invalid_argument(
                    "delegated table source sandbox extension is invalid",
                ));
            }
            None if crate::sandbox::is_confined() => {
                return Err(Status::failed_precondition(
                    "delegated table source sandbox extension is required",
                ));
            }
            // The unconfined unit harness proves descriptor mechanics only.
            None => None,
        }
    } else {
        None
    };
    Ok((
        scope,
        SourceResources {
            descriptor: Some(descriptor),
            extension,
        },
    ))
}

/// Install a captured copy (ADR-0242) from its claimed descriptor. The Host
/// unlinked the copy before writing it and closed every writable alias before
/// delivery, so the received right must be a read-only regular file with no
/// name, exactly as long as the provenance states: a named local file cannot
/// pose as a copy, and the descriptor witness that every read checks starts
/// from this unchanging object. The provenance is validated in full.
fn decode_captured_copy(
    wire: CapturedCopySourceAuthority,
    descriptor: Option<OwnedFd>,
) -> Result<(CapturedCopyProvenance, SourceResources), Status> {
    wire.descriptor_ticket
        .as_deref()
        .filter(|ticket| valid_descriptor_ticket(ticket))
        .ok_or_else(|| Status::invalid_argument("captured copy descriptor ticket is required"))?;
    let provenance = CapturedCopyProvenance::from_wire(&wire).map_err(|error| {
        Status::invalid_argument(format!("captured copy {} is invalid", error.subject()))
    })?;
    let descriptor =
        File::from(descriptor.ok_or_else(|| {
            Status::failed_precondition("delegated captured copy is unavailable")
        })?);
    // SAFETY: F_GETFL only reads the status flags of this owned descriptor.
    let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err(Status::failed_precondition(
            "delegated captured copy must be read-only",
        ));
    }
    if !descriptor.metadata().is_ok_and(|metadata| {
        metadata.is_file() && metadata.nlink() == 0 && metadata.len() == provenance.size
    }) {
        return Err(Status::failed_precondition(
            "delegated captured copy is not the unnamed copy it states",
        ));
    }
    Ok((
        provenance,
        SourceResources {
            descriptor: Some(Arc::new(descriptor)),
            extension: None,
        },
    ))
}

fn decode_remote(wire: RemoteSourceAuthority) -> Result<RemoteScope, Status> {
    for (value, name) in [
        (wire.connection_id.as_deref(), "Connection id"),
        (wire.connection_revision.as_deref(), "Connection Revision"),
        (
            wire.credential_binding_id.as_deref(),
            "Credential Binding id",
        ),
        (wire.mount_id.as_deref(), "Mount id"),
    ] {
        if value.is_none_or(|value| !valid_wire_id(value, 96)) {
            return Err(Status::invalid_argument(format!("{name} is invalid")));
        }
    }
    validate_endpoint(wire.endpoint.as_ref())?;
    RemoteAddressing::try_from(wire.addressing)
        .ok()
        .filter(|value| *value != RemoteAddressing::Unspecified)
        .ok_or_else(|| Status::invalid_argument("remote addressing is required"))?;
    RemoteTransportSecurity::try_from(wire.transport)
        .ok()
        .filter(|value| *value != RemoteTransportSecurity::Unspecified)
        .ok_or_else(|| Status::invalid_argument("remote transport is required"))?;
    validate_region_binding(wire.region_binding.as_ref())?;
    if wire.bucket.as_deref().is_none_or(|value| {
        value.is_empty()
            || value.len() > MAX_REMOTE_LOCATION_BYTES
            || value.chars().any(forbidden_character)
    }) || wire
        .authorized_prefix
        .as_deref()
        .is_none_or(|value| !valid_remote_path(value, true))
        || wire
            .selected_key
            .as_deref()
            .is_none_or(|value| !valid_remote_path(value, true))
    {
        return Err(Status::invalid_argument(
            "remote source location is invalid",
        ));
    }
    let selection_kind = match RemoteSelectionKind::try_from(wire.selection_kind)
        .ok()
        .filter(|value| *value != RemoteSelectionKind::Unspecified)
        .ok_or_else(|| Status::invalid_argument("remote selection kind is required"))?
    {
        RemoteSelectionKind::Object => AdapterRemoteSelectionKind::Object,
        RemoteSelectionKind::Table => AdapterRemoteSelectionKind::Table,
        RemoteSelectionKind::Unspecified => unreachable!(),
    };
    if selection_kind == AdapterRemoteSelectionKind::Object
        && wire.selected_key.as_deref().is_none_or(str::is_empty)
    {
        return Err(Status::invalid_argument("remote object key is required"));
    }
    if scoped_remote_key(
        wire.authorized_prefix.as_deref().unwrap_or_default(),
        wire.selected_key.as_deref().unwrap_or_default(),
    )
    .is_none()
    {
        return Err(Status::invalid_argument(
            "remote source exceeds the location bound",
        ));
    }
    Ok(RemoteScope {
        wire,
        selection_kind,
    })
}

fn validate_endpoint(endpoint: Option<&RemoteEndpoint>) -> Result<(), Status> {
    match endpoint.and_then(|endpoint| endpoint.kind.as_ref()) {
        Some(remote_endpoint::Kind::AwsRegional(endpoint)) => {
            validate_text(endpoint.region.as_deref(), 128, "AWS region")
        }
        Some(remote_endpoint::Kind::Custom(endpoint)) => {
            validate_text(
                endpoint.base_url.as_deref(),
                MAX_REMOTE_ENDPOINT_BYTES,
                "custom endpoint",
            )?;
            validate_text(endpoint.signing_region.as_deref(), 128, "signing region")?;
            validate_text(
                endpoint.default_bucket_region.as_deref(),
                128,
                "default bucket region",
            )
        }
        None => Err(Status::invalid_argument("remote endpoint is required")),
    }
}

fn validate_region_binding(binding: Option<&RemoteRegionBinding>) -> Result<(), Status> {
    match binding.and_then(|binding| binding.kind.as_ref()) {
        Some(remote_region_binding::Kind::Fixed(fixed)) => {
            validate_text(fixed.region.as_deref(), 128, "fixed region")
        }
        Some(remote_region_binding::Kind::ConnectionDefault(_)) => Ok(()),
        None => Err(Status::invalid_argument(
            "remote region binding is required",
        )),
    }
}

fn validate_text(value: Option<&str>, maximum: usize, name: &str) -> Result<(), Status> {
    if value.is_none_or(|value| {
        value.is_empty() || value.len() > maximum || value.chars().any(forbidden_character)
    }) {
        Err(Status::invalid_argument(format!("{name} is invalid")))
    } else {
        Ok(())
    }
}

fn forbidden_character(character: char) -> bool {
    character <= '\u{001f}' || character == '\u{007f}'
}

fn valid_remote_path(value: &str, allow_empty: bool) -> bool {
    (allow_empty || !value.is_empty())
        && value.len() <= MAX_REMOTE_LOCATION_BYTES
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && !value.contains("://")
        && !value.contains(['\\', '%', '?', '#'])
        && !value.chars().any(forbidden_character)
        && (value.is_empty()
            || value
                .split('/')
                .all(|component| !component.is_empty() && component != "." && component != ".."))
}

fn scoped_remote_key(prefix: &str, relative: &str) -> Option<String> {
    let key = match (prefix.is_empty(), relative.is_empty()) {
        (true, true) => String::new(),
        (true, false) => relative.to_owned(),
        (false, true) => prefix.to_owned(),
        (false, false) => format!("{prefix}/{relative}"),
    };
    valid_remote_path(&key, true).then_some(key)
}

fn decode_path(bytes: Vec<u8>, name: &str) -> Result<PathBuf, Status> {
    if bytes.is_empty() || bytes.len() > MAX_SOURCE_PATH_BYTES || bytes.contains(&0) {
        return Err(Status::invalid_argument(format!("{name} is invalid")));
    }
    if bytes != b"/"
        && bytes
            .split(|byte| *byte == b'/')
            .skip(1)
            .any(|part| part.is_empty() || part == b"." || part == b"..")
    {
        return Err(Status::invalid_argument(format!("{name} is not canonical")));
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    if !path.is_absolute() {
        return Err(Status::invalid_argument(format!("{name} is not absolute")));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use prisena_format_plugin_contract::grpc_wire::{
        AwsRegionalEndpoint, ConnectionDefaultRegion, LocalSourceAuthority, RemoteAddressing,
        RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority,
        RemoteTransportSecurity, remote_endpoint, remote_region_binding, source_authority,
    };

    use super::*;

    /// A lane whose Host end delivers descriptors as the Host does.
    fn lane() -> (std::os::unix::net::UnixDatagram, DescriptorInbox) {
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        (host, DescriptorInbox::new(worker).unwrap())
    }

    /// The grant of `path` the Host would send, its descriptor delivered on
    /// `host` under a fresh ticket.
    fn local(
        host: &std::os::unix::net::UnixDatagram,
        reference: &str,
        form: LocalSourceForm,
        path: &Path,
        metadata: Option<&Path>,
    ) -> SourceAuthority {
        local_file(
            host,
            reference,
            form,
            path,
            metadata,
            &File::open(path).unwrap(),
        )
    }

    fn local_file(
        host: &std::os::unix::net::UnixDatagram,
        reference: &str,
        form: LocalSourceForm,
        path: &Path,
        metadata: Option<&Path>,
        opened: &File,
    ) -> SourceAuthority {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let ticket = format!("{:032x}", NEXT.fetch_add(1, Ordering::Relaxed));
        crate::descriptor_lane::tests::send(
            host,
            ticket.as_bytes(),
            &[std::os::fd::AsFd::as_fd(&opened)],
        );
        SourceAuthority {
            source_reference: Some(reference.into()),
            scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                form: form as i32,
                canonical_path: path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: metadata
                    .map(|path| path.as_os_str().as_bytes().to_vec())
                    .unwrap_or_default(),
                descriptor_ticket: Some(ticket),
                sandbox_extension: None,
            })),
        }
    }

    fn ticketed(mut grant: SourceAuthority, ticket: Option<String>) -> SourceAuthority {
        if let Some(source_authority::Scope::Local(local)) = grant.scope.as_mut() {
            local.descriptor_ticket = ticket;
        }
        grant
    }

    fn contents(file: &LocalSourceFile) -> Vec<u8> {
        use std::os::unix::fs::FileExt;
        let mut bytes = vec![0; 64];
        let read = file.descriptor().read_at(&mut bytes, 0).unwrap();
        bytes.truncate(read);
        bytes
    }

    #[cfg(target_os = "macos")]
    fn assert_descriptor_retirement(poison_resources: bool) {
        use std::os::fd::AsRawFd;

        fn lock(file: &File, command: libc::c_int, kind: libc::c_short) -> std::io::Result<()> {
            let mut region: libc::flock = unsafe { std::mem::zeroed() };
            region.l_type = kind as _;
            region.l_whence = libc::SEEK_SET as _;
            if unsafe { libc::fcntl(file.as_raw_fd(), command, &region) } < 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
        fn writer(path: &Path) -> std::io::Result<()> {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)?;
            lock(&file, libc::F_SETLK, libc::F_WRLCK)
        }
        fn blocked(path: &Path) {
            let error = writer(path).unwrap_err();
            assert!(matches!(
                error.raw_os_error(),
                Some(libc::EACCES | libc::EAGAIN)
            ));
        }

        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source");
        std::fs::write(&path, b"held source").unwrap();
        let source = AdapterSourceAuthority::decode(
            local(
                &host,
                "source-lease",
                LocalSourceForm::StandaloneFile,
                &path,
                None,
            ),
            &inbox,
        )
        .unwrap();
        let held = source.local_standalone_file().unwrap();
        // Darwin OFD shared locks are attached to this exact open description;
        // closing an unrelated descriptor in writer() cannot release the lease.
        lock(held.descriptor(), 90, libc::F_RDLCK).unwrap();
        let descriptor = Arc::downgrade(held.descriptor());
        blocked(&path);
        let stale_job_authority = source.clone();
        if poison_resources {
            let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _resources = source.inner.resources.lock().unwrap();
                panic!("controlled source resource poison");
            }));
            assert!(poisoned.is_err());
            assert!(source.inner.resources.is_poisoned());
        }
        source.release();
        source.release();
        assert_eq!(
            source.local_standalone_file().unwrap_err(),
            AdapterSourceAccessError::Released
        );
        assert_eq!(contents(&held), b"held source");
        blocked(&path);
        drop(held);
        assert!(descriptor.upgrade().is_none());
        writer(&path).unwrap();
        assert_eq!(
            stale_job_authority.authorize_live(),
            Err(AdapterSourceAccessError::Released)
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn release_retires_the_grant_descriptor_after_independent_file_holds_drain() {
        assert_descriptor_retirement(false);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn poisoned_resource_release_retires_the_grant_but_preserves_active_file_holds() {
        assert_descriptor_retirement(true);
    }

    fn remote(reference: &str, kind: RemoteSelectionKind, selected_key: &str) -> SourceAuthority {
        SourceAuthority {
            source_reference: Some(reference.into()),
            scope: Some(source_authority::Scope::Remote(Box::new(
                RemoteSourceAuthority {
                    connection_id: Some("connection-1".into()),
                    connection_revision: Some("revision-1".into()),
                    credential_binding_id: Some("binding-1".into()),
                    mount_id: Some("mount-1".into()),
                    endpoint: Some(RemoteEndpoint {
                        kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                            region: Some("us-east-1".into()),
                        })),
                    }),
                    addressing: RemoteAddressing::PathStyle as i32,
                    transport: RemoteTransportSecurity::HttpsSystemTrust as i32,
                    region_binding: Some(RemoteRegionBinding {
                        kind: Some(remote_region_binding::Kind::ConnectionDefault(
                            ConnectionDefaultRegion {},
                        )),
                    }),
                    bucket: Some("bucket".into()),
                    authorized_prefix: Some("tenant".into()),
                    selection_kind: kind as i32,
                    selected_key: Some(selected_key.into()),
                },
            ))),
        }
    }

    #[test]
    fn a_standalone_file_reads_its_delivered_descriptor_and_nothing_else() {
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("selected.parquet");
        std::fs::write(&file, b"selected").unwrap();
        let file = file.canonicalize().unwrap();
        let grant = local(
            &host,
            "source-1",
            LocalSourceForm::StandaloneFile,
            &file,
            None,
        );
        let source = AdapterSourceAuthority::decode(grant, &inbox).unwrap();
        let selected = source.local_standalone_file().unwrap();
        assert_eq!(selected.path(), file);
        assert_eq!(contents(&selected), b"selected");
        assert_eq!(
            source
                .open_local_table_member(Path::new("selected.parquet"))
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
    }

    #[test]
    fn a_lease_installation_checks_received_access_mode_and_static_byte_cap() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1,
        };
        let policy = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 8,
            absent_suffixes: vec![".wal".into()],
        };
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let path = root.join("selected.db");
        std::fs::write(&path, b"selected").unwrap();
        let source = AdapterSourceAuthority::decode(
            local(
                &host,
                "read-only",
                LocalSourceForm::StandaloneFile,
                &path,
                None,
            ),
            &inbox,
        )
        .unwrap();
        source
            .validate_file_read_lease_installation(&policy)
            .unwrap();
        let mut small = policy.clone();
        small.maximum_source_bytes = 7;
        assert_eq!(
            source
                .validate_file_read_lease_installation(&small)
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
        let writable = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let writable_source = AdapterSourceAuthority::decode(
            local_file(
                &host,
                "writable",
                LocalSourceForm::StandaloneFile,
                &path,
                None,
                &writable,
            ),
            &inbox,
        )
        .unwrap();
        assert_eq!(
            writable_source
                .validate_file_read_lease_installation(&policy)
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        let table = AdapterSourceAuthority::decode(
            local(&host, "table", LocalSourceForm::TableRoot, &root, None),
            &inbox,
        )
        .unwrap();
        assert_eq!(
            table
                .validate_file_read_lease_installation(&policy)
                .unwrap_err()
                .code(),
            tonic::Code::PermissionDenied
        );
        // Admission's nlink-one proof is not a new per-Job named-path rule.
        // The delivered object remains valid after rename-over unlinks it.
        std::fs::remove_file(&path).unwrap();
        source
            .validate_file_read_lease_installation(&policy)
            .unwrap();
        assert_eq!(
            contents(&source.local_standalone_file().unwrap()),
            b"selected"
        );
    }

    #[test]
    fn a_grant_needs_its_delivered_descriptor_of_the_kind_it_states() {
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let unknown = ticketed(
            local(&host, "source-4", LocalSourceForm::TableRoot, &root, None),
            Some(format!("{:032x}", u128::MAX)),
        );
        let untagged = ticketed(
            local(&host, "source-5", LocalSourceForm::TableRoot, &root, None),
            None,
        );
        // A directory delivered for a standalone file is refused.
        let mismatched = local(
            &host,
            "source-6",
            LocalSourceForm::StandaloneFile,
            &root,
            None,
        );
        for (grant, code) in [
            (unknown, tonic::Code::FailedPrecondition),
            (untagged, tonic::Code::InvalidArgument),
            (mismatched, tonic::Code::FailedPrecondition),
        ] {
            let refused =
                AdapterSourceAuthority::decode(grant, &inbox).expect_err("the grant is refused");
            assert_eq!(refused.code(), code);
        }
    }

    #[test]
    fn a_table_member_opens_below_its_root_and_never_through_a_link() {
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("table");
        std::fs::create_dir_all(root.join("year=2026")).unwrap();
        let metadata = root.join("metadata.json");
        std::fs::write(&metadata, b"metadata").unwrap();
        std::fs::write(root.join("year=2026/data.parquet"), b"member").unwrap();
        std::fs::write(directory.path().join("outside.parquet"), b"outside").unwrap();
        std::os::unix::fs::symlink("../outside.parquet", root.join("link.parquet")).unwrap();
        std::os::unix::fs::symlink("..", root.join("up")).unwrap();
        let root = root.canonicalize().unwrap();
        let metadata = metadata.canonicalize().unwrap();
        let grant = local(
            &host,
            "source-2",
            LocalSourceForm::TableRootWithMetadata,
            &root,
            Some(&metadata),
        );
        let source = AdapterSourceAuthority::decode(grant, &inbox).unwrap();
        assert_eq!(source.explicit_metadata_path(), Some(metadata.as_path()));
        assert_eq!(source.local_table_root_path(), Some(root.as_path()));
        assert_eq!(
            source.explicit_metadata_relative_path(),
            Some(Path::new("metadata.json"))
        );
        assert_eq!(
            source
                .local_table_relative_reference(&root.join("year=2026/data.parquet"))
                .unwrap(),
            Path::new("year=2026/data.parquet")
        );
        for refused in [
            root.as_path(),
            directory.path(),
            Path::new("../outside.parquet"),
            Path::new("year=2026//data.parquet"),
        ] {
            assert!(source.local_table_relative_reference(refused).is_err());
        }
        let stop = AdapterFailure::new("callerDeadline", "original");
        assert_eq!(
            source
                .open_local_table_member_checked(Path::new("year=2026/data.parquet"), || Err(
                    stop.clone()
                ))
                .unwrap_err(),
            stop
        );
        assert_eq!(
            source
                .open_local_table_member_checked(Path::new("missing"), || Ok(()))
                .unwrap_err()
                .code,
            "sourceTreeNotFound"
        );

        let member = source
            .open_local_table_member(Path::new("year=2026/data.parquet"))
            .unwrap();
        assert_eq!(contents(&member), b"member");
        assert_eq!(member.path(), root.join("year=2026/data.parquet"));
        for refused in [
            "../outside.parquet",
            "/etc/hosts",
            "./x/../data.parquet",
            "",
        ] {
            assert_eq!(
                source
                    .open_local_table_member(Path::new(refused))
                    .unwrap_err(),
                AdapterSourceAccessError::OutsideScope,
                "{refused}"
            );
        }
        // A link is never followed, and a member is a file.
        for linked in ["link.parquet", "up/outside.parquet", "year=2026"] {
            assert_eq!(
                source
                    .open_local_table_member(Path::new(linked))
                    .unwrap_err(),
                AdapterSourceAccessError::SourceChanged,
                "{linked}"
            );
        }
    }

    #[test]
    fn a_replaced_path_leaves_the_grant_on_its_object_and_revocation_closes_it() {
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("selected.parquet");
        std::fs::write(&file, b"selected").unwrap();
        let canonical = file.canonicalize().unwrap();
        let grant = local(
            &host,
            "source-3",
            LocalSourceForm::StandaloneFile,
            &canonical,
            None,
        );
        let source = AdapterSourceAuthority::decode(grant, &inbox).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", &file).unwrap();
        // The path names something else now; the grant still reads the
        // object the Host opened, never the path.
        let selected = source.local_standalone_file().unwrap();
        assert_eq!(contents(&selected), b"selected");
        source.install_revocation();
        assert_eq!(
            source.local_standalone_file().unwrap_err(),
            AdapterSourceAccessError::Revoked
        );
    }

    #[test]
    fn remote_object_and_table_scopes_do_not_widen_at_component_boundaries() {
        let object = AdapterSourceAuthority::decode(
            remote(
                "source-object",
                RemoteSelectionKind::Object,
                "table/data.parquet",
            ),
            &DescriptorInbox::default(),
        )
        .unwrap();
        assert_eq!(
            object.authorize_remote_key("table/data.parquet").unwrap(),
            "tenant/table/data.parquet"
        );
        assert_eq!(
            object
                .authorize_remote_key("table/data.parquet.sidecar")
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );

        let table = AdapterSourceAuthority::decode(
            remote("source-table", RemoteSelectionKind::Table, "table"),
            &DescriptorInbox::default(),
        )
        .unwrap();
        assert_eq!(table.authorize_remote_key("table").unwrap(), "tenant/table");
        assert_eq!(
            table.authorize_remote_key("table/data.parquet").unwrap(),
            "tenant/table/data.parquet"
        );
        assert_eq!(
            table
                .authorize_remote_key("table-copy/data.parquet")
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            table
                .authorize_remote_key("../table/data.parquet")
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
    }

    fn table_source(path: &Path) -> AdapterSourceAuthority {
        let (host, inbox) = lane();
        AdapterSourceAuthority::decode(
            local(
                &host,
                "table-source",
                LocalSourceForm::TableRoot,
                &path.canonicalize().unwrap(),
                None,
            ),
            &inbox,
        )
        .unwrap()
    }

    #[test]
    fn table_listing_is_complete_sorted_and_exactly_bounded() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("abc"), b"abc").unwrap();
        std::fs::write(root.path().join("z"), b"z").unwrap();
        std::fs::create_dir(root.path().join("dir")).unwrap();
        let source = table_source(root.path());
        let listing = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits::default(),
                || Ok(()),
            )
            .unwrap();
        assert_eq!(
            listing
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["abc", "dir", "z"]
        );
        assert_eq!(listing.raw_entries, 5); // Dot entries pay work, not retention.
        assert_eq!(listing.entries[0].kind, crate::LocalSourceEntryKind::File);
        assert_eq!(listing.entries[0].witness.length, 3);
        assert_eq!(
            listing.entries[1].kind,
            crate::LocalSourceEntryKind::Directory
        );
        let exact = LocalSourceTreeLimits {
            raw_entries: listing.raw_entries,
            retained_bytes: listing.retained_bytes,
            ..LocalSourceTreeLimits::default()
        };
        assert_eq!(
            source
                .list_local_table_directory(LocalSourceDirectory::Root, exact, || Ok(()))
                .unwrap(),
            listing
        );
        let entry_error = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits {
                    raw_entries: listing.raw_entries - 1,
                    ..exact
                },
                || Ok(()),
            )
            .unwrap_err();
        assert_eq!(entry_error.code, "sourceTreeEntryLimit");
        let byte_error = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits {
                    retained_bytes: listing.retained_bytes - 1,
                    ..exact
                },
                || Ok(()),
            )
            .unwrap_err();
        assert_eq!(byte_error.code, "sourceTreeByteLimit");
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits {
                        name_bytes: 3,
                        ..exact
                    },
                    || Ok(())
                )
                .unwrap(),
            listing
        );
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits {
                        name_bytes: 2,
                        ..exact
                    },
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceTreeNameLimit"
        );
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits {
                        raw_entries: 16_385,
                        ..exact
                    },
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceTreeInvalidPolicy"
        );
    }

    #[test]
    fn raw_relative_spellings_and_exact_source_reference_limits_are_checked() {
        use std::os::unix::ffi::OsStringExt;
        for invalid in [
            "",
            "/absolute",
            "./file",
            "file/",
            "a//b",
            "a/./b",
            "a/../b",
            "nul\0file",
        ] {
            assert_eq!(
                local_tree::validate_relative(Path::new(invalid))
                    .unwrap_err()
                    .code,
                "sourceOutsideScope",
                "{invalid:?}"
            );
        }
        assert_eq!(
            local_tree::validate_relative(Path::new(&OsString::from_vec(vec![0xff])))
                .unwrap_err()
                .code,
            "sourceOutsideScope"
        );
        assert!(local_tree::validate_relative(Path::new(&"a".repeat(255))).is_ok());
        assert_eq!(
            local_tree::validate_relative(Path::new(&"a".repeat(256)))
                .unwrap_err()
                .code,
            "sourceTreeNameLimit"
        );
        assert!(local_tree::validate_relative(Path::new(&vec!["a"; 32].join("/"))).is_ok());
        assert_eq!(
            local_tree::validate_relative(Path::new(&vec!["a"; 33].join("/")))
                .unwrap_err()
                .code,
            "sourceTreeDepthLimit"
        );
        let mut parts = vec!["a".repeat(127); 32];
        parts[31].push('a');
        let exact = parts.join("/");
        assert_eq!(exact.len(), 4096);
        assert!(local_tree::validate_relative(Path::new(&exact)).is_ok());
        assert_eq!(
            local_tree::validate_relative(Path::new(&(exact + "a")))
                .unwrap_err()
                .code,
            "sourceTreePathLimit"
        );
    }

    #[test]
    fn listing_depth_counts_the_entry_and_never_normalizes_its_directory() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("a/b")).unwrap();
        std::fs::write(root.path().join("a/b/c"), b"c").unwrap();
        let source = table_source(root.path());
        let exact = LocalSourceTreeLimits {
            depth: 3,
            ..LocalSourceTreeLimits::default()
        };
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Descendant(Path::new("a/b")),
                    exact,
                    || Ok(())
                )
                .unwrap()
                .entries[0]
                .name,
            "c"
        );
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Descendant(Path::new("a/b")),
                    LocalSourceTreeLimits { depth: 2, ..exact },
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceTreeDepthLimit"
        );
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Descendant(Path::new("a/./b")),
                    exact,
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceOutsideScope"
        );
    }

    #[test]
    fn directory_readers_have_independent_enumeration_offsets() {
        let root = tempfile::tempdir().unwrap();
        for index in 0..64 {
            std::fs::write(root.path().join(format!("file-{index:02}")), b"x").unwrap();
        }
        let source = table_source(root.path());
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let workers = (0..2)
            .map(|_| {
                let source = source.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    source
                        .list_local_table_directory(
                            LocalSourceDirectory::Root,
                            LocalSourceTreeLimits::default(),
                            || Ok(()),
                        )
                        .unwrap()
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        let mut listings = workers.into_iter().map(|worker| worker.join().unwrap());
        let first = listings.next().unwrap();
        assert_eq!(first.entries.len(), 64);
        assert_eq!(first, listings.next().unwrap());
    }

    #[test]
    fn listing_preserves_checkpoint_failures_and_fences_source_release() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("file"), b"x").unwrap();
        let source = table_source(root.path());
        let mut checkpoints = 0;
        let canceled = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits::default(),
                || {
                    checkpoints += 1;
                    if checkpoints == 7 {
                        Err(AdapterFailure::new("canceled", "sentinelJob"))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap_err();
        assert_eq!(
            (canceled.code.as_str(), canceled.subject.as_str()),
            ("canceled", "sentinelJob")
        );
        let mut checkpoints = 0;
        let released = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits::default(),
                || {
                    checkpoints += 1;
                    if checkpoints == 7 {
                        source.release();
                    }
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(released.code, "sourceReleased");
        source.release(); // Idempotent even while this clone remains retained.
        assert_eq!(
            source
                .open_local_table_member(Path::new("file"))
                .unwrap_err(),
            AdapterSourceAccessError::Released
        );
    }

    #[test]
    fn directory_changes_are_not_published_as_a_complete_listing() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("file"), b"x").unwrap();
        let source = table_source(root.path());
        let mut checkpoints = 0;
        let failure = source
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits::default(),
                || {
                    checkpoints += 1;
                    if checkpoints == 5 {
                        std::fs::write(root.path().join("late"), b"x").unwrap();
                    }
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(failure.code, "sourceChanged");
    }

    #[test]
    fn listing_distinguishes_missing_from_denied_and_refuses_special_files() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let source = table_source(root.path());
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Descendant(Path::new("missing")),
                    LocalSourceTreeLimits::default(),
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceTreeNotFound"
        );
        let denied = root.path().join("denied");
        std::fs::create_dir(&denied).unwrap();
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(
                source
                    .list_local_table_directory(
                        LocalSourceDirectory::Descendant(Path::new("denied")),
                        LocalSourceTreeLimits::default(),
                        || Ok(())
                    )
                    .unwrap_err()
                    .code,
                "sourceUnavailable"
            );
        }
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink("denied", root.path().join("link")).unwrap();
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits::default(),
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceChanged"
        );
        std::fs::remove_file(root.path().join("link")).unwrap();
        let fifo = std::ffi::CString::new(root.path().join("fifo").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let (sender, receiver) = std::sync::mpsc::channel();
        let other = source.clone();
        let reader = std::thread::spawn(move || {
            sender
                .send(other.open_local_table_member(Path::new("fifo")))
                .unwrap()
        });
        assert_eq!(
            receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .expect("FIFO open must not block")
                .unwrap_err(),
            AdapterSourceAccessError::SourceChanged
        );
        reader.join().unwrap();
        assert_eq!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits::default(),
                    || Ok(())
                )
                .unwrap_err()
                .code,
            "sourceChanged"
        );
        std::fs::remove_file(root.path().join("fifo")).unwrap();
        let _socket = std::os::unix::net::UnixDatagram::bind(root.path().join("socket")).unwrap();
        assert!(
            source
                .list_local_table_directory(
                    LocalSourceDirectory::Root,
                    LocalSourceTreeLimits::default(),
                    || Ok(())
                )
                .is_err()
        );
    }

    #[test]
    fn source_extension_shape_and_system_refusals_are_sanitized_before_installation() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        let (host, inbox) = lane();
        for (form, path, token) in [
            (
                LocalSourceForm::StandaloneFile,
                file.as_path(),
                "secret-sentinel",
            ),
            (
                LocalSourceForm::TableRoot,
                root.path(),
                "bad\0token sentinel",
            ),
            (LocalSourceForm::TableRoot, root.path(), ""),
            (LocalSourceForm::TableRoot, root.path(), "secret-sentinel"),
        ] {
            let mut grant = local(
                &host,
                "token-test",
                form,
                &path.canonicalize().unwrap(),
                None,
            );
            if let Some(source_authority::Scope::Local(local)) = grant.scope.as_mut() {
                local.sandbox_extension = Some(token.to_owned());
            }
            let error = AdapterSourceAuthority::decode(grant, &inbox).unwrap_err();
            assert!(!error.to_string().contains("sentinel"));
            assert!(matches!(
                error.code(),
                tonic::Code::InvalidArgument | tonic::Code::FailedPrecondition
            ));
        }
    }
    fn table_grant_from_held(
        host: &std::os::unix::net::UnixDatagram,
        inbox: &DescriptorInbox,
        file: &File,
        reference: &str,
        root: &Path,
        metadata: Option<&Path>,
    ) -> AdapterSourceAuthority {
        let form = if metadata.is_some() {
            LocalSourceForm::TableRootWithMetadata
        } else {
            LocalSourceForm::TableRoot
        };
        AdapterSourceAuthority::decode(
            local_file(host, reference, form, root, metadata, file),
            inbox,
        )
        .unwrap()
    }
    fn held_inode_count(metadata: &std::fs::Metadata) -> usize {
        let id = (metadata.dev(), metadata.ino());
        std::fs::read_dir("/dev/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str()?.parse::<libc::c_int>().ok())
            .filter_map(|fd| {
                let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
                // SAFETY: fstat borrows the enumerated descriptor and writes stat on success.
                // A descriptor closed during enumeration is skipped; none is owned or closed.
                if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0 {
                    // SAFETY: successful fstat initialized the complete stat value.
                    Some(unsafe { stat.assume_init() })
                } else {
                    None
                }
            })
            .filter(|stat| stat.st_dev == id.0 as libc::dev_t && stat.st_ino == id.1 as libc::ino_t)
            .count()
    }
    /// The provenance of a copy of `size` bytes, as an SFTP capture states it.
    fn provenance(size: u64) -> CapturedCopyProvenance {
        use prisena_format_plugin_contract::captured_copy::{
            CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime,
            CapturedCopyProtocol, CapturedCopyTimePrecision,
        };
        CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Sftp,
            endpoint_display: "sftp://files.example.test:22".into(),
            path_display: "sftp://files.example.test:22/data/orders.parquet".into(),
            size,
            content_sha256: [0x5a; 32],
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: 1_793_000_100_000,
            capture_completed_unix_millis: 1_793_000_100_250,
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::OpenHandleAgreed,
                CapturedCopyCheck::EndOfFileAtSize,
            ],
            length_basis: CapturedCopyLengthBasis::Exact,
        }
    }

    /// A copy the way the Host leaves it before delivery: written through a
    /// writable descriptor that is then closed, read through a read-only twin
    /// whose name is already gone.
    fn unnamed_copy(bytes: &[u8]) -> File {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("copy");
        std::fs::write(&path, bytes).unwrap();
        let copy = File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(copy.metadata().unwrap().nlink(), 0);
        copy
    }

    /// The grant of `opened` the Host would send, its descriptor delivered
    /// on `host` under a fresh ticket.
    fn captured(
        host: &std::os::unix::net::UnixDatagram,
        reference: &str,
        opened: &File,
        provenance: &CapturedCopyProvenance,
    ) -> SourceAuthority {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let ticket = format!("c{:031x}", NEXT.fetch_add(1, Ordering::Relaxed));
        crate::descriptor_lane::tests::send(
            host,
            ticket.as_bytes(),
            &[std::os::fd::AsFd::as_fd(opened)],
        );
        let mut wire = provenance.to_wire().unwrap();
        wire.descriptor_ticket = Some(ticket);
        SourceAuthority {
            source_reference: Some(reference.into()),
            scope: Some(source_authority::Scope::CapturedCopy(Box::new(wire))),
        }
    }

    fn copy_ticket(grant: &SourceAuthority) -> String {
        let Some(source_authority::Scope::CapturedCopy(copy)) = grant.scope.as_ref() else {
            panic!("captured copy grant");
        };
        copy.descriptor_ticket.clone().unwrap()
    }

    #[test]
    fn a_captured_copy_reads_its_unnamed_descriptor_and_names_no_local_path() {
        let (host, inbox) = lane();
        let copy = unnamed_copy(b"copied bytes");
        let stated = provenance(12);
        let source =
            AdapterSourceAuthority::decode(captured(&host, "source-copy", &copy, &stated), &inbox)
                .unwrap();
        assert!(source.is_captured_copy());
        assert!(!source.is_remote());
        let (file, provenance) = source.captured_copy_file().unwrap();
        assert_eq!(contents(&file), b"copied bytes");
        assert_eq!(provenance, stated);
        assert_eq!(
            provenance.content_revision(),
            format!("sha256:{}", "5a".repeat(32))
        );
        // No local name: the server path is provenance, never a local path.
        assert_eq!(file.path(), Path::new(""));
        assert_eq!(format!("{file:?}"), "LocalSourceFile([REDACTED])");
        assert_eq!(source.local_form(), None);
        assert_eq!(source.connection_revision(), None);
        assert_eq!(source.credential_binding_id(), None);
        assert!(source.remote_binding().is_none());
        assert!(source.local_table_root_path().is_none());
        assert_eq!(
            source.local_standalone_file().unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            source
                .open_local_table_member(Path::new("orders.parquet"))
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            source
                .authorize_remote_key("data/orders.parquet")
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            source.require_same_local_table_target(&source).unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        // A local file grant is not a captured copy either.
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("local.parquet");
        std::fs::write(&path, b"local").unwrap();
        let local = AdapterSourceAuthority::decode(
            local(
                &host,
                "source-local",
                LocalSourceForm::StandaloneFile,
                &path.canonicalize().unwrap(),
                None,
            ),
            &inbox,
        )
        .unwrap();
        assert!(!local.is_captured_copy());
        assert_eq!(
            local.captured_copy_file().unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
    }

    #[test]
    fn a_captured_copy_refuses_a_named_writable_or_misstated_descriptor() {
        let (host, inbox) = lane();
        let directory = tempfile::tempdir().unwrap();
        // A named local file cannot pose as a captured copy.
        let named_path = directory.path().join("named.parquet");
        std::fs::write(&named_path, b"named").unwrap();
        let named = File::open(&named_path).unwrap();
        // A writable alias would let the copy change during its Session.
        let writable_path = directory.path().join("writable");
        std::fs::write(&writable_path, b"writable").unwrap();
        let writable = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&writable_path)
            .unwrap();
        std::fs::remove_file(&writable_path).unwrap();
        let directory_descriptor = File::open(directory.path()).unwrap();
        let copy = unnamed_copy(b"twelve bytes");
        for (opened, stated, refused) in [
            (&named, provenance(5), "named"),
            (&writable, provenance(8), "writable"),
            (&directory_descriptor, provenance(0), "directory"),
            (&copy, provenance(11), "short"),
            (&copy, provenance(13), "long"),
        ] {
            let error = AdapterSourceAuthority::decode(
                captured(&host, "source-refused", opened, &stated),
                &inbox,
            )
            .expect_err(refused);
            assert_eq!(error.code(), tonic::Code::FailedPrecondition, "{refused}");
        }
        let unknown = {
            let mut grant = captured(&host, "source-unknown", &copy, &provenance(12));
            if let Some(source_authority::Scope::CapturedCopy(wire)) = grant.scope.as_mut() {
                wire.descriptor_ticket = Some(format!("{:032x}", u128::MAX));
            }
            grant
        };
        let untagged = {
            let mut grant = captured(&host, "source-untagged", &copy, &provenance(12));
            if let Some(source_authority::Scope::CapturedCopy(wire)) = grant.scope.as_mut() {
                wire.descriptor_ticket = None;
            }
            grant
        };
        let misstated = {
            let mut grant = captured(&host, "source-misstated", &copy, &provenance(12));
            if let Some(source_authority::Scope::CapturedCopy(wire)) = grant.scope.as_mut() {
                wire.endpoint_display = Some("sftp://user-sentinel@files.example.test:22".into());
            }
            grant
        };
        for (grant, code) in [
            (unknown, tonic::Code::FailedPrecondition),
            (untagged, tonic::Code::InvalidArgument),
            (misstated, tonic::Code::InvalidArgument),
        ] {
            let error = AdapterSourceAuthority::decode(grant, &inbox).unwrap_err();
            assert_eq!(error.code(), code);
            assert!(!error.message().contains("sentinel"));
        }
        // The same unnamed, read-only, exactly sized copy is admitted.
        AdapterSourceAuthority::decode(
            captured(&host, "source-admitted", &copy, &provenance(12)),
            &inbox,
        )
        .unwrap();
    }

    #[test]
    fn a_captured_copy_descriptor_is_claimed_once_by_its_ticket() {
        let (host, inbox) = lane();
        let copy = unnamed_copy(b"once");
        let grant = captured(&host, "source-once", &copy, &provenance(4));
        let replay = SourceAuthority {
            source_reference: Some("source-replay".into()),
            ..grant.clone()
        };
        assert_eq!(copy_ticket(&grant), copy_ticket(&replay));
        AdapterSourceAuthority::decode(grant, &inbox).unwrap();
        assert_eq!(
            AdapterSourceAuthority::decode(replay, &inbox)
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
    }

    #[test]
    fn a_released_captured_copy_is_unreadable_once_its_held_reads_drain() {
        let (host, inbox) = lane();
        let copy = unnamed_copy(b"held copy");
        let identity = copy.metadata().unwrap();
        let source = AdapterSourceAuthority::decode(
            captured(&host, "source-release", &copy, &provenance(9)),
            &inbox,
        )
        .unwrap();
        // Only the grant and this test's own twin hold the unnamed object.
        drop(copy);
        assert_eq!(held_inode_count(&identity), 1);
        let (held, _) = source.captured_copy_file().unwrap();
        let descriptor = Arc::downgrade(held.descriptor());
        let stale_job_authority = source.clone();
        source.release();
        source.release();
        assert_eq!(
            source.captured_copy_file().unwrap_err(),
            AdapterSourceAccessError::Released
        );
        assert_eq!(
            stale_job_authority.captured_copy_file().unwrap_err(),
            AdapterSourceAccessError::Released
        );
        // An already issued read keeps its exact object until it drops.
        assert_eq!(contents(&held), b"held copy");
        assert_eq!(held_inode_count(&identity), 1);
        drop(held);
        assert!(descriptor.upgrade().is_none());
        assert_eq!(held_inode_count(&identity), 0);
    }

    #[test]
    fn held_inode_count_tracks_real_directory_fds_and_ignores_another_inode() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let metadata = std::fs::metadata(root.path()).unwrap();
        let other_metadata = std::fs::metadata(other.path()).unwrap();
        let unrelated = File::open(other.path()).unwrap();
        assert_eq!(held_inode_count(&metadata), 0);
        let original = File::open(root.path()).unwrap();
        assert_eq!(held_inode_count(&metadata), 1);
        let duplicate = original.try_clone().unwrap();
        assert_eq!(held_inode_count(&metadata), 2);
        drop(original);
        assert_eq!(held_inode_count(&metadata), 1);
        drop(duplicate);
        assert_eq!(held_inode_count(&metadata), 0);
        assert_eq!(held_inode_count(&other_metadata), 1);
        drop(unrelated);
        assert_eq!(held_inode_count(&other_metadata), 0);
    }
    #[test]
    fn current_table_binding_accepts_same_and_duplicated_held_directory_without_member_opens() {
        let (host, inbox) = lane();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let selected = root.join("selected.json");
        std::fs::write(&selected, b"real selected fixture").unwrap();
        let root_file = File::open(&root).unwrap();
        let duplicated = root_file.try_clone().unwrap();
        let original = table_grant_from_held(
            &host,
            &inbox,
            &root_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        let delegated = table_grant_from_held(
            &host,
            &inbox,
            &duplicated,
            "binding-source",
            &root,
            Some(&selected),
        );
        let root_metadata = root_file.metadata().unwrap();
        let member_metadata = std::fs::metadata(&selected).unwrap();
        let before = held_inode_count(&root_metadata);
        assert_eq!(held_inode_count(&member_metadata), 0);
        assert_eq!(
            original.require_same_local_table_target(&original.clone()),
            Ok(())
        );
        assert_eq!(original.require_same_local_table_target(&delegated), Ok(()));
        assert_eq!(held_inode_count(&root_metadata), before);
        assert_eq!(held_inode_count(&member_metadata), 0);
    }
    #[test]
    fn current_table_binding_rejects_renamed_replaced_root_wrong_selection_reference_and_expired_grants()
     {
        let (host, inbox) = lane();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("table");
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let selected = root.join("selected.json");
        let other = root.join("other.json");
        std::fs::write(&selected, b"old selected").unwrap();
        std::fs::write(&other, b"other selected").unwrap();
        let original_file = File::open(&root).unwrap();
        let original = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        let wrong_ref = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "other-reference",
            &root,
            Some(&selected),
        );
        let wrong_selected = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "binding-source",
            &root,
            Some(&other),
        );
        let wrong_form =
            table_grant_from_held(&host, &inbox, &original_file, "binding-source", &root, None);
        let released = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        let revoked = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        released.release();
        revoked.inner.revoked.store(true, Ordering::Release);
        let moved = temp.path().join("old-table");
        std::fs::rename(&root, &moved).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(&selected, b"new selected").unwrap();
        let new_file = File::open(&root).unwrap();
        let replaced = table_grant_from_held(
            &host,
            &inbox,
            &new_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        let old_metadata = original_file.metadata().unwrap();
        let new_metadata = new_file.metadata().unwrap();
        let old_member = std::fs::metadata(moved.join("selected.json")).unwrap();
        let new_member = std::fs::metadata(&selected).unwrap();
        let before = (
            held_inode_count(&old_metadata),
            held_inode_count(&new_metadata),
        );
        for (delegated, expected) in [
            (&wrong_ref, AdapterSourceAccessError::OutsideScope),
            (&wrong_selected, AdapterSourceAccessError::OutsideScope),
            (&wrong_form, AdapterSourceAccessError::OutsideScope),
            (&released, AdapterSourceAccessError::Released),
            (&revoked, AdapterSourceAccessError::Revoked),
            (&replaced, AdapterSourceAccessError::SourceChanged),
        ] {
            assert_eq!(
                original.require_same_local_table_target(delegated),
                Err(expected)
            );
            assert_eq!(
                (
                    held_inode_count(&old_metadata),
                    held_inode_count(&new_metadata)
                ),
                before
            );
            assert_eq!(
                (held_inode_count(&old_member), held_inode_count(&new_member)),
                (0, 0)
            );
        }
        // Rename alone preserves this original target when a fresh delegation
        // actually names the held original FD, regardless of its display label.
        let original_again = table_grant_from_held(
            &host,
            &inbox,
            &original_file,
            "binding-source",
            &root,
            Some(&selected),
        );
        assert_eq!(
            original.require_same_local_table_target(&original_again),
            Ok(())
        );
        // Retiring the real resource owner closes its root FD even while an
        // authority clone survives. Binding cannot lend that released resource.
        let stale = original_again.clone();
        let before_release = held_inode_count(&old_metadata);
        original_again.release();
        assert_eq!(held_inode_count(&old_metadata), before_release - 1);
        assert_eq!(
            original.require_same_local_table_target(&stale),
            Err(AdapterSourceAccessError::Released)
        );
        assert_eq!(held_inode_count(&old_metadata), before_release - 1);
    }
    #[test]
    fn current_table_binding_does_not_retain_grant_descriptors_past_release() {
        let (host, inbox) = lane();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let root_file = File::open(&root).unwrap();
        let metadata = root_file.metadata().unwrap();
        let baseline = held_inode_count(&metadata);
        let original =
            table_grant_from_held(&host, &inbox, &root_file, "released-binding", &root, None);
        let current =
            table_grant_from_held(&host, &inbox, &root_file, "released-binding", &root, None);
        let stale_original = original.clone();
        let stale_current = current.clone();
        assert_eq!(held_inode_count(&metadata), baseline + 2);
        assert_eq!(original.require_same_local_table_target(&current), Ok(()));
        assert_eq!(held_inode_count(&metadata), baseline + 2);
        original.release();
        current.release();
        assert_eq!(held_inode_count(&metadata), baseline);
        assert_eq!(
            stale_original.require_same_local_table_target(&stale_current),
            Err(AdapterSourceAccessError::Released)
        );
        assert_eq!(held_inode_count(&metadata), baseline);
    }
}

#[cfg(test)]
#[path = "source_tree_native_tests.rs"]
mod source_tree_native_tests;
