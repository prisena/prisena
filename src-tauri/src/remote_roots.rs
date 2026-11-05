//! The host's own remote operations (ADR-0140): account-level Bucket
//! Discovery, AWS bucket-region resolution, the Mounted Root check and
//! mounting an object-store Workspace Root into a Window. Every reply is a
//! validated projection with a bounded read ledger; object bytes are read
//! only by the Worker that owns a Session.

use crate::connection_runtime::ApplicationRegistryState;
use crate::format_plugin_runtime::FormatPluginRuntime;
use crate::host::{BrowserRemoteBinding, RemoteWorkspaceBinding, SelectedHostState};

use prisena_core::connection_registry::{
    AccessIntent, ConnectionAuthorityError, ConnectionAvailability, RegistryDerivedTarget,
};
use prisena_core::host_api::{
    BucketDiscoveryResponse, BucketRegionResolutionResponse, FtpsMountedRootCheckResponse,
    MountedRootCheckResponse, OpenRootDisposition, PickWorkspaceRootResponse, RemoteCommandError,
    SftpMountedRootCheckResponse,
};
use prisena_core::remote_discovery::{
    MAX_BUCKET_DISCOVERY_PAGE_SIZE, RemoteDiscoveryError, RemoteDiscoveryErrorCode,
    RemoteReadSummary, S3DiscoveryClient,
};
use prisena_core::workspace_root::RemoteRootFacts;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tauri::{Manager, Runtime, State, WebviewWindow};

const MAX_BUCKET_CURSORS: usize = 64;

fn remote_command_error(
    request_id: &str,
    task_id: &str,
    code: RemoteDiscoveryErrorCode,
    retryable: bool,
    summary: Option<RemoteReadSummary>,
) -> RemoteCommandError {
    let message = match code {
        RemoteDiscoveryErrorCode::InvalidRequest => "The remote request is invalid",
        RemoteDiscoveryErrorCode::CredentialUnavailable => {
            "The Connection's credential is unavailable"
        }
        RemoteDiscoveryErrorCode::Revoked => "The Connection Revision was revoked",
        RemoteDiscoveryErrorCode::Expired => "The Connection's credential expired",
        RemoteDiscoveryErrorCode::EndpointUnavailable => "The endpoint could not be reached",
        RemoteDiscoveryErrorCode::Unauthorized => "The endpoint refused this Connection",
        RemoteDiscoveryErrorCode::NotFound => "The bucket does not exist at this endpoint",
        RemoteDiscoveryErrorCode::Throttled => "The endpoint is throttling requests",
        RemoteDiscoveryErrorCode::OperationExpired => "The remote operation timed out",
        RemoteDiscoveryErrorCode::ProtocolViolation => {
            "The endpoint answered with an invalid response"
        }
        RemoteDiscoveryErrorCode::ResponseTooLarge => {
            "The endpoint's response exceeded the fixed bound"
        }
        RemoteDiscoveryErrorCode::Unsupported => "This Connection does not support the operation",
    };
    RemoteCommandError {
        request_id: request_id.to_owned(),
        task_id: task_id.to_owned(),
        code,
        retryable,
        message,
        remote_read_summary: summary.map(Box::new),
    }
}

/// Only the opt-in Browser installs this hint. Reread native vault state;
/// neither the event payload nor a WebView can authorize credential use.
pub(crate) fn install_browser_vault_resume<R: tauri::Runtime>(
    app: &tauri::App<R>,
    owners: impl Fn() -> Vec<Arc<prisena_core::Workbench>> + Send + Sync + 'static,
) {
    use tauri::{Listener, Manager};
    let handle = app.handle().clone();
    app.listen("prisena://credential-vault/changed", move |_| {
        let owners = owners();
        let vault = handle
            .state::<crate::credential_vault::CredentialVaultState>()
            .inner()
            .clone();
        tauri::async_runtime::spawn(async move {
            use prisena_core::host_api::CredentialVaultStateKind;
            let state = vault.projection().await.state;
            for owner in owners {
                if let Some(browser) = owner.existing_storage_browser() {
                    match state {
                        CredentialVaultStateKind::Unlocked => browser.credentials_available(),
                        CredentialVaultStateKind::Locked => browser.credentials_locked(),
                        _ => {}
                    }
                }
            }
        });
    });
}

fn discovery_error(
    request_id: &str,
    task_id: &str,
    error: RemoteDiscoveryError,
) -> RemoteCommandError {
    remote_command_error(
        request_id,
        task_id,
        error.code(),
        error.retryable(),
        error.remote_read_summary().cloned(),
    )
}

fn authority_error(
    request_id: &str,
    task_id: &str,
    error: &ConnectionAuthorityError,
) -> RemoteCommandError {
    let (code, retryable) = match error {
        ConnectionAuthorityError::StaleConnectionRevision { .. }
        | ConnectionAuthorityError::UnknownConnection
        | ConnectionAuthorityError::UnknownMountedRoot => {
            (RemoteDiscoveryErrorCode::InvalidRequest, false)
        }
        ConnectionAuthorityError::UnsupportedProtocol => {
            (RemoteDiscoveryErrorCode::Unsupported, false)
        }
        ConnectionAuthorityError::CredentialResolutionUnavailable { availability } => (
            match availability {
                ConnectionAvailability::Revoked => RemoteDiscoveryErrorCode::Revoked,
                ConnectionAvailability::Expired => RemoteDiscoveryErrorCode::Expired,
                _ => RemoteDiscoveryErrorCode::CredentialUnavailable,
            },
            matches!(
                availability,
                ConnectionAvailability::Locked | ConnectionAvailability::Unavailable
            ),
        ),
        _ => (RemoteDiscoveryErrorCode::CredentialUnavailable, false),
    };
    remote_command_error(request_id, task_id, code, retryable, None)
}

async fn require_s3_operation(
    registry: &ApplicationRegistryState,
    connection_id: &str,
    connection_revision: &str,
    request_id: &str,
    task_id: &str,
) -> Result<(), RemoteCommandError> {
    registry
        .require_s3_connection(connection_id, connection_revision)
        .await
        .map_err(|code| {
            remote_command_error(
                request_id,
                task_id,
                if code == "unsupportedConnectionProtocol" {
                    RemoteDiscoveryErrorCode::Unsupported
                } else {
                    RemoteDiscoveryErrorCode::InvalidRequest
                },
                false,
                None,
            )
        })
}

fn validate_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

/// The one-shot cursors of Bucket Discovery: a service continuation token is
/// never handed to the renderer; the cursor names it, scoped to the Window,
/// Connection Revision and task that started the listing.
#[derive(Default)]
pub(crate) struct BucketCursorRegistry {
    cursors: Mutex<BTreeMap<String, BucketCursor>>,
    next: Mutex<u64>,
}

struct BucketCursor {
    scope: BucketCursorScope,
    token: String,
    client: Arc<S3DiscoveryClient>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BucketCursorScope {
    owner_window: String,
    connection_id: String,
    connection_revision: String,
    task_id: String,
    name_prefix: Option<String>,
    page_size: usize,
}

impl BucketCursorRegistry {
    fn insert(
        &self,
        scope: BucketCursorScope,
        token: String,
        client: Arc<S3DiscoveryClient>,
    ) -> Option<String> {
        let mut cursors = self
            .cursors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cursors.retain(|_, cursor| {
            cursor.scope.owner_window != scope.owner_window || cursor.scope.task_id == scope.task_id
        });
        if cursors.len() >= MAX_BUCKET_CURSORS {
            return None;
        }
        let mut next = self
            .next
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *next += 1;
        let id = format!("bucket-cursor-{}", *next);
        cursors.insert(
            id.clone(),
            BucketCursor {
                scope,
                token,
                client,
            },
        );
        Some(id)
    }

    fn take(
        &self,
        id: &str,
        scope: &BucketCursorScope,
    ) -> Option<(String, Arc<S3DiscoveryClient>)> {
        let mut cursors = self
            .cursors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cursor = cursors.remove(id)?;
        (cursor.scope == *scope).then_some((cursor.token, cursor.client))
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn discover_buckets<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    cursors: State<'_, BucketCursorRegistry>,
    connection_id: String,
    connection_revision: String,
    request_id: String,
    task_id: String,
    name_prefix: Option<String>,
    region_filter: Option<String>,
    page_size: usize,
    cursor: Option<String>,
) -> Result<BucketDiscoveryResponse, RemoteCommandError> {
    let invalid = || {
        remote_command_error(
            &request_id,
            &task_id,
            RemoteDiscoveryErrorCode::InvalidRequest,
            false,
            None,
        )
    };
    if !validate_request_id(&request_id)
        || !validate_request_id(&task_id)
        || connection_id.is_empty()
        || connection_revision.is_empty()
        || !(1..=MAX_BUCKET_DISCOVERY_PAGE_SIZE).contains(&page_size)
    {
        return Err(invalid());
    }
    require_s3_operation(
        &registry,
        &connection_id,
        &connection_revision,
        &request_id,
        &task_id,
    )
    .await?;
    let scope = BucketCursorScope {
        owner_window: window.label().to_owned(),
        connection_id: connection_id.clone(),
        connection_revision: connection_revision.clone(),
        task_id: task_id.clone(),
        name_prefix: name_prefix.clone(),
        page_size,
    };
    let (client, token) = match cursor {
        Some(cursor) => {
            let (token, client) = cursors.take(&cursor, &scope).ok_or_else(invalid)?;
            (client, Some(token))
        }
        None => {
            registry
                .ensure_connection_credentials(&window, &connection_id)
                .await
                .map_err(|_| {
                    remote_command_error(
                        &request_id,
                        &task_id,
                        RemoteDiscoveryErrorCode::CredentialUnavailable,
                        false,
                        None,
                    )
                })?;
            let lease = registry
                .acquire_bucket_discovery(&connection_id, &connection_revision)
                .await
                .map_err(|error| authority_error(&request_id, &task_id, &error))?;
            let client = S3DiscoveryClient::from_discovery_lease(Arc::new(lease))
                .map_err(|error| discovery_error(&request_id, &task_id, error))?;
            (Arc::new(client), None)
        }
    };
    let result = client
        .discover_buckets(name_prefix.as_deref(), page_size, token.as_deref())
        .await
        .map_err(|error| discovery_error(&request_id, &task_id, error))?;
    let mut page = result.page;
    if let Some(filter) = region_filter.as_deref() {
        page.buckets.retain(|bucket| {
            bucket
                .region
                .as_deref()
                .is_none_or(|region| region == filter)
        });
    }
    let next_cursor = match result.continuation_token {
        Some(token) => Some(cursors.insert(scope, token, client).ok_or_else(invalid)?),
        None => None,
    };
    Ok(BucketDiscoveryResponse {
        request_id,
        task_id,
        capability: "available",
        page,
        remote_read_summary: result.remote_read_summary,
        next_cursor,
    })
}

#[tauri::command]
pub(crate) async fn resolve_aws_bucket_region<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    connection_id: String,
    connection_revision: String,
    bucket: String,
    request_id: String,
    task_id: String,
) -> Result<BucketRegionResolutionResponse, RemoteCommandError> {
    if !validate_request_id(&request_id)
        || !validate_request_id(&task_id)
        || connection_id.is_empty()
        || connection_revision.is_empty()
        || bucket.is_empty()
        || bucket.len() > 255
        || bucket.trim() != bucket
        || bucket.chars().any(char::is_control)
    {
        return Err(remote_command_error(
            &request_id,
            &task_id,
            RemoteDiscoveryErrorCode::InvalidRequest,
            false,
            None,
        ));
    }
    require_s3_operation(
        &registry,
        &connection_id,
        &connection_revision,
        &request_id,
        &task_id,
    )
    .await?;
    registry
        .ensure_connection_credentials(&window, &connection_id)
        .await
        .map_err(|_| {
            remote_command_error(
                &request_id,
                &task_id,
                RemoteDiscoveryErrorCode::CredentialUnavailable,
                false,
                None,
            )
        })?;
    let lease = registry
        .acquire_bucket_discovery(&connection_id, &connection_revision)
        .await
        .map_err(|error| authority_error(&request_id, &task_id, &error))?;
    let client = S3DiscoveryClient::from_discovery_lease(Arc::new(lease))
        .map_err(|error| discovery_error(&request_id, &task_id, error))?;
    let resolution = client
        .resolve_aws_bucket_region(&bucket)
        .await
        .map_err(|error| discovery_error(&request_id, &task_id, error))?;
    Ok(BucketRegionResolutionResponse {
        request_id,
        task_id,
        connection_id,
        connection_revision,
        bucket,
        region: resolution.region,
        proof: "awsHeadBucketRegionHeader",
        status: "resolved",
        remote_read_summary: resolution.remote_read_summary,
    })
}

/// Proves only that the exact current Connection Revision can complete one
/// bucket-scoped HeadBucket. It is neither an account-wide auth probe nor a
/// permission proof for the mounted prefix or later object reads.
#[tauri::command]
pub(crate) async fn check_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    mount_id: String,
    connection_revision: String,
    request_id: String,
    task_id: String,
    root_generation: Option<u64>,
) -> Result<MountedRootCheckResponse, RemoteCommandError> {
    if !validate_request_id(&request_id)
        || !validate_request_id(&task_id)
        || mount_id.is_empty()
        || connection_revision.is_empty()
    {
        return Err(remote_command_error(
            &request_id,
            &task_id,
            RemoteDiscoveryErrorCode::InvalidRequest,
            false,
            None,
        ));
    }
    let (mounted, connection) = registry
        .mounted_root_binding(&mount_id)
        .await
        .map_err(|_| {
            remote_command_error(
                &request_id,
                &task_id,
                RemoteDiscoveryErrorCode::InvalidRequest,
                false,
                None,
            )
        })?;
    if connection.connection_revision != connection_revision {
        return Err(remote_command_error(
            &request_id,
            &task_id,
            RemoteDiscoveryErrorCode::InvalidRequest,
            false,
            None,
        ));
    }
    require_s3_operation(
        &registry,
        &connection.connection_id,
        &connection_revision,
        &request_id,
        &task_id,
    )
    .await?;
    registry
        .ensure_connection_credentials(&window, &connection.connection_id)
        .await
        .map_err(|_| {
            remote_command_error(
                &request_id,
                &task_id,
                RemoteDiscoveryErrorCode::CredentialUnavailable,
                false,
                None,
            )
        })?;
    let lease = registry
        .acquire_access_lease(AccessIntent {
            connection_id: mounted.connection_id.clone(),
            connection_revision: connection_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .map_err(|error| authority_error(&request_id, &task_id, &error))?;
    let client = S3DiscoveryClient::from_access_lease(Arc::new(lease))
        .map_err(|error| discovery_error(&request_id, &task_id, error))?;
    let remote_read_summary = client
        .check_mounted_root()
        .await
        .map_err(|error| discovery_error(&request_id, &task_id, error))?;
    Ok(MountedRootCheckResponse {
        request_id,
        task_id,
        mount_id,
        connection_revision,
        root_generation,
        proof: "headBucket",
        status: "available",
        remote_read_summary,
    })
}

/// Mount one registry-derived object-store Root into a Window, with the same
/// ownership policy as a picked local folder: an owner Window is focused, an
/// empty caller binds it, an occupied caller opens another Window.
#[tauri::command]
pub(crate) async fn open_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    registry: State<'_, ApplicationRegistryState>,
    format_plugins: State<'_, FormatPluginRuntime>,
    mount_id: String,
    disposition: OpenRootDisposition,
) -> Result<PickWorkspaceRootResponse, String> {
    if mount_id.is_empty() {
        return Err(r#"{"code":"invalidIdentity","subject":"mount"}"#.to_owned());
    }
    let (mounted, connection, hdfs_capture) = registry
        .mounted_root_action(&mount_id)
        .await
        .map_err(|code| format!(r#"{{"code":"referenceNotFound","subject":"{code}"}}"#))?;
    if connection.access.sftp().is_some() {
        return open_sftp_mounted_root(
            &window,
            &state,
            &registry,
            &format_plugins,
            disposition,
            mounted,
            connection,
        )
        .await;
    }
    if matches!(
        &connection.access,
        prisena_core::application_settings::ConnectionAccessV1::Hdfs(_)
    ) {
        return open_hdfs_mounted_root(
            &window,
            &state,
            &registry,
            &format_plugins,
            disposition,
            mounted,
            connection,
            hdfs_capture.ok_or_else(|| "hdfsRootCaptureUnavailable".to_owned())?,
        )
        .await;
    }
    if connection.access.ftps().is_some() {
        return open_ftps_mounted_root(
            &window,
            &state,
            &registry,
            &format_plugins,
            disposition,
            mounted,
            connection,
        )
        .await;
    }
    let access = connection
        .access
        .s3()
        .ok_or_else(|| r#"{"code":"unsupportedProtocol","subject":"hdfs"}"#.to_owned())?;
    let mounted_scope = mounted
        .root
        .s3()
        .ok_or_else(|| r#"{"code":"unsupportedProtocol","subject":"hdfs"}"#.to_owned())?;
    let transport = access.transport;
    let display_bucket = mounted_scope.bucket.clone();
    registry
        .ensure_connection_credentials(&window, &connection.connection_id)
        .await?;
    let lease = registry
        .acquire_access_lease(AccessIntent {
            connection_id: connection.connection_id.clone(),
            connection_revision: connection.connection_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .map_err(|error| {
            let error = authority_error("mount", "mount", &error);
            format!(
                r#"{{"code":"permissionDenied","subject":"{}"}}"#,
                error.message
            )
        })?;
    let client = S3DiscoveryClient::from_access_lease(Arc::new(lease)).map_err(|error| {
        format!(
            r#"{{"code":"invalidAuthority","subject":"{}"}}"#,
            discovery_error("mount", "mount", error).message
        )
    })?;
    let facts = RemoteRootFacts {
        mount_id: mount_id.clone(),
        connection_id: connection.connection_id,
        connection_name: connection.display_name,
        connection_revision: connection.connection_revision,
        transport: transport.into(),
        file_open: prisena_core::workspace_root::RemoteRootFileOpen::Direct,
    };
    let display_path = format!("s3://{}/{}", display_bucket, client.prefix());
    state.bind_remote_workspace(
        window.app_handle(),
        window.label(),
        disposition,
        RemoteWorkspaceBinding {
            facts,
            display_name: mounted.display_name,
            display_path,
            client: Arc::new(client),
            recognition: format_plugins.remote_recognition(),
        },
    )
}

/// Mount one HDFS Root (HD-6), on the opt-in Storage Browser path only. It
/// is memory-only: no connection, no client and no secret is retained; the
/// explicit gesture may unlock the vault, and every Browser operation then
/// acquires its own material from the original Binding.
#[allow(clippy::too_many_arguments)]
async fn open_hdfs_mounted_root<R: Runtime>(
    window: &WebviewWindow<R>,
    state: &SelectedHostState,
    registry: &ApplicationRegistryState,
    format_plugins: &FormatPluginRuntime,
    disposition: OpenRootDisposition,
    mounted: prisena_core::connection_registry::MountedRootProjection,
    connection: prisena_core::connection_registry::ConnectionProjection,
    capture: prisena_core::connection_registry::hdfs_access::HdfsMountedRootCapture,
) -> Result<PickWorkspaceRootResponse, String> {
    if !prisena_core::workspace_browser::application::opt_in_enabled() {
        return Err(r#"{"code":"unsupportedProtocol","subject":"hdfs"}"#.to_owned());
    }
    let (
        prisena_core::application_settings::ConnectionAccessV1::Hdfs(access),
        prisena_core::application_settings::MountedRootScopeV1::Hdfs(root),
    ) = (&connection.access, &mounted.root)
    else {
        return Err("unsupportedConnectionProtocol".to_owned());
    };
    if !capture.matches(&mounted, &connection) {
        return Err("staleConnectionRevision".to_owned());
    }
    let owner = state.source_workbench(window)?;
    let preflight = registry
        .hdfs_browser_preflight(&connection.connection_id, &connection.connection_revision)
        .await
        .map_err(|_| "staleConnectionRevision".to_owned())?;
    // Binding a Root grants no credential lease. A paused Binding can still
    // show its saved path; the Driver refuses before any vault/KDC activity.
    if preflight.refusal.is_none() {
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        await_hdfs_root_unlock(
            &capture,
            mounted.mount_id.len() + connection.connection_revision.len(),
            async {
                vault.ensure_ready(window).await.map_err(|_| {
                    prisena_core::connection_registry::hdfs_access::HdfsAccessFailure::Credential(
                        prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                    )
                })
            },
        )
        .await
        .map_err(|failure| match failure {
            prisena_core::connection_registry::hdfs_access::HdfsAccessFailure::Authority => {
                "staleConnectionRevision".to_owned()
            }
            _ => "credentialUnavailable".to_owned(),
        })?;
    }
    let current_owner = state.source_workbench(window)?;
    if !Arc::ptr_eq(&owner, &current_owner) || !capture.matches(&mounted, &connection) {
        return Err("staleConnectionRevision".to_owned());
    }
    let endpoint = access.config().namenode().endpoint();
    let host = endpoint.host();
    let display_path = format!(
        "hdfs://{}:{}{}",
        if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        },
        endpoint.port(),
        root.root().absolute_path().as_str()
    );
    let activation =
        prisena_core::workspace_browser::application::HdfsRootActivationSeed::from_capture(capture)
            .map_err(|_| "hdfsRootCapacity".to_owned())?;
    state.bind_browser_remote_workspace(
        window.app_handle(),
        window.label(),
        disposition,
        BrowserRemoteBinding {
            facts: RemoteRootFacts {
                mount_id: mounted.mount_id,
                connection_id: connection.connection_id,
                connection_name: connection.display_name,
                connection_revision: connection.connection_revision,
                transport: prisena_core::workspace_root::RemoteRootTransport::HdfsGssapiPrivacy,
                file_open: prisena_core::workspace_root::RemoteRootFileOpen::None,
            },
            display_name: mounted.display_name,
            display_path,
            recognition: format_plugins.reader_recognition(),
            hdfs_activation: Some(activation),
        },
    )
}

/// Both native Root actions cross this exact unlock boundary with the original
/// registry capture. Unlocking the process vault itself grants no HDFS access.
pub(crate) async fn await_hdfs_root_unlock(
    capture: &prisena_core::connection_registry::hdfs_access::HdfsMountedRootCapture,
    retained_bytes: usize,
    unlock: impl std::future::Future<
        Output = Result<bool, prisena_core::connection_registry::hdfs_access::HdfsAccessFailure>,
    >,
) -> Result<(), prisena_core::connection_registry::hdfs_access::HdfsAccessFailure> {
    use prisena_core::connection_registry::hdfs_access::HdfsAccessFailure as Failure;
    if !capture.is_current() {
        return Err(Failure::Authority);
    }
    let unlocked =
        prisena_core::connection_registry::HdfsCheckUnlock::reserve(unlock, retained_bytes)?
            .await?;
    if !capture.is_current() {
        return Err(Failure::Authority);
    }
    if unlocked {
        Ok(())
    } else {
        Err(Failure::Canceled)
    }
}

/// HD-6: explicit Root Check. The native registry supplies the literal path,
/// while the core owns the single batch, current-Revision and drain proof.
#[tauri::command]
pub(crate) async fn check_hdfs_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    host: State<'_, SelectedHostState>,
    request: prisena_core::host_api::HdfsMountedRootCheckRequest,
) -> Result<prisena_core::workspace_browser::application::HdfsRootCheckReply, String> {
    use prisena_core::connection_registry::hdfs_access::HdfsAccessFailure as Failure;
    if !prisena_core::workspace_browser::application::opt_in_enabled() {
        return Err("unsupportedConnectionProtocol".to_owned());
    }
    if !request.valid() {
        return Err("invalidRequest".to_owned());
    }
    let (mount, connection, capture) = registry
        .mounted_root_action(&request.mount_id)
        .await
        .map_err(|_| "unknownMountedRoot".to_owned())?;
    if !matches!(
        &mount.root,
        prisena_core::application_settings::MountedRootScopeV1::Hdfs(_)
    ) || !matches!(
        &connection.access,
        prisena_core::application_settings::ConnectionAccessV1::Hdfs(_)
    ) {
        return Err("unsupportedConnectionProtocol".to_owned());
    }
    if connection.connection_revision != request.connection_revision {
        return Err("staleConnectionRevision".to_owned());
    }
    let capture = capture.ok_or_else(|| "unsupportedConnectionProtocol".to_owned())?;
    let owner = host.source_workbench(&window)?;
    let precondition = async {
        let budget = registry
            .hdfs_browser_preflight(&connection.connection_id, &request.connection_revision)
            .await?;
        if let Some(refusal) = budget.refusal {
            return Err(Failure::KdcBudget(refusal));
        }
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        let bytes =
            request.request_id.len() + request.mount_id.len() + request.connection_revision.len();
        await_hdfs_root_unlock(&capture, bytes, async {
            vault.ensure_ready(&window).await.map_err(|_| {
                Failure::Credential(
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                )
            })
        })
        .await?;
        let current = host
            .source_workbench(&window)
            .map_err(|_| Failure::Canceled)?;
        if !Arc::ptr_eq(&owner, &current) {
            return Err(Failure::Canceled);
        }
        Ok(())
    }
    .await;
    prisena_core::workspace_browser::application::check_hdfs_mounted_root(
        registry.inner(),
        owner,
        request,
        capture,
        precondition,
    )
    .await
    .map_err(|refusal| match refusal {
        prisena_core::workspace_browser::wire::BrowserCommandRefusal::StaleDirectoryBinding => {
            "staleConnectionRevision".to_owned()
        }
        _ => "hdfsMountedRootCheckUnavailable".to_owned(),
    })
}

async fn open_sftp_mounted_root<R: Runtime>(
    window: &WebviewWindow<R>,
    state: &SelectedHostState,
    registry: &ApplicationRegistryState,
    format_plugins: &FormatPluginRuntime,
    disposition: OpenRootDisposition,
    mounted: prisena_core::connection_registry::MountedRootProjection,
    connection: prisena_core::connection_registry::ConnectionProjection,
) -> Result<PickWorkspaceRootResponse, String> {
    if !prisena_core::workspace_browser::application::opt_in_enabled() {
        return Err(r#"{"code":"unsupportedProtocol","subject":"sftp"}"#.to_owned());
    }
    let (Some(access), Some(root)) = (connection.access.sftp(), mounted.root.sftp()) else {
        return Err(r#"{"code":"unsupportedProtocol","subject":"sftp"}"#.to_owned());
    };
    let host = if access.host().contains(':') {
        format!("[{}]", access.host())
    } else {
        access.host().to_owned()
    };
    let display_path = format!(
        "sftp://{}@{host}:{}{}",
        access.username(),
        access.port(),
        root.absolute_path()
    );
    registry
        .ensure_connection_credentials(window, &connection.connection_id)
        .await?;
    state.bind_browser_remote_workspace(
        window.app_handle(),
        window.label(),
        disposition,
        BrowserRemoteBinding {
            facts: RemoteRootFacts {
                mount_id: mounted.mount_id,
                connection_id: connection.connection_id,
                connection_name: connection.display_name,
                connection_revision: connection.connection_revision,
                transport: prisena_core::workspace_root::RemoteRootTransport::SshPinnedHostKey,
                file_open: prisena_core::workspace_root::RemoteRootFileOpen::captured_copy(),
            },
            display_name: mounted.display_name,
            display_path,
            recognition: format_plugins.remote_recognition(),
            hdfs_activation: None,
        },
    )
}

/// The SFTP Mounted Root Check (opt-in Storage Browser only): one budgeted
/// Driver operation that LSTATs the mount path in its parent (one READDIR
/// batch for `/`) and reads no file content. A host key it observes awaits
/// explicit native confirmation; a normal result is at most server-reported.
#[tauri::command]
pub(crate) async fn check_sftp_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    mount_id: String,
    connection_revision: String,
    request_id: String,
) -> Result<SftpMountedRootCheckResponse, String> {
    crate::connection_runtime::sftp_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    if !validate_request_id(&request_id) || mount_id.is_empty() || connection_revision.is_empty() {
        return Err("invalidRequest".to_owned());
    }
    let (_, connection) = registry
        .mounted_root_binding(&mount_id)
        .await
        .map_err(|_| "unknownMountedRoot".to_owned())?;
    if connection.access.sftp().is_none() {
        return Err("unsupportedConnectionProtocol".to_owned());
    }
    if connection.connection_revision != connection_revision {
        return Err("staleConnectionRevision".to_owned());
    }
    // An explicit user operation may unlock the vault; the check's own
    // acquisition never prompts.
    registry
        .ensure_connection_credentials(&window, &connection.connection_id)
        .await?;
    let report = prisena_core::workspace_browser::application::check_sftp_mounted_root(
        registry.inner(),
        &mount_id,
        &connection_revision,
    )
    .await
    .map_err(|refusal| match refusal {
        prisena_core::workspace_browser::wire::BrowserCommandRefusal::StaleDirectoryBinding => {
            "staleConnectionRevision".to_owned()
        }
        _ => "sftpMountedRootCheckUnavailable".to_owned(),
    })?;
    Ok(SftpMountedRootCheckResponse {
        request_id,
        mount_id,
        absolute_path: report.absolute_path,
        connection_revision,
        trust_epoch: report.trust_epoch,
        outcome: report.outcome,
    })
}

/// Mount one FTPS Root (WP11b), on the opt-in Storage Browser path only. It
/// is memory-only: no connection, no client and no secret is retained; the
/// explicit gesture may unlock the vault, and every Browser operation then
/// acquires its own password from the original Binding.
async fn open_ftps_mounted_root<R: Runtime>(
    window: &WebviewWindow<R>,
    state: &SelectedHostState,
    registry: &ApplicationRegistryState,
    format_plugins: &FormatPluginRuntime,
    disposition: OpenRootDisposition,
    mounted: prisena_core::connection_registry::MountedRootProjection,
    connection: prisena_core::connection_registry::ConnectionProjection,
) -> Result<PickWorkspaceRootResponse, String> {
    ftps_open_gate(prisena_core::workspace_browser::application::opt_in_enabled())?;
    let (Some(access), Some(root)) = (connection.access.ftps(), mounted.root.ftps()) else {
        return Err(r#"{"code":"unsupportedProtocol","subject":"ftps"}"#.to_owned());
    };
    let host = if access.host().contains(':') {
        format!("[{}]", access.host())
    } else {
        access.host().to_owned()
    };
    let display_path = format!(
        "ftps://{}@{host}:{}{}",
        access.username(),
        access.port(),
        root.absolute_path()
    );
    // A first contact reads no password (WP11b review P2-6): no unlock
    // sheet before the certificate is trusted.
    if ftps_needs_password(&connection) {
        registry
            .ensure_connection_credentials(window, &connection.connection_id)
            .await?;
    }
    state.bind_browser_remote_workspace(
        window.app_handle(),
        window.label(),
        disposition,
        BrowserRemoteBinding {
            facts: RemoteRootFacts {
                mount_id: mounted.mount_id,
                connection_id: connection.connection_id,
                connection_name: connection.display_name,
                connection_revision: connection.connection_revision,
                transport: prisena_core::workspace_root::RemoteRootTransport::FtpsPinnedCertificate,
                file_open: prisena_core::workspace_root::RemoteRootFileOpen::captured_copy(),
            },
            display_name: mounted.display_name,
            display_path,
            recognition: format_plugins.remote_recognition(),
            hdfs_activation: None,
        },
    )
}

/// Opening an FTPS Mount without the opt-in Storage Browser is refused like
/// an SFTP or HDFS one: default Local/S3 grants no protocol authority. A pure
/// function of the frozen protocol opt-in, so the refusal is testable.
fn ftps_open_gate(protocol_opt_in: bool) -> Result<(), String> {
    if protocol_opt_in {
        Ok(())
    } else {
        Err(r#"{"code":"unsupportedProtocol","subject":"ftps"}"#.to_owned())
    }
}

/// The FTPS Mounted Root Check (opt-in Storage Browser only): one budgeted
/// Driver operation that lists the Mount path with MLSD, stops after its
/// first batch and reads no file content. A certificate it observes awaits
/// explicit native confirmation; a directory result is at most what the
/// server reported, and 550 never proves absence.
#[tauri::command]
pub(crate) async fn check_ftps_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    registry: State<'_, ApplicationRegistryState>,
    mount_id: String,
    connection_revision: String,
    request_id: String,
) -> Result<FtpsMountedRootCheckResponse, String> {
    crate::connection_runtime::ftps_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    if !validate_request_id(&request_id) || mount_id.is_empty() || connection_revision.is_empty() {
        return Err("invalidRequest".to_owned());
    }
    let (_, connection) = registry
        .mounted_root_binding(&mount_id)
        .await
        .map_err(|_| "unknownMountedRoot".to_owned())?;
    if connection.access.ftps().is_none() {
        return Err("unsupportedConnectionProtocol".to_owned());
    }
    if connection.connection_revision != connection_revision {
        return Err("staleConnectionRevision".to_owned());
    }
    // An explicit user operation may unlock the vault; the check's own
    // acquisition never prompts. A first contact reads no password (WP11b
    // review P2-6), so it never asks to unlock either.
    if ftps_needs_password(&connection) {
        registry
            .ensure_connection_credentials(&window, &connection.connection_id)
            .await?;
    }
    let report = prisena_core::workspace_browser::application::check_ftps_mounted_root(
        registry.inner(),
        &mount_id,
        &connection_revision,
    )
    .await
    .map_err(|refusal| match refusal {
        prisena_core::workspace_browser::wire::BrowserCommandRefusal::StaleDirectoryBinding => {
            "staleConnectionRevision".to_owned()
        }
        _ => "ftpsMountedRootCheckUnavailable".to_owned(),
    })?;
    Ok(FtpsMountedRootCheckResponse {
        request_id,
        mount_id,
        absolute_path: report.absolute_path,
        connection_revision,
        trust_epoch: report.trust_epoch,
        outcome: report.outcome,
    })
}

/// Only a Connection with a trusted certificate signs in, so only then may
/// an explicit FTPS operation ask to unlock the vault.
fn ftps_needs_password(
    connection: &prisena_core::connection_registry::ConnectionProjection,
) -> bool {
    connection.certificate_trust.is_some()
}

#[cfg(test)]
mod ftps_gate_tests {
    use super::*;

    /// WP11b: without the opt-in Storage Browser, opening an FTPS Mount is
    /// refused with the HDFS/SFTP code, and Check Path with the gate's code.
    #[test]
    fn ftps_mounts_neither_open_nor_check_without_the_storage_browser() {
        assert_eq!(
            ftps_open_gate(false),
            Err(r#"{"code":"unsupportedProtocol","subject":"ftps"}"#.to_owned())
        );
        assert!(ftps_open_gate(true).is_ok());
        assert_eq!(
            crate::connection_runtime::ftps_gate(false, true),
            Err("unsupportedConnectionProtocol".to_owned())
        );
    }
}
