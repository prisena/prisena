use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;
use std::time::UNIX_EPOCH;

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AwsRegionalEndpoint, CapturedCopySourceAuthority, ConnectionDefaultRegion, CredentialKind,
    CredentialMaterial, CustomEndpoint, FixedRegion, LocalSourceAuthority, LocalSourceForm,
    RemoteAddressing, RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind,
    RemoteSourceAuthority, RemoteTransportSecurity, SourceAuthority, remote_endpoint,
    remote_region_binding, source_authority,
};
use prisena_format_plugin_contract::{
    MAX_REMOTE_LOCATION_BYTES, MAX_SOURCE_PATH_BYTES, OperationAuthorityKindV1, OperationClassV1,
    OperationDeclarationV1,
};
use prisena_format_plugin_host::{
    captured_copy_descriptor_is_delivery_ready, issue_read_only_extension, open_without_links,
};

use crate::application_settings::{
    Addressing, ConnectionEndpoint, RegionBinding, TransportSecurity,
};
use crate::captured_copy::{
    CaptureAuthorityState, CapturedCopyDelivery, CapturedCopyDeliveryFence,
};
use crate::connection_registry::{
    AccessLease, AccessLeaseError, RemoteCredentialMaterial, SessionAccessIntent,
    SessionSourceAuthority,
};
use crate::{SelectedHostError, SelectedHostErrorCode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalSourceSelection<'a> {
    StandaloneFile(&'a Path),
    TableRoot(&'a Path),
    TableRootWithMetadata { root: &'a Path, metadata: &'a Path },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemoteSourceSelection {
    Object { relative_key: String },
    Table { relative_root: String },
}

#[derive(Clone)]
pub(crate) struct DelegatedSource {
    description: SourceDescription,
    remote: Option<Arc<SessionSourceAuthority>>,
    local_candidate: Option<Arc<prisena_format_plugin_host::root_handle::HeldCandidate>>,
    // A captured copy's read-only twin and delivery fence (ADR-0242), shared
    // by every alias of the accepted source.
    captured_copy: Option<Arc<CapturedCopyHold>>,
    // Last-Drop payment follows every accepted source/Session alias.
    browser_owner: Option<Arc<dyn Send + Sync>>,
}

/// A retained Reader source owns its one immutable, originally paid native
/// witness. Cloning a Session/source must not clone a protobuf grant or keep
/// the initial Open's operation account alive. Each Job prepares its own grant.
#[derive(Clone)]
enum SourceDescription {
    Ordinary(SourceAuthority),
    Reader(crate::hdfs_reader_export::HdfsRetainedSourceOwner),
}

pub(crate) struct ResolvedCredential {
    pub(crate) material: CredentialMaterial,
}

/// A captured copy's twin until its one dispatch takes it, and the fence its
/// delivery must pass. Host-only: neither reaches the private wire.
struct CapturedCopyHold {
    twin: Mutex<Option<File>>,
    fence: CapturedCopyDeliveryFence,
}

impl CapturedCopyHold {
    /// The twin, once; `None` after its dispatch took it or a refused fence
    /// freed it.
    fn take(&self) -> Option<File> {
        self.twin
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Delivery requires the retained capture authority to be current and
    /// unrevoked (ADR-0242 item 3). A refusal frees the copy at once: it
    /// will never be delivered.
    fn require_current(&self) -> Result<(), SelectedHostError> {
        let refusal = match self.fence.state() {
            CaptureAuthorityState::Current => return Ok(()),
            CaptureAuthorityState::Revoked => "connection-revoked",
            CaptureAuthorityState::Changed => "connection-changed",
        };
        drop(self.take());
        Err(SelectedHostError::new(
            SelectedHostErrorCode::PermissionDenied,
            refusal,
        ))
    }
}

/// One dispatch's inseparable descriptor and native control grant: a local
/// source's, or a captured copy's (ADR-0242). The token is never retained on
/// the accepted source or minted again for Session Jobs.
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
    // Exhaustive source graph for source-issued native record copies. Only
    // this retained Reader variant clones existing paid controls, no DTO.
    pub(crate) fn native_reader_clone_is_shallow(&self) -> bool {
        let Self {
            description,
            remote,
            local_candidate,
            captured_copy,
            browser_owner,
        } = self;
        matches!(description, SourceDescription::Reader(_))
            && remote.is_none()
            && local_candidate.is_none()
            && captured_copy.is_none()
            && browser_owner.is_none()
    }

    pub(crate) fn reader(source: crate::hdfs_reader_export::HdfsRetainedSourceOwner) -> Self {
        Self {
            description: SourceDescription::Reader(source),
            remote: None,
            local_candidate: None,
            captured_copy: None,
            browser_owner: None,
        }
    }

    pub(crate) fn retained_reader(
        &self,
    ) -> Option<&crate::hdfs_reader_export::HdfsRetainedSourceOwner> {
        match &self.description {
            SourceDescription::Reader(source) => Some(source),
            SourceDescription::Ordinary(_) => None,
        }
    }

    fn ordinary(&self) -> Result<&SourceAuthority, SelectedHostError> {
        match &self.description {
            SourceDescription::Ordinary(wire) => Ok(wire),
            SourceDescription::Reader(_) => Err(authority_error("reader-operation-grant-required")),
        }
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
            description: SourceDescription::Ordinary(SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::Local(local)),
            }),
            remote: None,
            local_candidate: None,
            captured_copy: None,
            browser_owner: None,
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
            description: SourceDescription::Ordinary(SourceAuthority {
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
            }),
            remote: None,
            local_candidate: Some(candidate),
            captured_copy: None,
            browser_owner: None,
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
    pub(crate) fn captured_copy(
        source_reference: String,
        delivery: CapturedCopyDelivery,
        fence: CapturedCopyDeliveryFence,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&source_reference)?;
        if fence.retained().endpoint != delivery.provenance().endpoint_display {
            return Err(authority_error("captured-copy-authority"));
        }
        let wire = delivery
            .provenance()
            .to_wire()
            .map_err(|_| authority_error("captured-copy-provenance"))?;
        let (twin, _) = delivery.into_parts();
        Ok(Self {
            description: SourceDescription::Ordinary(SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::CapturedCopy(Box::new(wire))),
            }),
            remote: None,
            local_candidate: None,
            captured_copy: Some(Arc::new(CapturedCopyHold {
                twin: Mutex::new(Some(twin)),
                fence,
            })),
            browser_owner: None,
        })
    }

    /// Whether a captured copy may still be delivered (ADR-0242 item 3), for
    /// the Open Copy dispatch's other delivery points (installing the
    /// Opening, submitting its prepared Job). A refusal frees a twin still in
    /// its slot; a prepared Job's twin closes when the caller drops that Job.
    /// Any other source passes.
    pub(crate) fn captured_copy_delivery_current(&self) -> Result<(), SelectedHostError> {
        match &self.captured_copy {
            Some(hold) => hold.require_current(),
            None => Ok(()),
        }
    }

    pub(crate) fn remote(
        source_reference: String,
        authority: Arc<SessionSourceAuthority>,
        selection: RemoteSourceSelection,
    ) -> Result<Self, SelectedHostError> {
        require_reference(&source_reference)?;
        authority
            .authorize_binding()
            .map_err(|_| authority_error("remote-source"))?;
        let binding = authority.remote_binding();
        let (selection_kind, selected_key) = match selection {
            RemoteSourceSelection::Object { relative_key } => {
                if relative_key.is_empty() {
                    return Err(authority_error("remote-object"));
                }
                (RemoteSelectionKind::Object, relative_key)
            }
            RemoteSourceSelection::Table { relative_root } => {
                (RemoteSelectionKind::Table, relative_root)
            }
        };
        if !valid_remote_path(&selected_key, selection_kind == RemoteSelectionKind::Table)
            || !valid_remote_path(&binding.prefix, true)
            || scoped_remote_key(&binding.prefix, &selected_key).is_none()
        {
            return Err(authority_error("remote-selection"));
        }
        let endpoint = match binding.endpoint {
            ConnectionEndpoint::AwsRegional { region } => RemoteEndpoint {
                kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                    region: Some(region),
                })),
            },
            ConnectionEndpoint::Custom {
                base_url,
                signing_region,
                default_bucket_region,
            } => RemoteEndpoint {
                kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                    base_url: Some(base_url),
                    signing_region: Some(signing_region),
                    default_bucket_region: Some(default_bucket_region),
                })),
            },
        };
        let addressing = match binding.addressing {
            Addressing::PathStyle => RemoteAddressing::PathStyle,
            Addressing::VirtualHostedStyle => RemoteAddressing::VirtualHostedStyle,
        };
        let transport = match binding.transport {
            TransportSecurity::HttpsSystemTrust => RemoteTransportSecurity::HttpsSystemTrust,
            TransportSecurity::HttpCleartext => RemoteTransportSecurity::HttpCleartext,
        };
        let region_binding = match binding.region_binding {
            RegionBinding::Fixed { region } => RemoteRegionBinding {
                kind: Some(remote_region_binding::Kind::Fixed(FixedRegion {
                    region: Some(region),
                })),
            },
            RegionBinding::ConnectionDefault => RemoteRegionBinding {
                kind: Some(remote_region_binding::Kind::ConnectionDefault(
                    ConnectionDefaultRegion {},
                )),
            },
        };
        let remote = RemoteSourceAuthority {
            connection_id: Some(binding.connection_id),
            connection_revision: Some(binding.connection_revision),
            credential_binding_id: Some(binding.credential_binding_id),
            mount_id: Some(binding.mount_id),
            endpoint: Some(endpoint),
            addressing: addressing as i32,
            transport: transport as i32,
            region_binding: Some(region_binding),
            bucket: Some(binding.bucket),
            authorized_prefix: Some(binding.prefix),
            selection_kind: selection_kind as i32,
            selected_key: Some(selected_key),
        };
        Ok(Self {
            description: SourceDescription::Ordinary(SourceAuthority {
                source_reference: Some(source_reference),
                scope: Some(source_authority::Scope::Remote(Box::new(remote))),
            }),
            remote: Some(authority),
            local_candidate: None,
            captured_copy: None,
            browser_owner: None,
        })
    }

    pub(crate) fn source_reference(&self) -> &str {
        match &self.description {
            SourceDescription::Ordinary(wire) => wire
                .source_reference
                .as_deref()
                .expect("validated source reference"),
            SourceDescription::Reader(source) => source.source_reference(),
        }
    }

    /// The same authority under a freshly minted reference, for a later Open
    /// that reuses an attached Session's source: Open Latest Revision and
    /// member opens never share an Opening identity with the Session they
    /// came from.
    pub(crate) fn with_reference(
        mut self,
        source_reference: String,
    ) -> Result<Self, SelectedHostError> {
        // A captured copy is delivered once; Open Latest and Copy Again
        // capture anew under the retained authority (ADR-0242 item 3).
        if self.captured_copy.is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "captured-copy-recapture-required",
            ));
        }
        require_reference(&source_reference)?;
        let SourceDescription::Ordinary(wire) = &mut self.description else {
            return Err(authority_error("reader-fresh-observation-required"));
        };
        wire.source_reference = Some(source_reference);
        Ok(self)
    }

    pub(crate) fn connection_revision(&self) -> Option<&str> {
        match &self.description {
            SourceDescription::Reader(source) => {
                Some(&source.observation().identity().connection_revision)
            }
            SourceDescription::Ordinary(wire) => match wire.scope.as_ref() {
                Some(source_authority::Scope::Remote(remote)) => {
                    remote.connection_revision.as_deref()
                }
                _ => None,
            },
        }
    }

    pub(crate) fn wire(&self) -> Result<SourceAuthority, SelectedHostError> {
        self.ordinary().cloned()
    }

    /// Prepare a local Open grant once at dispatch. Standalone files carry
    /// only their descriptor; a table additionally receives read-only subtree
    /// authority bound to this exact no-follow root descriptor (ADR-0189). A
    /// captured copy hands over its read-only twin, once (ADR-0242).
    #[cfg(test)]
    pub(crate) fn prepare_local_grant(
        &self,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        self.prepare_local_grant_with_policy(None, Instant::now() + Duration::from_secs(60))
    }

    /// Prepare an Open's source grant once at dispatch, against the exact
    /// Open declaration it will be submitted under. A captured copy is
    /// checked against that declaration, then its delivery fence, before the
    /// twin leaves its slot (ADR-0242 items 1 and 3).
    pub(crate) fn prepare_open_grant(
        &self,
        declaration: &OperationDeclarationV1,
        deadline: Instant,
    ) -> Result<Option<PreparedLocalGrant>, SelectedHostError> {
        if let Some(source_authority::Scope::CapturedCopy(copy)) = self.ordinary()?.scope.as_ref() {
            return self
                .prepare_captured_copy_grant(copy, declaration)
                .map(Some);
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
        if self.captured_copy.is_some() {
            // Only an Open's declaration admits a copy (`prepare_open_grant`).
            return Err(authority_error("captured-copy-declaration"));
        }
        let Some(source_authority::Scope::Local(local)) = self.ordinary()?.scope.as_ref() else {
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
        let mut wire = self.ordinary()?.clone();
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

    /// Take the copy's twin for its one dispatch, in this order: the Open
    /// must declare captured copies (and no file read lease, which belongs to
    /// a local file) or the twin stays in its slot; the fence must hold or
    /// the copy is freed; then the twin, if still there, must still be the
    /// stated copy.
    fn prepare_captured_copy_grant(
        &self,
        copy: &CapturedCopySourceAuthority,
        declaration: &OperationDeclarationV1,
    ) -> Result<PreparedLocalGrant, SelectedHostError> {
        let hold = self
            .captured_copy
            .as_ref()
            .ok_or_else(|| authority_error("captured-copy"))?;
        if copy.descriptor_ticket.is_some() {
            return Err(authority_error("captured-copy"));
        }
        if declaration.class != OperationClassV1::Open
            || !declaration
                .required_authority
                .contains(&OperationAuthorityKindV1::CapturedCopyRead)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "captured-copy-undeclared",
            ));
        }
        if declaration.local_file_read_lease.is_some() {
            return Err(authority_error("file-read-lease-source"));
        }
        hold.require_current()?;
        let twin = hold.take().ok_or_else(|| {
            SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "captured-copy-delivered",
            )
        })?;
        // A twin that no longer is the stated copy closes here, undelivered.
        if !captured_copy_descriptor_is_delivery_ready(&twin, copy.size) {
            return Err(authority_error("captured-copy"));
        }
        Ok(PreparedLocalGrant {
            descriptor: PreparedLocalDescriptor::Plain(twin),
            wire: self.ordinary()?.clone(),
        })
    }

    pub(crate) fn credential_intent(&self) -> Option<SessionAccessIntent> {
        self.remote
            .as_ref()
            .map(|authority| authority.session_reacquire_intent())
    }

    pub(crate) fn resolve_credential(
        &self,
        lease: &AccessLease,
    ) -> Result<ResolvedCredential, SelectedHostError> {
        lease.authorize_request().map_err(credential_error)?;
        let expected = match self.ordinary()?.scope.as_ref() {
            Some(source_authority::Scope::Remote(remote)) => remote,
            _ => return Err(authority_error("local-credential")),
        };
        let frozen = self
            .remote
            .as_ref()
            .ok_or_else(|| authority_error("credential-source"))?
            .remote_binding();
        let material = lease.remote_material();
        if material.connection_id != frozen.connection_id
            || material.connection_display_name != frozen.connection_display_name
            || material.connection_revision != frozen.connection_revision
            || material.credential_binding_id != frozen.credential_binding_id
            || material.endpoint != frozen.endpoint
            || material.addressing != frozen.addressing
            || material.transport != frozen.transport
            || material.mount_id != frozen.mount_id
            || material.bucket != frozen.bucket
            || material.prefix != frozen.prefix
            || material.region_binding != frozen.region_binding
            || expected.connection_id.as_deref() != Some(material.connection_id.as_str())
            || expected.connection_revision.as_deref()
                != Some(material.connection_revision.as_str())
            || expected.credential_binding_id.as_deref()
                != Some(material.credential_binding_id.as_str())
            || expected.mount_id.as_deref() != Some(material.mount_id.as_str())
            || expected.bucket.as_deref() != Some(material.bucket.as_str())
            || expected.authorized_prefix.as_deref() != Some(material.prefix.as_str())
        {
            return Err(authority_error("credential-source"));
        }
        let expires_unix_seconds = material.credential_expires_at.map(|expiry| {
            expiry
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0)
        });
        let material = match material.credential {
            RemoteCredentialMaterial::Anonymous => CredentialMaterial {
                kind: CredentialKind::Anonymous as i32,
                access_key_id: Vec::new(),
                secret_access_key: Vec::new(),
                session_token: Vec::new(),
                expires_unix_seconds,
            },
            RemoteCredentialMaterial::AwsStatic {
                access_key_id,
                secret_access_key,
                session_token,
            } => CredentialMaterial {
                kind: CredentialKind::AwsStatic as i32,
                access_key_id: access_key_id.as_bytes().to_vec(),
                secret_access_key: secret_access_key.as_bytes().to_vec(),
                session_token: session_token
                    .as_deref()
                    .map(|value| value.as_bytes())
                    .map(Vec::from)
                    .unwrap_or_default(),
                expires_unix_seconds,
            },
        };
        Ok(ResolvedCredential { material })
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

fn valid_remote_path(value: &str, allow_empty: bool) -> bool {
    (allow_empty || !value.is_empty())
        && value.len() <= MAX_REMOTE_LOCATION_BYTES
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && !value.contains("://")
        && !value.contains(['\\', '%', '?', '#'])
        && !value
            .chars()
            .any(|character| character <= '\u{001f}' || character == '\u{007f}')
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

fn authority_error(subject: &str) -> SelectedHostError {
    SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, subject)
}

fn credential_error(error: AccessLeaseError) -> SelectedHostError {
    SelectedHostError::new(
        SelectedHostErrorCode::PermissionDenied,
        match error {
            AccessLeaseError::Expired => "credential-expired",
            AccessLeaseError::Revoked => "connection-revoked",
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_settings::{NativeSettings, SettingsStartup};
    use crate::connection_registry::{
        AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
        ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
    };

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
        let Some(source_authority::Scope::Local(original)) = source.wire().unwrap().scope else {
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
        let SourceDescription::Ordinary(wire) = &mut source.description else {
            panic!("ordinary local source");
        };
        if let Some(source_authority::Scope::Local(local)) = wire.scope.as_mut() {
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

    fn copy_provenance(
        size: u64,
    ) -> prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance {
        use prisena_format_plugin_contract::captured_copy::{
            CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime,
            CapturedCopyProtocol, CapturedCopyProvenance, CapturedCopyTimePrecision,
        };
        CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Ftps,
            endpoint_display: COPY_ENDPOINT.into(),
            path_display: format!("{COPY_ENDPOINT}/pub/orders.parquet"),
            size,
            content_sha256: [0x42; 32],
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 123_456_789,
                precision: CapturedCopyTimePrecision::Nanoseconds,
            },
            capture_started_unix_millis: 1_793_000_100_000,
            capture_completed_unix_millis: 1_793_000_100_900,
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::AuthenticatedStreamEnd,
                CapturedCopyCheck::UniqueFactUnchanged,
            ],
            length_basis: CapturedCopyLengthBasis::StreamEnd,
        }
    }

    const COPY_ENDPOINT: &str = "ftps://files.example.test:990";

    /// The read-only twin a capture leaves: unnamed, every writer closed.
    fn copy_twin(bytes: &[u8]) -> File {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("copy");
        fs::write(&path, bytes).unwrap();
        let twin = File::open(&path).unwrap();
        fs::remove_file(&path).unwrap();
        twin
    }

    /// The Host's view of a capture authority, set by the test.
    struct FakeAuthority(std::sync::Mutex<crate::captured_copy::CaptureAuthorityState>);

    impl crate::captured_copy::CaptureAuthorityOracle for FakeAuthority {
        fn state(
            &self,
            retained: &crate::workspace_browser::contract::BindingRevision,
        ) -> crate::captured_copy::CaptureAuthorityState {
            assert_eq!(retained.connection, "connection-copy");
            *self.0.lock().unwrap()
        }
    }

    fn authority() -> Arc<FakeAuthority> {
        Arc::new(FakeAuthority(std::sync::Mutex::new(
            crate::captured_copy::CaptureAuthorityState::Current,
        )))
    }

    fn fence(endpoint: &str, oracle: &Arc<FakeAuthority>) -> CapturedCopyDeliveryFence {
        CapturedCopyDeliveryFence::new(
            crate::workspace_browser::contract::BindingRevision {
                connection: "connection-copy".into(),
                revision: "revision-copy".into(),
                binding: "binding-copy".into(),
                endpoint: endpoint.into(),
                trust_epoch: 1,
            },
            Arc::clone(oracle) as Arc<dyn crate::captured_copy::CaptureAuthorityOracle>,
        )
    }

    /// A copy source of `bytes` whose fence `oracle` answers, and its twin's
    /// identity.
    fn copy_source(bytes: &[u8], oracle: &Arc<FakeAuthority>) -> (DelegatedSource, fs::Metadata) {
        let twin = copy_twin(bytes);
        let identity = twin.metadata().unwrap();
        let delivery =
            CapturedCopyDelivery::for_tests(twin, copy_provenance(bytes.len() as u64)).unwrap();
        let source = DelegatedSource::captured_copy(
            "source-copy".into(),
            delivery,
            fence(COPY_ENDPOINT, oracle),
        )
        .unwrap();
        (source, identity)
    }

    /// The lifecycle Open, declaring captured copies or not.
    fn copy_open(declares: bool) -> OperationDeclarationV1 {
        let mut open = prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1(
            &prisena_format_plugin_contract::PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
        )
        .operations
        .into_iter()
        .find(|operation| operation.class == OperationClassV1::Open)
        .unwrap();
        if declares {
            open.required_authority
                .push(OperationAuthorityKindV1::CapturedCopyRead);
        }
        open
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(30)
    }

    /// Descriptors of this process that name `identity`'s object.
    fn held(identity: &fs::Metadata) -> usize {
        fs::read_dir("/dev/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                entry
                    .file_name()
                    .to_str()?
                    .parse::<std::os::fd::RawFd>()
                    .ok()
            })
            .filter(|descriptor| {
                // SAFETY: /dev/fd listed this descriptor; fstat only borrows
                // it, and one closed meanwhile fails and is skipped.
                let borrowed = unsafe { std::os::fd::BorrowedFd::borrow_raw(*descriptor) };
                rustix::fs::fstat(borrowed).is_ok_and(|stat| {
                    stat.st_dev as u64 == identity.dev() && stat.st_ino == identity.ino()
                })
            })
            .count()
    }

    #[test]
    fn a_captured_copy_states_its_provenance_and_delivers_its_twin_once() {
        let oracle = authority();
        let (source, identity) = copy_source(b"copied", &oracle);
        assert_eq!(format!("{source:?}"), "DelegatedSource([REDACTED])");
        // A copy binds no remote authority and asks for no credential.
        assert_eq!(source.connection_revision(), None);
        assert!(source.credential_intent().is_none());
        let Some(source_authority::Scope::CapturedCopy(copy)) = source.wire().unwrap().scope else {
            panic!("a captured copy grant");
        };
        assert!(copy.descriptor_ticket.is_none());
        assert_eq!(
            prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance::from_wire(&copy)
                .unwrap(),
            copy_provenance(6)
        );
        let alias = source.clone();
        let (wire, descriptor) = alias
            .prepare_open_grant(&copy_open(true), deadline())
            .unwrap()
            .unwrap()
            .into_parts();
        let PreparedLocalDescriptor::Plain(delivered) = descriptor else {
            panic!("a copy is never leased");
        };
        let metadata = delivered.metadata().unwrap();
        assert_eq!(
            (metadata.dev(), metadata.ino()),
            (identity.dev(), identity.ino())
        );
        assert!(captured_copy_descriptor_is_delivery_ready(&delivered, 6));
        assert!(matches!(
            wire.scope,
            Some(source_authority::Scope::CapturedCopy(_))
        ));
        // Every alias shares the one twin: nothing delivers it twice.
        let again = source
            .prepare_open_grant(&copy_open(true), deadline())
            .unwrap_err();
        assert_eq!(
            (again.code, again.subject.as_str()),
            (
                SelectedHostErrorCode::InvalidState,
                "captured-copy-delivered"
            )
        );
        drop(delivered);
        drop(source);
        drop(alias);
        assert_eq!(held(&identity), 0);
    }

    /// F4: the Open's declaration is checked before the twin leaves its
    /// slot, so a refused route does not spend the copy.
    #[test]
    fn an_open_that_does_not_declare_a_copy_is_refused_before_the_twin_leaves() {
        let oracle = authority();
        let (source, identity) = copy_source(b"copied", &oracle);
        let mut live_read = copy_open(true);
        live_read.class = OperationClassV1::LiveRead;
        let mut leased = copy_open(true);
        leased.local_file_read_lease =
            Some(prisena_format_plugin_contract::LocalFileReadLeasePolicyV1 {
                mode: prisena_format_plugin_contract::LocalFileReadLeaseModeV1::SharedOfdWholeFile,
                maximum_source_bytes: 1024,
                absent_suffixes: Vec::new(),
            });
        for (declaration, code, subject) in [
            (
                copy_open(false),
                SelectedHostErrorCode::PermissionDenied,
                "captured-copy-undeclared",
            ),
            (
                live_read,
                SelectedHostErrorCode::PermissionDenied,
                "captured-copy-undeclared",
            ),
            (
                leased,
                SelectedHostErrorCode::InvalidAuthority,
                "file-read-lease-source",
            ),
        ] {
            let refused = source
                .prepare_open_grant(&declaration, deadline())
                .unwrap_err();
            assert_eq!((refused.code, refused.subject.as_str()), (code, subject));
            assert_eq!(held(&identity), 1, "the twin stays in its slot");
        }
        // The local preparation never takes a copy without its declaration.
        assert_eq!(
            source.prepare_local_grant().unwrap_err().subject,
            "captured-copy-declaration"
        );
        source
            .prepare_open_grant(&copy_open(true), deadline())
            .unwrap()
            .unwrap();
    }

    /// F3: a revoked or changed capture authority refuses delivery at the
    /// dispatch and at the dispatch's other delivery points, and frees the
    /// copy; a delivered copy no longer consults it.
    #[test]
    fn a_capture_authority_that_is_no_longer_current_refuses_delivery_and_frees_the_copy() {
        use crate::captured_copy::CaptureAuthorityState::{Changed, Current, Revoked};
        for (state, subject) in [
            (Revoked, "connection-revoked"),
            (Changed, "connection-changed"),
        ] {
            let oracle = authority();
            let (source, identity) = copy_source(b"copied", &oracle);
            source.captured_copy_delivery_current().unwrap();
            *oracle.0.lock().unwrap() = state;
            let refused = source
                .prepare_open_grant(&copy_open(true), deadline())
                .unwrap_err();
            assert_eq!(
                (refused.code, refused.subject.as_str()),
                (SelectedHostErrorCode::PermissionDenied, subject)
            );
            assert_eq!(held(&identity), 0, "the refused copy is freed at once");
            *oracle.0.lock().unwrap() = Current;
            assert_eq!(
                source
                    .prepare_open_grant(&copy_open(true), deadline())
                    .unwrap_err()
                    .subject,
                "captured-copy-delivered"
            );

            let (installed, identity) = copy_source(b"copied", &oracle);
            *oracle.0.lock().unwrap() = state;
            assert_eq!(
                installed
                    .captured_copy_delivery_current()
                    .unwrap_err()
                    .subject,
                subject
            );
            assert_eq!(held(&identity), 0);
        }
        // Once delivered, a revocation leaves the copy to its Session.
        let oracle = authority();
        let (source, identity) = copy_source(b"copied", &oracle);
        let prepared = source
            .prepare_open_grant(&copy_open(true), deadline())
            .unwrap()
            .unwrap();
        *oracle.0.lock().unwrap() = Revoked;
        assert_eq!(held(&identity), 1);
        drop(prepared);
        assert_eq!(held(&identity), 0);
        // Sources other than copies pass the delivery check.
        let directory = tempfile::tempdir().unwrap();
        table_source(directory.path())
            .captured_copy_delivery_current()
            .unwrap();
    }

    /// F4: Open Latest never reinstalls a copy; Copy Again captures anew.
    #[test]
    fn reopening_a_captured_copy_is_refused_before_an_opening_is_installed() {
        let oracle = authority();
        let (source, identity) = copy_source(b"copied", &oracle);
        let refused = source
            .clone()
            .with_reference("source-latest".into())
            .unwrap_err();
        assert_eq!(
            (refused.code, refused.subject.as_str()),
            (
                SelectedHostErrorCode::InvalidState,
                "captured-copy-recapture-required"
            )
        );
        assert_eq!(held(&identity), 1);
    }

    /// F2: a copy source is formed only from a sealed delivery, under the
    /// fence of the endpoint its provenance names.
    #[test]
    fn a_captured_copy_needs_a_sealed_delivery_under_its_own_endpoint() {
        let oracle = authority();
        let delivery =
            || CapturedCopyDelivery::for_tests(copy_twin(b"copied"), copy_provenance(6)).unwrap();
        assert_eq!(
            DelegatedSource::captured_copy(
                "source-copy".into(),
                delivery(),
                fence("ftps://other.example.test:990", &oracle)
            )
            .unwrap_err()
            .subject,
            "captured-copy-authority"
        );
        assert!(
            DelegatedSource::captured_copy(
                "../source".into(),
                delivery(),
                fence(COPY_ENDPOINT, &oracle)
            )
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

    #[tokio::test]
    async fn remote_source_freezes_the_complete_mount_binding_and_selection() {
        let directory = tempfile::tempdir().unwrap();
        let settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated settings start empty"),
        };
        let mut authority = ConnectionAuthority::new(settings);
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Warehouse".into(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: "http://127.0.0.1:8333".into(),
                    signing_region: "us-east-1".into(),
                    default_bucket_region: "us-west-1".into(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous source is applied directly")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            credential_binding_id,
        } = created.target
        else {
            panic!("connection mutation returns its identities")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Orders".into(),
                bucket: "warehouse".into(),
                prefix: "tenant-a".into(),
                region_binding: RegionBinding::Fixed {
                    region: "eu-west-1".into(),
                },
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("mount is applied directly")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount mutation returns its identity")
        };
        let retained = Arc::new(
            authority
                .bind_session_source(AccessIntent {
                    connection_id: connection_id.clone(),
                    connection_revision: connection_revision.clone(),
                    target: RegistryDerivedTarget::MountedRoot {
                        mount_id: mount_id.clone(),
                    },
                })
                .unwrap(),
        );
        let source = DelegatedSource::remote(
            "source-remote".into(),
            retained,
            RemoteSourceSelection::Table {
                relative_root: "orders".into(),
            },
        )
        .unwrap();

        authority
            .apply(ConnectionChangeIntent::UpdateMountedRoot {
                expected_document_revision: 2,
                mount_id: mount_id.clone(),
                display_name: "Changed".into(),
                bucket: "changed".into(),
                prefix: "tenant-b".into(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();

        let wire = source.wire().unwrap();
        let Some(source_authority::Scope::Remote(remote)) = wire.scope else {
            panic!("remote source keeps a remote wire scope")
        };
        assert_eq!(
            remote.connection_id.as_deref(),
            Some(connection_id.as_str())
        );
        assert_eq!(
            remote.connection_revision.as_deref(),
            Some(connection_revision.as_str())
        );
        assert_eq!(
            remote.credential_binding_id.as_deref(),
            Some(credential_binding_id.as_str())
        );
        assert_eq!(remote.mount_id.as_deref(), Some(mount_id.as_str()));
        assert_eq!(remote.bucket.as_deref(), Some("warehouse"));
        assert_eq!(remote.authorized_prefix.as_deref(), Some("tenant-a"));
        assert_eq!(remote.selected_key.as_deref(), Some("orders"));
        assert_eq!(
            RemoteSelectionKind::try_from(remote.selection_kind).unwrap(),
            RemoteSelectionKind::Table
        );
        assert_eq!(
            RemoteAddressing::try_from(remote.addressing).unwrap(),
            RemoteAddressing::PathStyle
        );
        assert_eq!(
            RemoteTransportSecurity::try_from(remote.transport).unwrap(),
            RemoteTransportSecurity::HttpCleartext
        );
        assert!(matches!(
            remote.endpoint.and_then(|endpoint| endpoint.kind),
            Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                base_url: Some(base_url),
                signing_region: Some(signing_region),
                default_bucket_region: Some(default_bucket_region),
            })) if base_url == "http://127.0.0.1:8333"
                && signing_region == "us-east-1"
                && default_bucket_region == "us-west-1"
        ));
        assert!(matches!(
            remote.region_binding.and_then(|binding| binding.kind),
            Some(remote_region_binding::Kind::Fixed(FixedRegion {
                region: Some(region),
            })) if region == "eu-west-1"
        ));
        assert_eq!(format!("{source:?}"), "DelegatedSource([REDACTED])");

        let lease = authority
            .reacquire_session(source.credential_intent().unwrap())
            .await
            .unwrap();
        let resolved = source.resolve_credential(&lease).unwrap();
        assert_eq!(
            CredentialKind::try_from(resolved.material.kind).unwrap(),
            CredentialKind::Anonymous
        );
        assert!(resolved.material.access_key_id.is_empty());
        assert!(resolved.material.secret_access_key.is_empty());
        assert!(resolved.material.session_token.is_empty());
    }

    #[test]
    fn remote_selection_rejects_parent_and_url_syntax_before_delegation() {
        assert!(!valid_remote_path("../orders", false));
        assert!(!valid_remote_path("https://example.test/orders", false));
        assert!(!valid_remote_path("orders//data", false));
        assert!(valid_remote_path("orders/data.parquet", false));
        assert!(scoped_remote_key(&"p".repeat(1_020), "data").is_none());
    }
}
