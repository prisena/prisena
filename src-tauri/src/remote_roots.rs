//! The host's own remote operations (ADR-0140): account-level Bucket
//! Discovery, AWS bucket-region resolution, the Mounted Root check and
//! mounting an object-store Workspace Root into a Window. Every reply is a
//! validated projection with a bounded read ledger; object bytes are read
//! only by the Worker that owns a Session.

use crate::connection_runtime::ApplicationRegistryState;
use crate::format_plugin_runtime::FormatPluginRuntime;
use crate::host::{RemoteWorkspaceBinding, SelectedHostState};

use prisena_core::connection_registry::{
    AccessIntent, ConnectionAuthorityError, ConnectionAvailability, RegistryDerivedTarget,
};
use prisena_core::host_api::{
    BucketDiscoveryResponse, BucketRegionResolutionResponse, MountedRootCheckResponse,
    OpenRootDisposition, PickWorkspaceRootResponse, RemoteCommandError,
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
    let (mounted, connection) = registry
        .mounted_root_binding(&mount_id)
        .await
        .map_err(|code| format!(r#"{{"code":"referenceNotFound","subject":"{code}"}}"#))?;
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
        transport,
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
