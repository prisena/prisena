use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    LocalSourceAuthority, LocalSourceForm, RemoteAddressing, RemoteEndpoint, RemoteRegionBinding,
    RemoteSelectionKind, RemoteSourceAuthority, RemoteTransportSecurity, SourceAuthority,
    remote_endpoint, remote_region_binding, source_authority,
};
use prisena_format_plugin_contract::{
    MAX_REMOTE_ENDPOINT_BYTES, MAX_REMOTE_LOCATION_BYTES, MAX_SOURCE_PATH_BYTES,
};
use tonic::Status;

#[derive(Clone)]
pub struct AdapterSourceAuthority {
    inner: Arc<SourceGrant>,
}

struct SourceGrant {
    reference: String,
    scope: AdapterSourceScope,
    revoked: AtomicBool,
    released: AtomicBool,
}

enum AdapterSourceScope {
    Local(LocalScope),
    Remote(Box<RemoteScope>),
}

enum LocalScope {
    StandaloneFile {
        file: PathBuf,
    },
    TableRoot {
        root: PathBuf,
        metadata: Option<PathBuf>,
    },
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
    pub(crate) fn decode(wire: SourceAuthority) -> Result<Self, Status> {
        let reference = wire
            .source_reference
            .as_deref()
            .filter(|value| valid_wire_id(value, 96))
            .ok_or_else(|| Status::invalid_argument("source reference is invalid"))?
            .to_owned();
        let scope = match wire.scope {
            Some(source_authority::Scope::Local(local)) => {
                AdapterSourceScope::Local(decode_local(local)?)
            }
            Some(source_authority::Scope::Remote(remote)) => {
                AdapterSourceScope::Remote(Box::new(decode_remote(*remote)?))
            }
            None => return Err(Status::invalid_argument("source scope is required")),
        };
        Ok(Self {
            inner: Arc::new(SourceGrant {
                reference,
                scope,
                revoked: AtomicBool::new(false),
                released: AtomicBool::new(false),
            }),
        })
    }

    pub fn source_reference(&self) -> &str {
        &self.inner.reference
    }

    pub fn connection_revision(&self) -> Option<&str> {
        match &self.inner.scope {
            AdapterSourceScope::Local(_) => None,
            AdapterSourceScope::Remote(remote) => remote.wire.connection_revision.as_deref(),
        }
    }

    pub fn credential_binding_id(&self) -> Option<&str> {
        match &self.inner.scope {
            AdapterSourceScope::Local(_) => None,
            AdapterSourceScope::Remote(remote) => remote.wire.credential_binding_id.as_deref(),
        }
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.inner.scope, AdapterSourceScope::Remote(_))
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
            AdapterSourceScope::Remote(_) => None,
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

    /// Returns the exact canonical standalone file carried by this grant.
    ///
    /// Adapter request payloads must not carry renderer-supplied filesystem
    /// paths. A standalone format adapter uses this accessor to recover the
    /// already-authorized native path after checking that the grant is still
    /// live.
    pub fn local_standalone_file(&self) -> Result<PathBuf, AdapterSourceAccessError> {
        self.authorize_live()?;
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::StandaloneFile { file }) => Ok(file.clone()),
            AdapterSourceScope::Local(LocalScope::TableRoot { .. })
            | AdapterSourceScope::Remote(_) => Err(AdapterSourceAccessError::OutsideScope),
        }
    }

    /// Returns the exact canonical table root carried by this grant.
    ///
    /// Table adapters use this only as the root of their own contained walk.
    /// Child paths must still pass through [`Self::authorize_local_table_member`]
    /// or [`Self::authorize_local_path`] before a later live read.
    pub fn local_table_root(&self) -> Result<PathBuf, AdapterSourceAccessError> {
        self.authorize_live()?;
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::TableRoot { root, .. }) => Ok(root.clone()),
            AdapterSourceScope::Local(LocalScope::StandaloneFile { .. })
            | AdapterSourceScope::Remote(_) => Err(AdapterSourceAccessError::OutsideScope),
        }
    }

    /// Resolves one relative member below an authorized table root.
    ///
    /// The returned path is canonical and must remain below the exact root.
    /// This is the local counterpart to [`Self::authorize_remote_key`] for a
    /// table adapter's format-native child File Reference.
    pub fn authorize_local_table_member(
        &self,
        relative: &Path,
    ) -> Result<PathBuf, AdapterSourceAccessError> {
        self.authorize_live()?;
        if relative.as_os_str().is_empty()
            || relative.is_absolute()
            || relative.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::Prefix(_)
                        | std::path::Component::RootDir
                        | std::path::Component::ParentDir
                        | std::path::Component::CurDir
                )
            })
        {
            return Err(AdapterSourceAccessError::OutsideScope);
        }
        let AdapterSourceScope::Local(LocalScope::TableRoot { root, .. }) = &self.inner.scope
        else {
            return Err(AdapterSourceAccessError::OutsideScope);
        };
        let canonical = canonical_existing(&root.join(relative))?;
        canonical
            .starts_with(root)
            .then_some(canonical)
            .ok_or(AdapterSourceAccessError::OutsideScope)
    }

    pub fn authorize_local_path(
        &self,
        requested: &Path,
    ) -> Result<PathBuf, AdapterSourceAccessError> {
        self.authorize_live()?;
        let canonical = canonical_existing(requested)?;
        match &self.inner.scope {
            AdapterSourceScope::Local(LocalScope::StandaloneFile { file })
                if &canonical == file =>
            {
                Ok(canonical)
            }
            AdapterSourceScope::Local(LocalScope::TableRoot { root, .. })
                if canonical.starts_with(root) =>
            {
                Ok(canonical)
            }
            AdapterSourceScope::Local(_) | AdapterSourceScope::Remote(_) => {
                Err(AdapterSourceAccessError::OutsideScope)
            }
        }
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
            AdapterSourceScope::Local(_) => None,
        }
    }

    pub(crate) fn install_revocation(&self) {
        self.inner.revoked.store(true, Ordering::Release);
    }

    pub(crate) fn release(&self) {
        self.inner.released.store(true, Ordering::Release);
    }

    pub(crate) fn authorize_live(&self) -> Result<(), AdapterSourceAccessError> {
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

fn decode_local(wire: LocalSourceAuthority) -> Result<LocalScope, Status> {
    let form = LocalSourceForm::try_from(wire.form)
        .ok()
        .filter(|form| *form != LocalSourceForm::Unspecified)
        .ok_or_else(|| Status::invalid_argument("local source form is required"))?;
    let path = decode_path(wire.canonical_path, "local source path")?;
    match form {
        LocalSourceForm::StandaloneFile => {
            if !wire.canonical_metadata_path.is_empty() {
                return Err(Status::invalid_argument(
                    "standalone source carries metadata path",
                ));
            }
            validate_exact_kind(&path, false)?;
            Ok(LocalScope::StandaloneFile { file: path })
        }
        LocalSourceForm::TableRoot => {
            if !wire.canonical_metadata_path.is_empty() {
                return Err(Status::invalid_argument(
                    "table root source carries metadata path",
                ));
            }
            validate_exact_kind(&path, true)?;
            Ok(LocalScope::TableRoot {
                root: path,
                metadata: None,
            })
        }
        LocalSourceForm::TableRootWithMetadata => {
            validate_exact_kind(&path, true)?;
            let metadata = decode_path(wire.canonical_metadata_path, "metadata path")?;
            validate_exact_kind(&metadata, false)?;
            if metadata == path || !metadata.starts_with(&path) {
                return Err(Status::invalid_argument(
                    "metadata path is outside the table root",
                ));
            }
            Ok(LocalScope::TableRoot {
                root: path,
                metadata: Some(metadata),
            })
        }
        LocalSourceForm::Unspecified => unreachable!(),
    }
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
    let path = PathBuf::from(OsString::from_vec(bytes));
    if !path.is_absolute() {
        return Err(Status::invalid_argument(format!("{name} is not absolute")));
    }
    Ok(path)
}

fn validate_exact_kind(path: &Path, directory: bool) -> Result<(), Status> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| Status::failed_precondition("delegated local source is unavailable"))?;
    if metadata.file_type().is_symlink()
        || directory != metadata.is_dir()
        || (!directory && !metadata.is_file())
        || path.canonicalize().ok().as_deref() != Some(path)
    {
        return Err(Status::failed_precondition(
            "delegated local source changed before installation",
        ));
    }
    Ok(())
}

fn canonical_existing(path: &Path) -> Result<PathBuf, AdapterSourceAccessError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| AdapterSourceAccessError::SourceChanged)?;
    if metadata.file_type().is_symlink() || (!metadata.is_file() && !metadata.is_dir()) {
        return Err(AdapterSourceAccessError::SourceChanged);
    }
    path.canonicalize()
        .map_err(|_| AdapterSourceAccessError::SourceChanged)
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

    fn local(
        reference: &str,
        form: LocalSourceForm,
        path: &Path,
        metadata: Option<&Path>,
    ) -> SourceAuthority {
        SourceAuthority {
            source_reference: Some(reference.into()),
            scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                form: form as i32,
                canonical_path: path.as_os_str().as_bytes().to_vec(),
                canonical_metadata_path: metadata
                    .map(|path| path.as_os_str().as_bytes().to_vec())
                    .unwrap_or_default(),
            })),
        }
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
    fn standalone_file_never_authorizes_its_parent_or_sibling() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("selected.parquet");
        let sibling = directory.path().join("sibling.parquet");
        fs::write(&file, b"selected").unwrap();
        fs::write(&sibling, b"sibling").unwrap();
        let file = file.canonicalize().unwrap();
        let source = AdapterSourceAuthority::decode(local(
            "source-1",
            LocalSourceForm::StandaloneFile,
            &file,
            None,
        ))
        .unwrap();
        assert_eq!(source.local_standalone_file().unwrap(), file);
        assert_eq!(source.authorize_local_path(&file).unwrap(), file);
        assert_eq!(
            source
                .authorize_local_table_member(Path::new("selected.parquet"))
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            source.authorize_local_path(&sibling).unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert_eq!(
            source.authorize_local_path(directory.path()).unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
    }

    #[test]
    fn explicit_metadata_keeps_the_table_root_and_rejects_outside_paths() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("table");
        fs::create_dir(&root).unwrap();
        let metadata = root.join("metadata.json");
        let member = root.join("data.parquet");
        let outside = directory.path().join("outside.parquet");
        fs::write(&metadata, b"metadata").unwrap();
        fs::write(&member, b"member").unwrap();
        fs::write(&outside, b"outside").unwrap();
        let root = root.canonicalize().unwrap();
        let metadata = metadata.canonicalize().unwrap();
        let source = AdapterSourceAuthority::decode(local(
            "source-2",
            LocalSourceForm::TableRootWithMetadata,
            &root,
            Some(&metadata),
        ))
        .unwrap();
        assert_eq!(source.explicit_metadata_path(), Some(metadata.as_path()));
        assert_eq!(source.local_table_root().unwrap(), root);
        assert_eq!(
            source
                .authorize_local_table_member(Path::new("data.parquet"))
                .unwrap(),
            member.canonicalize().unwrap()
        );
        assert_eq!(
            source
                .authorize_local_table_member(Path::new("../outside.parquet"))
                .unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
        assert!(source.authorize_local_path(&member).is_ok());
        assert_eq!(
            source.authorize_local_path(&outside).unwrap_err(),
            AdapterSourceAccessError::OutsideScope
        );
    }

    #[test]
    fn path_substitution_and_revocation_close_the_read_gate() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("selected.parquet");
        fs::write(&file, b"selected").unwrap();
        let canonical = file.canonicalize().unwrap();
        let source = AdapterSourceAuthority::decode(local(
            "source-3",
            LocalSourceForm::StandaloneFile,
            &canonical,
            None,
        ))
        .unwrap();
        fs::remove_file(&file).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("missing", &file).unwrap();
        assert_eq!(
            source.authorize_local_path(&file).unwrap_err(),
            AdapterSourceAccessError::SourceChanged
        );
        source.install_revocation();
        assert_eq!(
            source.authorize_local_path(&file).unwrap_err(),
            AdapterSourceAccessError::Revoked
        );
    }

    #[test]
    fn remote_object_and_table_scopes_do_not_widen_at_component_boundaries() {
        let object = AdapterSourceAuthority::decode(remote(
            "source-object",
            RemoteSelectionKind::Object,
            "table/data.parquet",
        ))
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

        let table = AdapterSourceAuthority::decode(remote(
            "source-table",
            RemoteSelectionKind::Table,
            "table",
        ))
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
}
