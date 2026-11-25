use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    LocalSourceAuthority, LocalSourceForm, RemoteRangeSourceAuthority, SourceAuthority,
    source_authority,
};
use prisena_format_plugin_contract::{MAX_SOURCE_PATH_BYTES, OperationDeclarationV1};
use prisena_format_plugin_host::{issue_read_only_extension, open_without_links};

#[cfg(any(feature = "sftp", feature = "ftps"))]
use crate::captured_copy::{CopyIntent, SealedCapture, copy_failure};
use crate::{SelectedHostError, SelectedHostErrorCode, range_job::RangeBinding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalSourceSelection<'a> {
    StandaloneFile(&'a Path),
    TableRoot(&'a Path),
    TableRootWithMetadata { root: &'a Path, metadata: &'a Path },
}

#[derive(Clone)]
pub(crate) struct DelegatedSource {
    wire: SourceAuthority,
    range: Option<Arc<RangeBinding>>,
    local_candidate: Option<Arc<prisena_format_plugin_host::root_handle::HeldCandidate>>,
    // Last-Drop payment follows every accepted source/Session alias.
    browser_owner: Option<Arc<dyn Send + Sync>>,
    #[cfg(any(feature = "sftp", feature = "ftps"))]
    copy: Option<Arc<CopyAuthority>>,
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
pub(crate) struct CopyAuthority {
    pub intent: Arc<CopyIntent>,
    pub provenance: prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance,
    pub(crate) delivery: std::sync::Mutex<CopyWorkerOwner>,
    quota: std::sync::Mutex<Option<CopyLease>>,
    descriptor: std::sync::Mutex<Option<File>>,
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
pub(crate) enum CopyWorkerOwner {
    Opening,
    Publishing {
        open_request: String,
        session: String,
    },
    Session(String),
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
struct CopyLease {
    // Drop the witness descriptor before returning its disk reservation.
    witness: File,
    _quota: Arc<dyn Send + Sync>,
}

#[cfg(any(feature = "sftp", feature = "ftps"))]
impl CopyAuthority {
    pub(crate) fn quota_live(&self) -> bool {
        self.quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(crate) fn release_quota_if_drained(&self) -> bool {
        let mut quota = self
            .quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(lease) = quota.as_ref() {
            if rustix::fs::flock(
                &lease.witness,
                rustix::fs::FlockOperation::NonBlockingLockExclusive,
            )
            .is_err()
            {
                return false;
            }
            quota.take();
        }
        true
    }

    pub(crate) fn withdraw_descriptor(&self) {
        self.descriptor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}

/// An Open's inseparable local descriptor and native control grant.
pub(crate) struct PreparedLocalGrant {
    descriptor: PreparedLocalDescriptor,
    wire: SourceAuthority,
}

pub(crate) enum PreparedLocalDescriptor {
    Plain(File),
    Leased(Box<prisena_format_plugin_host::FileReadLease>),
}

impl PreparedLocalGrant {
    #[cfg(test)]
    pub(crate) fn descriptor(&self) -> &File {
        match &self.descriptor {
            PreparedLocalDescriptor::Plain(file) => file,
            PreparedLocalDescriptor::Leased(_) => {
                panic!("plain-descriptor test helper used with a lease")
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn into_wire(mut self, ticket: String) -> SourceAuthority {
        if let Some(source_authority::Scope::Local(local)) = self.wire.scope.as_mut() {
            local.descriptor_ticket = Some(ticket);
        }
        self.wire
    }

    /// Keep the descriptor local until the prepared Job is actually submitted.
    pub(crate) fn into_parts(self) -> (SourceAuthority, PreparedLocalDescriptor) {
        (self.wire, self.descriptor)
    }
}

impl fmt::Debug for PreparedLocalGrant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedLocalGrant([REDACTED])")
    }
}

impl DelegatedSource {
    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn captured_copy(
        reference: String,
        capture: SealedCapture,
        intent: Arc<CopyIntent>,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&reference)?;
        let same_inode = capture
            .file
            .descriptor
            .metadata()
            .ok()
            .zip(capture.file.release_witness.metadata().ok())
            .is_some_and(|(read, witness)| {
                read.dev() == witness.dev() && read.ino() == witness.ino()
            });
        if capture.file.size != capture.provenance.size
            || capture.file.sha256 != capture.provenance.content_sha256
            || !same_inode
            || !prisena_format_plugin_host::captured_copy_descriptor_is_delivery_ready(
                &capture.file.descriptor,
                capture.file.size,
            )
            || !matches!(
                rustix::fs::flock(
                    &capture.file.release_witness,
                    rustix::fs::FlockOperation::NonBlockingLockExclusive
                ),
                Err(rustix::io::Errno::WOULDBLOCK)
            )
        {
            return Err(copy_failure("protocol"));
        }
        let wire = capture
            .provenance
            .to_wire()
            .map_err(|_| copy_failure("protocol"))?;
        Ok(Self {
            wire: SourceAuthority {
                source_reference: Some(reference),
                scope: Some(source_authority::Scope::CapturedCopy(Box::new(wire))),
            },
            range: None,
            local_candidate: None,
            browser_owner: None,
            copy: Some(Arc::new(CopyAuthority {
                intent,
                provenance: capture.provenance,
                delivery: std::sync::Mutex::new(CopyWorkerOwner::Opening),
                quota: std::sync::Mutex::new(Some(CopyLease {
                    witness: capture.file.release_witness,
                    _quota: capture.file.quota,
                })),
                descriptor: std::sync::Mutex::new(Some(capture.file.descriptor)),
            })),
        })
    }

    #[cfg(any(feature = "sftp", feature = "ftps"))]
    pub(crate) fn copy_authority(&self) -> Option<&Arc<CopyAuthority>> {
        self.copy.as_ref()
    }

    pub(crate) fn is_native_local(&self) -> bool {
        matches!(self.wire.scope, Some(source_authority::Scope::Local(_)))
    }

    pub(crate) fn remote_range(
        source_reference: String,
        bound: Arc<RangeBinding>,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&source_reference)?;
        Ok(Self {
            wire: SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::RemoteRange(
                    RemoteRangeSourceAuthority {},
                )),
            },
            range: Some(bound),
            local_candidate: None,
            browser_owner: None,
            #[cfg(any(feature = "sftp", feature = "ftps"))]
            copy: None,
        })
    }

    pub(crate) fn range_binding(&self) -> Option<&Arc<RangeBinding>> {
        self.range.as_ref()
    }

    pub(crate) fn range_wire(&self) -> Option<SourceAuthority> {
        self.range.as_ref().map(|_| self.wire.clone())
    }

    pub(crate) fn with_browser_owner(mut self, owner: Arc<dyn Send + Sync>) -> Self {
        self.browser_owner = Some(owner);
        self
    }

    pub(crate) fn local(
        source_reference: String,
        selection: LocalSourceSelection<'_>,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&source_reference)?;
        let local = match selection {
            LocalSourceSelection::StandaloneFile(path) => LocalSourceAuthority {
                form: LocalSourceForm::StandaloneFile as i32,
                canonical_path: canonical_exact(path, false)?,
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            },
            LocalSourceSelection::TableRoot(path) => LocalSourceAuthority {
                form: LocalSourceForm::TableRoot as i32,
                canonical_path: canonical_exact(path, true)?,
                canonical_metadata_path: Vec::new(),
                descriptor_ticket: None,
                sandbox_extension: None,
            },
            LocalSourceSelection::TableRootWithMetadata { root, metadata } => {
                let canonical_root = canonical_exact_path(root, true)?;
                let canonical_metadata = canonical_exact_path(metadata, false)?;
                if canonical_metadata == canonical_root
                    || !canonical_metadata.starts_with(&canonical_root)
                {
                    return Err(authority_error("metadata-path"));
                }
                LocalSourceAuthority {
                    form: LocalSourceForm::TableRootWithMetadata as i32,
                    canonical_path: encode_path(&canonical_root)?,
                    canonical_metadata_path: encode_path(&canonical_metadata)?,
                    descriptor_ticket: None,
                    sandbox_extension: None,
                }
            }
        };
        Ok(Self {
            wire: SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::Local(local)),
            },
            range: None,
            local_candidate: None,
            browser_owner: None,
            #[cfg(any(feature = "sftp", feature = "ftps"))]
            copy: None,
        })
    }

    pub(crate) fn local_held(
        source_reference: String,
        candidate: Arc<prisena_format_plugin_host::root_handle::HeldCandidate>,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&source_reference)?;
        if candidate.is_recognition_only() {
            return Err(authority_error("recognition-candidate-not-openable"));
        }
        candidate
            .open()
            .map_err(|_| authority_error("browser-entry-changed"))?;
        Ok(Self {
            wire: SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                    form: if candidate.is_directory() {
                        LocalSourceForm::TableRoot
                    } else {
                        LocalSourceForm::StandaloneFile
                    } as i32,
                    canonical_path: encode_path(&candidate.display_path())?,
                    canonical_metadata_path: Vec::new(),
                    descriptor_ticket: None,
                    sandbox_extension: None,
                })),
            },
            range: None,
            local_candidate: Some(candidate),
            browser_owner: None,
            #[cfg(any(feature = "sftp", feature = "ftps"))]
            copy: None,
        })
    }

    /// A Host-captured copy of one SFTP or FTPS file (ADR-0242), from its
    /// sealed delivery and the fence of its retained capture authority. The
    /// Worker receives the twin as a Submit-owned right and no credential,
    /// pin, user name, connection authority or local path.
    ///
    /// The twin leaves at most once: the first Open dispatch whose
    /// declaration admits a copy takes it while the fence holds, every alias
    /// then refuses, a refused fence frees it, and dropping the last alias
    /// closes it. A copy is never reopened under a fresh reference: Copy
    /// Again captures anew. The fence must name the endpoint the copy was
    /// read from.
    pub(crate) fn source_reference(&self) -> &str {
        self.wire
            .source_reference
            .as_deref()
            .expect("validated source reference")
    }

    /// The same authority under a freshly minted reference, for a later Open
    /// that reuses an attached Session's source: Open Latest Revision and
    /// member opens never share an Opening identity with the Session they
    /// came from.
    pub(crate) fn with_reference(
        mut self,
        source_reference: String,
    ) -> Result<Self, SelectedHostError> {
        #[cfg(any(feature = "sftp", feature = "ftps"))]
        if self.copy.is_some() {
            return Err(copy_failure("connectionChanged"));
        }
        require_reference(&source_reference)?;
        self.wire.source_reference = Some(source_reference);
        self.range = self.range.as_ref().map(|source| source.new_opening());
        Ok(self)
    }

    /// Prepare a local Open grant once at dispatch. Standalone files carry
    /// only their descriptor; a table additionally receives read-only subtree
    /// authority bound to this exact no-follow root descriptor (ADR-0189).
    #[cfg(test)]
    pub(crate) fn prepare_local_grant(
        &self,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        self.prepare_local_grant_with_policy(None, Instant::now() + Duration::from_secs(60))
    }

    /// Prepare an Open's source grant once at dispatch, against the exact
    /// Open declaration it will be submitted under.
    pub(crate) fn prepare_open_grant(
        &self,
        declaration: &OperationDeclarationV1,
        deadline: Instant,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        #[cfg(any(feature = "sftp", feature = "ftps"))]
        if let Some(copy) = &self.copy {
            use prisena_format_plugin_contract::OperationAuthorityKindV1;
            if declaration.local_file_read_lease.is_some()
                || !declaration
                    .required_authority
                    .contains(&OperationAuthorityKindV1::CapturedCopyRead)
            {
                return Err(copy_failure("unsupportedPath"));
            }
            copy.intent.current()?;
            let descriptor = copy
                .descriptor
                .lock()
                .map_err(|_| copy_failure("protocol"))?
                .take()
                .ok_or_else(|| copy_failure("canceled"))?;
            return Ok(Some(PreparedLocalGrant {
                descriptor: PreparedLocalDescriptor::Plain(descriptor),
                wire: self.wire.clone(),
            }));
        }
        self.prepare_local_grant_with_policy(declaration.local_file_read_lease.as_ref(), deadline)
    }

    fn prepare_local_grant_with_policy(
        &self,
        policy: Option<&prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
        deadline: Instant,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        self.prepare_local_grant_with_policy_and_issuer(policy, deadline, issue_read_only_extension)
    }

    #[cfg(test)]
    fn prepare_local_grant_with_issuer(
        &self,
        issue: impl FnOnce(&Path) -> std::io::Result<String>,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        self.prepare_local_grant_with_policy_and_issuer(
            None,
            Instant::now() + Duration::from_secs(60),
            issue,
        )
    }

    fn prepare_local_grant_with_policy_and_issuer(
        &self,
        policy: Option<&prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
        deadline: Instant,
        issue: impl FnOnce(&Path) -> std::io::Result<String>,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        let Some(source_authority::Scope::Local(local)) = self.wire.scope.as_ref() else {
            if policy.is_some() {
                return Err(authority_error("file-read-lease-source"));
            }
            return Ok(None);
        };
        if local.descriptor_ticket.is_some() || local.sandbox_extension.is_some() {
            return Err(authority_error("local-source"));
        }
        let form =
            LocalSourceForm::try_from(local.form).map_err(|_| authority_error("local-source"))?;
        let directory = match form {
            LocalSourceForm::StandaloneFile => false,
            LocalSourceForm::TableRoot | LocalSourceForm::TableRootWithMetadata => true,
            LocalSourceForm::Unspecified => return Err(authority_error("local-source")),
        };
        let path = Path::new(OsStr::from_bytes(&local.canonical_path));
        let descriptor = match policy {
            Some(policy) if !directory => {
                let policy =
                    prisena_format_plugin_host::FileReadLeasePolicy::from_declaration(policy)
                        .map_err(|error| {
                            SelectedHostError::from(
                                prisena_format_plugin_host::WorkerConnectionError::FileReadLease(
                                    error.kind,
                                ),
                            )
                        })?;
                PreparedLocalDescriptor::Leased(Box::new(
                    (match &self.local_candidate {
                        Some(candidate) => candidate.file_read_lease(&policy, deadline),
                        None => {
                            prisena_format_plugin_host::FileReadLease::open(path, &policy, deadline)
                        }
                    })
                    .map_err(|error| {
                        SelectedHostError::from(
                            prisena_format_plugin_host::WorkerConnectionError::FileReadLease(
                                error.kind,
                            ),
                        )
                    })?,
                ))
            }
            Some(_) => return Err(authority_error("file-read-lease-source")),
            None => PreparedLocalDescriptor::Plain(
                match &self.local_candidate {
                    Some(candidate) => candidate.open(),
                    None => open_without_links(path, directory),
                }
                .map_err(|_| authority_error("local-source"))?,
            ),
        };
        let mut wire = self.wire.clone();
        if directory {
            let witness = match &descriptor {
                PreparedLocalDescriptor::Plain(file) => file.metadata(),
                PreparedLocalDescriptor::Leased(_) => {
                    return Err(authority_error("file-read-lease-source"));
                }
            }
            .map_err(|_| authority_error("local-source"))?;
            ensure_same_root(path, &witness)?;
            let token = issue(path).map_err(|_| authority_error("source-read-extension"))?;
            ensure_same_root(path, &witness)?;
            if !prisena_format_plugin_contract::grpc::valid_sandbox_extension(&token) {
                return Err(authority_error("source-read-extension"));
            }
            let Some(source_authority::Scope::Local(local)) = wire.scope.as_mut() else {
                return Err(authority_error("local-source"));
            };
            local.sandbox_extension = Some(token);
        }
        Ok(Some(PreparedLocalGrant { descriptor, wire }))
    }
}

/// No-follow traversal on both sides of issuance ties the path-only macOS
/// issuer to the descriptor sent on SCM_RIGHTS. This cannot make those three
/// separate syscalls atomic against an arbitrary concurrent rename.
fn ensure_same_root(path: &Path, expected: &fs::Metadata) -> Result<(), SelectedHostError> {
    let observed = open_without_links(path, true)
        .and_then(|file| file.metadata())
        .map_err(|_| authority_error("source-root-changed"))?;
    if !observed.is_dir() || observed.dev() != expected.dev() || observed.ino() != expected.ino() {
        return Err(authority_error("source-root-changed"));
    }
    Ok(())
}

impl fmt::Debug for DelegatedSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DelegatedSource([REDACTED])")
    }
}

fn canonical_exact(path: &Path, directory: bool) -> Result<Vec<u8>, SelectedHostError> {
    encode_path(&canonical_exact_path(path, directory)?)
}

fn canonical_exact_path(path: &Path, directory: bool) -> Result<PathBuf, SelectedHostError> {
    if !directory {
        return prisena_format_plugin_host::open_selected_standalone_file(path)
            .map(|(canonical, _)| canonical)
            .map_err(|_| authority_error("local-source"));
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| authority_error("local-source"))?;
    if metadata.file_type().is_symlink()
        || directory != metadata.is_dir()
        || (!directory && !metadata.is_file())
    {
        return Err(authority_error("local-source"));
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| authority_error("local-source"))?;
    let canonical_metadata =
        fs::symlink_metadata(&canonical).map_err(|_| authority_error("local-source"))?;
    if canonical_metadata.file_type().is_symlink()
        || directory != canonical_metadata.is_dir()
        || (!directory && !canonical_metadata.is_file())
    {
        return Err(authority_error("local-source"));
    }
    Ok(canonical)
}

fn encode_path(path: &Path) -> Result<Vec<u8>, SelectedHostError> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_SOURCE_PATH_BYTES || bytes.contains(&0) {
        return Err(authority_error("local-source-path"));
    }
    Ok(bytes.to_vec())
}

fn require_reference(reference: &str) -> Result<(), SelectedHostError> {
    valid_wire_id(reference, 96)
        .then_some(())
        .ok_or_else(|| authority_error("source-reference"))
}

fn authority_error(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_source(root: &Path) -> DelegatedSource {
        DelegatedSource::local("source-table".into(), LocalSourceSelection::TableRoot(root))
            .unwrap()
    }

    #[test]
    fn cr2_descriptor_relative_file_lease_preserves_policy_and_revision_fences() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1,
        };
        use prisena_format_plugin_host::root_handle::{CandidateWitness, LocalRecord, RootHandle};
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        fs::create_dir_all(&base).unwrap();
        let tree = tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap();
        fs::write(tree.path().join("data.db"), b"database").unwrap();
        let root = RootHandle::open(tree.path()).unwrap();
        let directory = root.open_directory(Path::new("")).unwrap();
        let mut stream = directory.stream().unwrap();
        stream.refill().unwrap();
        let LocalRecord::Entry(entry) = stream.pop().unwrap().unwrap() else {
            panic!("entry");
        };
        let candidate = root
            .observed_candidate(
                &directory.witness(),
                Path::new("data.db"),
                CandidateWitness {
                    identity: entry.identity.unwrap(),
                    directory: false,
                    size: entry.size,
                    modified: entry.modified,
                },
            )
            .unwrap();
        let parent = root
            .recognition_parent(&directory.witness(), Arc::new(()))
            .unwrap();
        let recognition = parent
            .observed_candidate(
                &directory.witness(),
                Path::new("data.db"),
                CandidateWitness {
                    identity: entry.identity.unwrap(),
                    directory: false,
                    size: entry.size,
                    modified: entry.modified,
                },
            )
            .unwrap();
        recognition.finish_recognition().unwrap();
        assert!(
            DelegatedSource::local_held("recognition-only".into(), Arc::new(recognition)).is_err()
        );
        let source =
            DelegatedSource::local_held("source-held".into(), Arc::new(candidate)).unwrap();
        let mut policy = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: vec![".wal".into()],
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let grant = source
            .prepare_local_grant_with_policy(Some(&policy), deadline)
            .unwrap()
            .unwrap();
        let (_, descriptor) = grant.into_parts();
        assert!(matches!(descriptor, PreparedLocalDescriptor::Leased(_)));
        policy.maximum_source_bytes = 1;
        assert!(
            source
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
        policy.maximum_source_bytes = 1024;
        fs::write(tree.path().join("data.db.wal"), b"wal").unwrap();
        assert!(
            source
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
        fs::remove_file(tree.path().join("data.db.wal")).unwrap();
        fs::rename(tree.path().join("data.db"), tree.path().join("original.db")).unwrap();
        fs::write(tree.path().join("data.db"), b"database").unwrap();
        assert!(
            source
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
    }

    #[test]
    fn local_dispatch_couples_the_exact_root_descriptor_wire_and_read_token() {
        let directory = tempfile::tempdir().unwrap();
        let canonical = directory.path().canonicalize().unwrap();
        let source = table_source(&canonical);
        let prepared = source
            .prepare_local_grant_with_issuer(|path| {
                assert_eq!(path, canonical);
                Ok("dummy read 列 %2F#?".into())
            })
            .unwrap()
            .unwrap();
        let metadata = prepared.descriptor().metadata().unwrap();
        assert_eq!(metadata.ino(), fs::metadata(&canonical).unwrap().ino());
        assert!(metadata.is_dir());
        assert_eq!(format!("{prepared:?}"), "PreparedLocalGrant([REDACTED])");
        let wire = prepared.into_wire("a".repeat(32));
        let Some(source_authority::Scope::Local(local)) = wire.scope else {
            panic!("prepared local grant");
        };
        assert_eq!(
            local.sandbox_extension.as_deref(),
            Some("dummy read 列 %2F#?")
        );
        assert_eq!(
            local.descriptor_ticket.as_deref(),
            Some("a".repeat(32).as_str())
        );
        let Some(source_authority::Scope::Local(original)) = source.wire.clone().scope else {
            panic!("retained accepted source");
        };
        assert!(original.sandbox_extension.is_none());
        assert!(original.descriptor_ticket.is_none());
    }

    #[test]
    fn standalone_dispatch_never_issues_or_carries_a_table_extension() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("file.parquet");
        fs::write(&path, b"fixture").unwrap();
        let mut source = DelegatedSource::local(
            "source-file".into(),
            LocalSourceSelection::StandaloneFile(&path),
        )
        .unwrap();
        let prepared = source
            .prepare_local_grant_with_issuer(|_| {
                panic!("standalone dispatch must not issue a token")
            })
            .unwrap()
            .unwrap();
        assert!(prepared.descriptor().metadata().unwrap().is_file());
        let Some(source_authority::Scope::Local(local)) = prepared.into_wire("a".repeat(32)).scope
        else {
            panic!("standalone grant");
        };
        assert!(local.sandbox_extension.is_none());
        if let Some(source_authority::Scope::Local(local)) = source.wire.scope.as_mut() {
            local.sandbox_extension = Some("unexpected-native-token".into());
        }
        assert!(source.prepare_local_grant().is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn leased_dispatch_preserves_the_basename_and_reopen_acquires_fresh_admission() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1,
        };
        use prisena_format_plugin_host::FileReadLeaseErrorKind;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let path = root.join("selected.db");
        fs::write(&path, b"selected").unwrap();
        let source = DelegatedSource::local(
            "source-file".into(),
            LocalSourceSelection::StandaloneFile(&path),
        )
        .unwrap();
        let policy = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: vec![".wal".into()],
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let prepared = source
            .prepare_local_grant_with_policy_and_issuer(Some(&policy), deadline, |_| {
                panic!("standalone must not issue a parent extension")
            })
            .unwrap()
            .unwrap();
        let (wire, descriptor) = prepared.into_parts();
        let Some(source_authority::Scope::Local(local)) = wire.scope else {
            panic!("local fixture")
        };
        assert_eq!(local.canonical_path, path.as_os_str().as_bytes());
        assert!(local.sandbox_extension.is_none());
        let PreparedLocalDescriptor::Leased(lease) = descriptor else {
            panic!("real lease required")
        };
        fs::rename(&path, root.join("old.db")).unwrap();
        fs::write(&path, b"replacement").unwrap();
        assert_eq!(
            lease.into_file(deadline).unwrap_err().kind,
            FileReadLeaseErrorKind::SourceChanged
        );
        let reopened = source.with_reference("source-latest".into()).unwrap();
        fs::write(root.join("selected.db.wal"), b"recovery").unwrap();
        assert!(
            reopened
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
        fs::remove_file(root.join("selected.db.wal")).unwrap();
        let (_, descriptor) = reopened
            .prepare_local_grant_with_policy(Some(&policy), deadline)
            .unwrap()
            .unwrap()
            .into_parts();
        let PreparedLocalDescriptor::Leased(lease) = descriptor else {
            panic!("fresh lease required")
        };
        assert_eq!(lease.metadata().len(), 11);
        drop(lease);
        fs::hard_link(&path, root.join("hard-link.db")).unwrap();
        assert!(
            reopened
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
        assert!(
            table_source(&root)
                .prepare_local_grant_with_policy(Some(&policy), deadline)
                .is_err()
        );
    }

    #[test]
    fn root_replacement_during_token_issue_refuses_the_entire_grant() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("table");
        fs::create_dir(&root).unwrap();
        let source = table_source(&root);
        let failure = source
            .prepare_local_grant_with_issuer(|path| {
                fs::rename(path, directory.path().join("parked"))?;
                fs::create_dir(path)?;
                Ok("dummy-read-capability".into())
            })
            .unwrap_err();
        assert_eq!(failure.subject, "source-root-changed");
        assert!(!format!("{failure:?}").contains("dummy-read-capability"));
    }

    #[test]
    fn symlink_replacement_and_platform_errors_never_publish_a_token() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("table");
        let outside = directory.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        let source = table_source(&root);
        let failure = source
            .prepare_local_grant_with_issuer(|path| {
                fs::rename(path, directory.path().join("parked"))?;
                std::os::unix::fs::symlink(&outside, path)?;
                Ok("dummy-read-capability".into())
            })
            .unwrap_err();
        assert_eq!(failure.subject, "source-root-changed");
        let source = table_source(&outside);
        let failure = source
            .prepare_local_grant_with_issuer(|_| {
                Err(std::io::Error::other("platform-error-secret-sentinel"))
            })
            .unwrap_err();
        assert_eq!(failure.subject, "source-read-extension");
        assert!(!format!("{failure:?}").contains("platform-error-secret-sentinel"));
        assert!(
            source
                .prepare_local_grant_with_issuer(|_| Ok("embedded\0nul".into()))
                .is_err()
        );
    }

    #[test]
    fn explicit_metadata_cannot_expand_the_accepted_table_root() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("table");
        fs::create_dir(&root).unwrap();
        let outside = directory.path().join("outside.metadata.json");
        fs::write(&outside, b"{}").unwrap();
        assert!(
            DelegatedSource::local(
                "source-table".into(),
                LocalSourceSelection::TableRootWithMetadata {
                    root: &root,
                    metadata: &outside
                },
            )
            .is_err()
        );
    }
}
