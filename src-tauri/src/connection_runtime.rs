//! Tauri composition for the application-wide Connection Authority.
//!
//! This module derives the native app-config directory and owner WebView
//! window. Requests contain only non-secret typed intent; static credential
//! bytes enter through the AppKit presenter and never through command payloads.

use crate::macos_credential_sheet::native_static_credential_presenter;
use crate::window_runtime::{CallerWorkbench, NativeWindowDirectory};
use prisena_core::application_preferences::{
    AppearanceMode, ApplicationSettingsView, CodeTheme, EffectiveQueryEngine, EvidenceSetting,
    OpenBudgetSetting, QueryEngineSetting, SettingsDomain, WorkerJobSetting,
};
use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, DamagedSettings, NativeSettings, RecoverableSettings,
    RegionBinding, SettingsRecoveryError, SettingsStartup, TransportSecurity, UnsupportedSettings,
};
use prisena_core::connection_registry::{
    AccessIntent, AccessLease, ConnectionAuthority, ConnectionAuthorityError,
    ConnectionChangeIntent, ConnectionCheckOutcome, ConnectionMutationOutcome,
    ConnectionRegistrySnapshot, CredentialChangeIntent, CredentialSourceIntent,
    NativeCredentialPresentationError, NativeCredentialStore, NativeCredentialStoreError,
    NativeCredentialStoreOperation, PreferenceMutation, RegistryDerivedTarget, RevocationOutcome,
    SessionAccessIntent,
};
use prisena_core::model::OpenBudgetPolicy;
use prisena_core::open_budget_config::open_budget_policy;
use prisena_core::query_engine_config::{EngineOption, engine_option_inventory};
use prisena_core::remote_access::{
    BucketDiscoveryContinuation, BucketDiscoveryError, BucketDiscoveryErrorCode,
    BucketDiscoveryPage, RemoteAccessErrorCode, RemoteReadBudgetPolicy, RemoteReadSummary,
    S3BucketDiscoveryClient,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{App, AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tokio::sync::Mutex;

#[derive(Clone)]
pub(crate) struct ApplicationRegistryState {
    runtime: Arc<Mutex<ApplicationRegistryRuntime>>,
    bucket_cursors: Arc<Mutex<BucketCursorRegistry>>,
}

pub(crate) struct PortableSettingsExport {
    pub(crate) document_revision: u64,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) struct RegistryReplacement {
    pub(crate) registry: ConnectionRegistrySnapshot,
    pub(crate) changed: bool,
    pub(crate) removed_connection_ids: Vec<String>,
    pub(crate) removed_mount_ids: Vec<String>,
}

const MAX_BUCKET_CURSORS: usize = 256;
const MAX_BUCKET_CURSORS_PER_CONNECTION_REVISION: usize = 4;
const BUCKET_CURSOR_IDLE_LIFETIME: Duration = Duration::from_secs(5 * 60);
const BUCKET_CURSOR_CHAIN_LIFETIME: Duration = Duration::from_secs(15 * 60);
const CONNECTION_REGISTRY_CHANGED_EVENT: &str = "prisena://connection-registry/changed";
const APPLICATION_SETTINGS_CHANGED_EVENT: &str = "prisena://application-settings/changed";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionRegistryChangedEvent {
    document_revision: u64,
}

pub(crate) fn emit_connection_registry_changed<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    document_revision: u64,
) {
    emit_connection_registry_changed_from_app(owner_window.app_handle(), document_revision);
}

pub(crate) fn emit_connection_registry_changed_from_app<R: Runtime>(
    app: &AppHandle<R>,
    document_revision: u64,
) {
    let _ = app.emit(
        CONNECTION_REGISTRY_CHANGED_EVENT,
        ConnectionRegistryChangedEvent { document_revision },
    );
}

/// Routes one durably committed settings state to every Prisena Window. Each
/// Window then applies it by the setting's Effect Timing Class, so Windows
/// never diverge on settings state.
pub(crate) fn emit_application_settings_changed<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    view: &ApplicationSettingsView,
) {
    let _ = owner_window
        .app_handle()
        .emit(APPLICATION_SETTINGS_CHANGED_EVENT, view);
}

pub(crate) fn native_appearance(mode: AppearanceMode) -> Option<tauri::Theme> {
    match mode {
        AppearanceMode::System => None,
        AppearanceMode::Light => Some(tauri::Theme::Light),
        AppearanceMode::Dark => Some(tauri::Theme::Dark),
    }
}

struct BucketCursorRegistry {
    entries: HashMap<String, BucketCursorEntry>,
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
}

#[derive(Clone, Eq, PartialEq)]
struct BucketCursorScope {
    owner_window: String,
    connection_id: String,
    connection_revision: String,
    task_id: String,
    name_prefix: Option<String>,
    region_filter: Option<String>,
    page_size: usize,
}

struct BucketCursorEntry {
    scope: BucketCursorScope,
    issued_at: Instant,
    chain_started: Instant,
    continuation: BucketDiscoveryContinuation,
}

struct TakenBucketCursor {
    chain_started: Instant,
    continuation: BucketDiscoveryContinuation,
}

impl ApplicationRegistryState {
    pub(crate) async fn reconcile_credential_cleanup(
        &self,
    ) -> Result<Option<ConnectionRegistrySnapshot>, String> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot().document_revision;
        let outcome = authority
            .reconcile_credential_cleanup()
            .await
            .map_err(|_| "credentialCleanupFailed".to_owned())?;
        Ok((outcome.document_revision != before).then(|| authority.snapshot()))
    }

    pub(crate) async fn application_settings_view(
        &self,
    ) -> Result<ApplicationSettingsView, String> {
        let runtime = self.runtime.lock().await;
        let authority = ready_authority_ref(&runtime)?;
        Ok(authority.application_settings_view())
    }

    /// The Open budget policy the committed settings describe, or `None` when
    /// no settings owner is available.
    pub(crate) async fn open_budget_policy(&self) -> Option<OpenBudgetPolicy> {
        let runtime = self.runtime.lock().await;
        let authority = ready_authority_ref(&runtime).ok()?;
        Some(open_budget_policy(authority.open_budget_settings()))
    }

    /// The Query Engine settings in effect, read once per Run. An unavailable
    /// registry yields no settings so the caller can fall back to the
    /// registered defaults rather than refusing the Run.
    pub(crate) async fn query_engine_settings(&self) -> Option<EffectiveQueryEngine> {
        let runtime = self.runtime.lock().await;
        let authority = ready_authority_ref(&runtime).ok()?;
        Some(authority.query_engine_settings())
    }

    pub(crate) async fn apply_preference_mutation(
        &self,
        expected_document_revision: u64,
        mutation: PreferenceMutation,
    ) -> Result<ApplicationSettingsView, String> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        authority
            .apply_preference_mutation(expected_document_revision, mutation)
            .map_err(safe_registry_exchange_error)
    }

    pub(crate) async fn export_portable_settings(&self) -> Result<PortableSettingsExport, String> {
        let runtime = self.runtime.lock().await;
        let authority = ready_authority_ref(&runtime)?;
        let document_revision = authority.snapshot().document_revision;
        let bytes = authority
            .export_portable_settings()
            .map_err(safe_registry_exchange_error)?;
        Ok(PortableSettingsExport {
            document_revision,
            bytes,
        })
    }

    pub(crate) async fn import_portable_settings(
        &self,
        expected_document_revision: u64,
        bytes: &[u8],
    ) -> Result<RegistryReplacement, String> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot();
        let registry = authority
            .import_portable_settings(expected_document_revision, bytes)
            .map_err(safe_registry_exchange_error)?;
        Ok(registry_replacement(before, registry))
    }

    pub(crate) async fn reset_settings(
        &self,
        expected_document_revision: u64,
    ) -> Result<RegistryReplacement, String> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot();
        let registry = authority
            .reset_settings(expected_document_revision)
            .map_err(safe_registry_exchange_error)?;
        Ok(registry_replacement(before, registry))
    }

    /// Resolves one committed Mount and exact current Connection Revision into
    /// a native-only prepared Root. Construction performs no remote request;
    /// Explorer listing remains the first bucket-scoped operation.
    pub(crate) async fn prepare_mounted_workspace_root(
        &self,
        mount_id: &str,
    ) -> Result<prisena_core::workspace_root::PreparedMountedWorkspaceRoot, String> {
        self.prepare_mounted_workspace_root_inner(mount_id, None)
            .await
    }

    async fn prepare_mounted_workspace_root_inner(
        &self,
        mount_id: &str,
        expected_connection_revision: Option<&str>,
    ) -> Result<prisena_core::workspace_root::PreparedMountedWorkspaceRoot, String> {
        let (mounted_root, lease) = {
            let mut runtime = self.runtime.lock().await;
            let authority = ready_authority(&mut runtime)?;
            let snapshot = authority.snapshot();
            let mounted_root = snapshot
                .mounted_roots
                .into_iter()
                .find(|mounted| mounted.mount_id == mount_id)
                .ok_or_else(|| "Mounted Root is unknown".to_owned())?;
            let connection = snapshot
                .connections
                .into_iter()
                .find(|connection| connection.connection_id == mounted_root.connection_id)
                .ok_or_else(|| "Mounted Root Connection is unavailable".to_owned())?;
            if expected_connection_revision
                .is_some_and(|expected| expected != connection.connection_revision)
            {
                return Err("staleConnectionRevision".to_owned());
            }
            let lease = authority
                .acquire(AccessIntent {
                    connection_id: connection.connection_id,
                    connection_revision: connection.connection_revision,
                    target: RegistryDerivedTarget::MountedRoot {
                        mount_id: mounted_root.mount_id.clone(),
                    },
                })
                .await
                .map_err(|error| error.to_string())?;
            (mounted_root, lease)
        };
        prisena_core::prepare_mounted_workspace_root(mounted_root, lease)
    }

    /// Resolves a new credential Generation only for the opaque exact-Revision
    /// intent minted by a live Session. No renderer payload can construct this
    /// value or supply credential material.
    pub(crate) async fn reacquire_session_access(
        &self,
        intent: SessionAccessIntent,
    ) -> Result<AccessLease, ConnectionAuthorityError> {
        let mut runtime = self.runtime.lock().await;
        let ApplicationRegistryRuntime::Ready(authority) = &mut *runtime else {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability:
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
            });
        };
        authority.reacquire_session(intent).await
    }

    async fn take_bucket_cursor(
        &self,
        cursor: &str,
        scope: &BucketCursorScope,
    ) -> Result<TakenBucketCursor, BucketDiscoveryErrorCode> {
        let mut cursors = self.bucket_cursors.lock().await;
        cursors.prune_expired();
        let Some(entry) = cursors.entries.get(cursor) else {
            return Err(BucketDiscoveryErrorCode::InvalidContinuation);
        };
        if &entry.scope != scope {
            return Err(BucketDiscoveryErrorCode::InvalidContinuation);
        }
        let entry = cursors
            .entries
            .remove(cursor)
            .expect("validated bucket cursor remains present");
        Ok(TakenBucketCursor {
            chain_started: entry.chain_started,
            continuation: entry.continuation,
        })
    }

    async fn insert_bucket_cursor(
        &self,
        scope: BucketCursorScope,
        continuation: BucketDiscoveryContinuation,
        chain_started: Option<Instant>,
    ) -> Result<String, BucketDiscoveryErrorCode> {
        let mut cursors = self.bucket_cursors.lock().await;
        cursors.prune_expired();
        let issued_at = (cursors.now)();
        let chain_started = chain_started.unwrap_or(issued_at);
        if issued_at.saturating_duration_since(chain_started) > BUCKET_CURSOR_CHAIN_LIFETIME {
            return Err(BucketDiscoveryErrorCode::InvalidContinuation);
        }
        let revision_cursor_count = cursors
            .entries
            .values()
            .filter(|entry| {
                entry.scope.connection_id == scope.connection_id
                    && entry.scope.connection_revision == scope.connection_revision
            })
            .count();
        if cursors.entries.len() >= MAX_BUCKET_CURSORS
            || revision_cursor_count >= MAX_BUCKET_CURSORS_PER_CONNECTION_REVISION
        {
            return Err(BucketDiscoveryErrorCode::CursorLimit);
        }
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).map_err(|_| BucketDiscoveryErrorCode::CursorLimit)?;
        let cursor = format!("bucket-cursor.{:032x}", u128::from_be_bytes(random));
        if cursors.entries.contains_key(&cursor) {
            return Err(BucketDiscoveryErrorCode::CursorLimit);
        }
        cursors.entries.insert(
            cursor.clone(),
            BucketCursorEntry {
                scope,
                issued_at,
                chain_started,
                continuation,
            },
        );
        Ok(cursor)
    }

    pub(crate) async fn invalidate_connection_bucket_cursors(&self, connection_id: &str) {
        self.bucket_cursors
            .lock()
            .await
            .entries
            .retain(|_, entry| entry.scope.connection_id != connection_id);
    }

    async fn invalidate_prior_revision_bucket_cursors(
        &self,
        connection_id: &str,
        current_connection_revision: &str,
    ) {
        self.bucket_cursors.lock().await.entries.retain(|_, entry| {
            entry.scope.connection_id != connection_id
                || entry.scope.connection_revision == current_connection_revision
        });
    }

    pub(crate) async fn invalidate_window_bucket_cursors(&self, owner_window: &str) {
        self.bucket_cursors
            .lock()
            .await
            .entries
            .retain(|_, entry| entry.scope.owner_window != owner_window);
    }
}

fn registry_replacement(
    before: ConnectionRegistrySnapshot,
    registry: ConnectionRegistrySnapshot,
) -> RegistryReplacement {
    RegistryReplacement {
        changed: registry.document_revision != before.document_revision,
        removed_connection_ids: before
            .connections
            .into_iter()
            .map(|connection| connection.connection_id)
            .collect(),
        removed_mount_ids: before
            .mounted_roots
            .into_iter()
            .map(|mounted| mounted.mount_id)
            .collect(),
        registry,
    }
}

fn safe_registry_exchange_error(error: ConnectionAuthorityError) -> String {
    match error {
        ConnectionAuthorityError::StaleDocumentRevision { .. } => {
            "staleSettingsDocumentRevision".to_owned()
        }
        ConnectionAuthorityError::PortableSettings(
            prisena_core::application_settings::PortableSettingsError::TooLarge,
        ) => "portableSettingsTooLarge".to_owned(),
        ConnectionAuthorityError::PortableSettings(_) => "portableSettingsInvalid".to_owned(),
        ConnectionAuthorityError::IdentityGeneration(_) => {
            "settingsIdentityGenerationFailed".to_owned()
        }
        _ => "settingsReplacementFailed".to_owned(),
    }
}

impl BucketCursorRegistry {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            now: Arc::new(Instant::now),
        }
    }

    #[cfg(test)]
    fn new_with_clock(now: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        Self {
            entries: HashMap::new(),
            now,
        }
    }

    fn prune_expired(&mut self) {
        let now = (self.now)();
        self.entries.retain(|_, entry| {
            now.saturating_duration_since(entry.issued_at) <= BUCKET_CURSOR_IDLE_LIFETIME
                && now.saturating_duration_since(entry.chain_started)
                    <= BUCKET_CURSOR_CHAIN_LIFETIME
        });
    }
}

enum ApplicationRegistryRuntime {
    Ready(ConnectionAuthority),
    SecondProcessLock,
    UnsupportedVersion(UnsupportedSettings),
    RecoveryRequired {
        settings: RecoverableSettings,
        native_credential_store: NativeCredentialStore,
    },
    Damaged {
        _owner: DamagedSettings,
    },
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ConnectionRegistryRuntimeProjection {
    Ready {
        registry: ConnectionRegistrySnapshot,
    },
    SecondProcessLock,
    UnsupportedVersion {
        schema_version: u64,
    },
    RecoveryRequired {
        document_revision: u64,
    },
    Damaged,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ConnectionMutationRequest {
    CreateConnection {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "displayName")]
        display_name: String,
        #[serde(rename = "presentationOrder")]
        presentation_order: u32,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        #[serde(rename = "credentialSource")]
        credential_source: CredentialSourceRequest,
    },
    UpdateConnectionPresentation {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        #[serde(rename = "presentationOrder")]
        presentation_order: u32,
    },
    ReplaceConnectionAccess {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "expectedConnectionRevision")]
        expected_connection_revision: String,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential: CredentialChangeRequest,
    },
    DeleteConnection {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "expectedConnectionRevision")]
        expected_connection_revision: String,
    },
    CreateMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        bucket: String,
        prefix: String,
        #[serde(rename = "regionBinding")]
        region_binding: RegionBinding,
    },
    UpdateMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "mountId")]
        mount_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        bucket: String,
        prefix: String,
        #[serde(rename = "regionBinding")]
        region_binding: RegionBinding,
    },
    ForgetMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "mountId")]
        mount_id: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum CredentialSourceRequest {
    KeychainStatic {},
    EnvironmentOnly {},
    SharedStaticProfile {
        #[serde(rename = "profileName")]
        profile_name: String,
    },
    Anonymous {},
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum CredentialChangeRequest {
    KeepCurrent {},
    Replace { source: CredentialSourceRequest },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionCheckResponse {
    request_id: String,
    outcome: ConnectionCheckOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionRevocationResponse {
    request_id: String,
    outcome: RevocationOutcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BucketDiscoveryCapabilityState {
    Available,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketDiscoveryResponse {
    request_id: String,
    task_id: String,
    capability: BucketDiscoveryCapabilityState,
    page: BucketDiscoveryPage,
    remote_read_summary: RemoteReadSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketDiscoveryCommandError {
    request_id: String,
    task_id: String,
    code: BucketDiscoveryErrorCode,
    retryable: bool,
    safe_message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BucketRegionResolutionProof {
    AwsHeadBucketRegionHeader,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketRegionResolutionResponse {
    request_id: String,
    task_id: String,
    connection_revision: String,
    bucket: String,
    region: String,
    proof: BucketRegionResolutionProof,
    status: &'static str,
    remote_read_summary: RemoteReadSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketRegionResolutionCommandError {
    request_id: String,
    task_id: String,
    code: BucketDiscoveryErrorCode,
    retryable: bool,
    safe_message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MountedRootCheckErrorCode {
    InvalidRequest,
    StaleConnectionRevision,
    StaleRootGeneration,
    CredentialUnavailable,
    CredentialExpired,
    AuthenticationFailed,
    PermissionDenied,
    EndpointUnavailable,
    OperationExpired,
    BoundedWorkExceeded,
    RedirectRejected,
    InvalidResponse,
    Revoked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MountedRootCheckProof {
    HeadBucket,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MountedRootCheckResponse {
    request_id: String,
    task_id: String,
    mount_id: String,
    connection_revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    root_generation: Option<u64>,
    proof: MountedRootCheckProof,
    status: &'static str,
    remote_read_summary: RemoteReadSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MountedRootCheckCommandError {
    request_id: String,
    task_id: String,
    code: MountedRootCheckErrorCode,
    retryable: bool,
    safe_message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

pub(crate) fn install_application_registry<R: Runtime>(
    app: &mut App<R>,
    native_credential_store: NativeCredentialStore,
) {
    let runtime = match app.path().app_config_dir() {
        Ok(directory) => match NativeSettings::open(&directory) {
            Ok(SettingsStartup::FirstRun(settings) | SettingsStartup::Ready(settings)) => {
                ApplicationRegistryRuntime::Ready(
                    ConnectionAuthority::new_with_native_credential_store(
                        settings,
                        native_credential_store,
                    ),
                )
            }
            Ok(SettingsStartup::SecondProcessLock) => ApplicationRegistryRuntime::SecondProcessLock,
            Ok(SettingsStartup::UnsupportedVersion(settings)) => {
                ApplicationRegistryRuntime::UnsupportedVersion(settings)
            }
            Ok(SettingsStartup::RecoveryRequired(settings)) => {
                ApplicationRegistryRuntime::RecoveryRequired {
                    settings,
                    native_credential_store,
                }
            }
            Ok(SettingsStartup::Damaged(settings)) => {
                ApplicationRegistryRuntime::Damaged { _owner: settings }
            }
            Ok(_) => ApplicationRegistryRuntime::Unavailable,
            Err(_) => ApplicationRegistryRuntime::Unavailable,
        },
        Err(_) => ApplicationRegistryRuntime::Unavailable,
    };
    let state = ApplicationRegistryState {
        runtime: Arc::new(Mutex::new(runtime)),
        bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
    };
    app.manage(state.clone());
    // Adopt the committed Open budget policy before any Window opens a source,
    // so a restart honors the stored limits rather than the defaults.
    let window_directory = app.state::<NativeWindowDirectory>().inner().clone();
    let appearance_app = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(view) = state.application_settings_view().await {
            appearance_app.set_theme(native_appearance(view.appearance.mode.value));
        }
        if let Some(policy) = state.open_budget_policy().await {
            window_directory.replace_open_budget_policy(&policy).await;
        }
        let mut runtime = state.runtime.lock().await;
        if let ApplicationRegistryRuntime::Ready(authority) = &mut *runtime {
            let _ = authority.reconcile_credential_cleanup().await;
        }
    });
}

#[cfg(test)]
pub(crate) fn unavailable_application_registry_for_test() -> ApplicationRegistryState {
    ApplicationRegistryState {
        runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Unavailable)),
        bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
    }
}

#[tauri::command]
pub(crate) async fn get_connection_registry(
    state: State<'_, ApplicationRegistryState>,
) -> Result<ConnectionRegistryRuntimeProjection, String> {
    let runtime = state.runtime.lock().await;
    Ok(match &*runtime {
        ApplicationRegistryRuntime::Ready(authority) => {
            ConnectionRegistryRuntimeProjection::Ready {
                registry: authority.snapshot(),
            }
        }
        ApplicationRegistryRuntime::SecondProcessLock => {
            ConnectionRegistryRuntimeProjection::SecondProcessLock
        }
        ApplicationRegistryRuntime::UnsupportedVersion(settings) => {
            ConnectionRegistryRuntimeProjection::UnsupportedVersion {
                schema_version: settings.schema_version(),
            }
        }
        ApplicationRegistryRuntime::RecoveryRequired { settings, .. } => {
            ConnectionRegistryRuntimeProjection::RecoveryRequired {
                document_revision: settings.snapshot().document_revision(),
            }
        }
        ApplicationRegistryRuntime::Damaged { .. } => ConnectionRegistryRuntimeProjection::Damaged,
        ApplicationRegistryRuntime::Unavailable => ConnectionRegistryRuntimeProjection::Unavailable,
    })
}

#[tauri::command]
pub(crate) async fn recover_connection_registry<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
) -> Result<ConnectionRegistryRuntimeProjection, String> {
    let (settings, native_credential_store) = {
        let mut runtime = state.runtime.lock().await;
        match std::mem::replace(&mut *runtime, ApplicationRegistryRuntime::Unavailable) {
            ApplicationRegistryRuntime::RecoveryRequired {
                settings,
                native_credential_store,
            } => (settings, native_credential_store),
            other => {
                *runtime = other;
                return Err("settingsRecoveryNotRequired".to_owned());
            }
        }
    };

    let recovered = tauri::async_runtime::spawn_blocking(move || settings.recover())
        .await
        .map_err(|_| "settingsRecoveryFailed".to_owned())?
        .map_err(safe_settings_recovery_error)?;
    let mut authority =
        ConnectionAuthority::new_with_native_credential_store(recovered, native_credential_store);
    let _ = authority.reconcile_credential_cleanup().await;
    let registry = authority.snapshot();
    let document_revision = registry.document_revision;
    {
        let mut runtime = state.runtime.lock().await;
        *runtime = ApplicationRegistryRuntime::Ready(authority);
    }
    emit_connection_registry_changed(&owner_window, document_revision);
    Ok(ConnectionRegistryRuntimeProjection::Ready { registry })
}

fn safe_settings_recovery_error(error: SettingsRecoveryError) -> String {
    match error {
        SettingsRecoveryError::PrimaryChanged => "settingsRecoveryPrimaryChanged".to_owned(),
        SettingsRecoveryError::Io(_) => "settingsRecoveryFailed".to_owned(),
        SettingsRecoveryError::CommitIndeterminate(_) => {
            "settingsRecoveryCommitIndeterminate".to_owned()
        }
        _ => "settingsRecoveryFailed".to_owned(),
    }
}

/// One admitted settings intent. Every exposed setting has its own named
/// variant, so no unvalidated configuration key can cross the command boundary.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum PreferenceMutationRequest {
    SetAppearanceMode { value: Option<AppearanceMode> },
    SetCodeTheme { value: Option<CodeTheme> },
    SetMemoryLimitMib { value: Option<u64> },
    SetDiskSpill { value: Option<bool> },
    SetTargetPartitions { value: Option<u32> },
    SetBatchSize { value: Option<u32> },
    SetParquetPushdownFilters { value: Option<bool> },
    SetSessionRetainedMib { value: Option<u64> },
    SetProcessRetainedMib { value: Option<u64> },
    SetProcessSessions { value: Option<u32> },
    SetOpenDeadlineSeconds { value: Option<u64> },
    SetEvidenceWindowRows { value: Option<u32> },
    SetWorkerOpenConcurrency { value: Option<u64> },
    SetWorkerQueryConcurrency { value: Option<u64> },
    SetWorkerGenerateConcurrency { value: Option<u64> },
    SetWorkerLiveReadConcurrency { value: Option<u64> },
    SetWorkerQueuedJobs { value: Option<u64> },
    SetWorkerQueuedJobsPerWindow { value: Option<u64> },
    SetWorkerQueuedParametersMib { value: Option<u64> },
    SetWorkerControlTimeoutSeconds { value: Option<u64> },
    SetWorkerTransferTimeoutSeconds { value: Option<u64> },
    SetWorkerCredentialWaitSeconds { value: Option<u64> },
    SetWorkerCancelDrainSeconds { value: Option<u64> },
    SetWorkerQueryExecutionSeconds { value: Option<u64> },
    SetWorkerGenerateExecutionSeconds { value: Option<u64> },
    SetWorkerResultRows { value: Option<u64> },
    SetWorkerResultBatchSummaries { value: Option<u64> },
    SetWorkerResultCellCharacters { value: Option<u64> },
    SetWorkerResultPayloadMib { value: Option<u64> },
    SetWorkerUnclaimedResultSeconds { value: Option<u64> },
    SetWorkerUnclaimedResults { value: Option<u64> },
    SetWorkerUnclaimedResultMib { value: Option<u64> },
    ResetDomain { domain: SettingsDomain },
}

impl From<PreferenceMutationRequest> for PreferenceMutation {
    fn from(request: PreferenceMutationRequest) -> Self {
        match request {
            PreferenceMutationRequest::SetAppearanceMode { value } => {
                Self::SetAppearanceMode { mode: value }
            }
            PreferenceMutationRequest::SetCodeTheme { value } => {
                Self::SetCodeTheme { theme: value }
            }
            PreferenceMutationRequest::SetMemoryLimitMib { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::MemoryLimitMib(value),
            },
            PreferenceMutationRequest::SetDiskSpill { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::DiskSpill(value),
            },
            PreferenceMutationRequest::SetTargetPartitions { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::TargetPartitions(value),
                }
            }
            PreferenceMutationRequest::SetBatchSize { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::BatchSize(value),
            },
            PreferenceMutationRequest::SetParquetPushdownFilters { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::ParquetPushdownFilters(value),
                }
            }
            PreferenceMutationRequest::SetSessionRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::SessionRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::ProcessRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessSessions { value } => Self::SetOpenBudgetSetting {
                setting: OpenBudgetSetting::ProcessSessions(value),
            },
            PreferenceMutationRequest::SetOpenDeadlineSeconds { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::OpenDeadlineSeconds(value),
                }
            }
            PreferenceMutationRequest::SetEvidenceWindowRows { value } => {
                Self::SetEvidenceSetting {
                    setting: EvidenceSetting::WindowRows(value),
                }
            }
            PreferenceMutationRequest::SetWorkerOpenConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::OpenConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerLiveReadConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::LiveReadConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedJobs { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::QueuedJobs(value),
            },
            PreferenceMutationRequest::SetWorkerQueuedJobsPerWindow { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedJobsPerWindow(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedParametersMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedParametersMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerControlTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ControlTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerTransferTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::TransferTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCredentialWaitSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CredentialWaitSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCancelDrainSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CancelDrainSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultRows { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::ResultRows(value),
            },
            PreferenceMutationRequest::SetWorkerResultBatchSummaries { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultBatchSummaries(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultCellCharacters { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultCellCharacters(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultPayloadMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultPayloadMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResults { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResults(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultMib(value),
                }
            }
            PreferenceMutationRequest::ResetDomain { domain } => {
                Self::ResetSettingsDomain { domain }
            }
        }
    }
}

/// Projects every application-wide setting together with the revision a later
/// mutation must present.
#[tauri::command]
pub(crate) async fn read_application_settings(
    state: State<'_, ApplicationRegistryState>,
) -> Result<ApplicationSettingsView, String> {
    state.application_settings_view().await
}

/// Projects the pinned engine's complete configuration for the settings in
/// effect. This reads the engine; it stores nothing and admits no new key.
#[tauri::command]
pub(crate) async fn read_engine_options(
    state: State<'_, ApplicationRegistryState>,
) -> Result<Vec<EngineOption>, String> {
    let settings = state.query_engine_settings().await.unwrap_or_default();
    engine_option_inventory(settings).map_err(|_| "engineOptionsUnavailable".to_owned())
}

/// Commits one typed settings intent against the exact current Settings
/// Document Revision, then routes the committed state to every Window.
#[tauri::command]
pub(crate) async fn apply_application_settings_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    window_directory: State<'_, NativeWindowDirectory>,
    expected_document_revision: u64,
    mutation: PreferenceMutationRequest,
) -> Result<ApplicationSettingsView, String> {
    let view = state
        .apply_preference_mutation(expected_document_revision, mutation.into())
        .await?;
    // Opening & Resources applies natively rather than in the WebView, so the
    // committed policy is routed to every Window for its next Open Attempt.
    if let Some(policy) = state.open_budget_policy().await {
        window_directory.replace_open_budget_policy(&policy).await;
    }
    owner_window
        .app_handle()
        .set_theme(native_appearance(view.appearance.mode.value));
    emit_application_settings_changed(&owner_window, &view);
    Ok(view)
}

#[tauri::command]
pub(crate) async fn apply_connection_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    mutation: ConnectionMutationRequest,
) -> Result<ConnectionMutationOutcome, String> {
    let requires_native_static = mutation.requires_native_static_handoff();
    let invalidate_connection = mutation.discovery_invalidation_connection_id();
    let window_directory = owner_window
        .state::<NativeWindowDirectory>()
        .inner()
        .clone();
    let intent = ConnectionChangeIntent::from(mutation);
    let mut runtime = state.runtime.lock().await;
    let authority = ready_authority(&mut runtime)?;
    let invalidated_mount_ids = runtime_root_invalidation_mount_ids(&intent, &authority.snapshot());
    let outcome = if requires_native_static {
        authority
            .apply_with_native_static_handoff(
                intent,
                native_static_credential_presenter(owner_window.clone()),
            )
            .await
            .map_err(safe_connection_mutation_error)
    } else {
        authority
            .apply(intent)
            .map_err(safe_connection_mutation_error)
    };
    drop(runtime);
    let changed = matches!(
        &outcome,
        Ok(ConnectionMutationOutcome::Applied(receipt)) if receipt.changed
    );
    if changed && let Some(connection_id) = invalidate_connection {
        state
            .invalidate_connection_bucket_cursors(&connection_id)
            .await;
    }
    if changed {
        window_directory
            .invalidate_mounted_roots(&invalidated_mount_ids)
            .await;
    }
    let reconciled_registry = if changed {
        state.reconcile_credential_cleanup().await.ok().flatten()
    } else {
        None
    };
    if let Ok(ConnectionMutationOutcome::Applied(receipt)) = &outcome
        && receipt.changed
    {
        // The durable mutation has already committed, so an event transport
        // failure must never invite a duplicate retry. Each Window treats this
        // non-secret revision as an invalidation hint and rereads authority.
        emit_connection_registry_changed(
            &owner_window,
            reconciled_registry
                .as_ref()
                .map_or(receipt.document_revision, |registry| {
                    registry.document_revision
                }),
        );
    }
    outcome
}

fn safe_connection_mutation_error(error: ConnectionAuthorityError) -> String {
    match error {
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::MissingEntitlement,
        } => "keychainSigningRequired".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Locked,
        } => "keychainLocked".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Duplicate,
        } => "keychainBindingConflict".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Misconfigured,
        } => "keychainMisconfigured".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Missing | NativeCredentialStoreError::Unavailable,
        } => "keychainUnavailable".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::InvalidInput,
        } => "keychainCredentialInvalid".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation { .. } => {
            "keychainSheetUnavailable".to_owned()
        }
        ConnectionAuthorityError::NativeCredentialCompensationFailed { .. } => {
            "keychainCompensationFailed".to_owned()
        }
        ConnectionAuthorityError::StaleDocumentRevision { .. } => {
            "staleSettingsDocumentRevision".to_owned()
        }
        ConnectionAuthorityError::StaleConnectionRevision { .. } => {
            "staleConnectionRevision".to_owned()
        }
        _ => "connectionMutationFailed".to_owned(),
    }
}

fn runtime_root_invalidation_mount_ids(
    intent: &ConnectionChangeIntent,
    snapshot: &ConnectionRegistrySnapshot,
) -> Vec<String> {
    match intent {
        ConnectionChangeIntent::ReplaceConnectionAccess { connection_id, .. }
        | ConnectionChangeIntent::DeleteConnection { connection_id, .. } => snapshot
            .mounted_roots
            .iter()
            .filter(|mounted| &mounted.connection_id == connection_id)
            .map(|mounted| mounted.mount_id.clone())
            .collect(),
        ConnectionChangeIntent::UpdateMountedRoot { mount_id, .. }
        | ConnectionChangeIntent::ForgetMountedRoot { mount_id, .. } => vec![mount_id.clone()],
        ConnectionChangeIntent::CreateConnection { .. }
        | ConnectionChangeIntent::UpdateConnectionPresentation { .. }
        | ConnectionChangeIntent::CreateMountedRoot { .. } => Vec::new(),
        _ => snapshot
            .mounted_roots
            .iter()
            .map(|mounted| mounted.mount_id.clone())
            .collect(),
    }
}

#[tauri::command]
pub(crate) async fn check_connection(
    state: State<'_, ApplicationRegistryState>,
    connection_id: String,
    connection_revision: String,
    request_id: String,
) -> Result<ConnectionCheckResponse, String> {
    validate_request_id(&request_id)?;
    let runtime = state.runtime.lock().await;
    let authority = ready_authority_ref(&runtime)?;
    let outcome = authority
        .check_current(&connection_id, &connection_revision)
        .await
        .map_err(|error| error.to_string())?;
    Ok(ConnectionCheckResponse {
        request_id,
        outcome,
    })
}

/// Optional account-level discovery. A continuation token never crosses IPC:
/// the WebView receives only a random owner-Window-bound cursor identity.
#[tauri::command]
// Tauri exposes command arguments as individually named IPC fields. The
// implementation immediately folds them into one validated cursor scope.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn discover_buckets<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    connection_id: String,
    connection_revision: String,
    request_id: String,
    task_id: String,
    name_prefix: Option<String>,
    region_filter: Option<String>,
    page_size: usize,
    cursor: Option<String>,
) -> Result<BucketDiscoveryResponse, BucketDiscoveryCommandError> {
    if validate_request_id(&request_id).is_err() || validate_request_id(&task_id).is_err() {
        return Err(bucket_discovery_command_error(
            request_id,
            task_id,
            BucketDiscoveryErrorCode::InvalidRequest,
            false,
        ));
    }

    let cursor_scope = BucketCursorScope {
        owner_window: owner_window.label().to_owned(),
        connection_id: connection_id.clone(),
        connection_revision: connection_revision.clone(),
        task_id: task_id.clone(),
        name_prefix: name_prefix.clone(),
        region_filter: region_filter.clone(),
        page_size,
    };

    let (result, chain_started) = if let Some(cursor) = cursor {
        let taken_cursor = state
            .take_bucket_cursor(&cursor, &cursor_scope)
            .await
            .map_err(|code| {
                bucket_discovery_command_error(request_id.clone(), task_id.clone(), code, false)
            })?;
        let result = taken_cursor
            .continuation
            .next_page()
            .await
            .map_err(|error| {
                bucket_discovery_transport_error(request_id.clone(), task_id.clone(), error)
            })?;
        (result, Some(taken_cursor.chain_started))
    } else {
        let lease = {
            let mut runtime = state.runtime.lock().await;
            ready_authority(&mut runtime)
                .map_err(|_| {
                    bucket_discovery_command_error(
                        request_id.clone(),
                        task_id.clone(),
                        BucketDiscoveryErrorCode::CredentialUnavailable,
                        false,
                    )
                })?
                .acquire_bucket_discovery(&connection_id, &connection_revision)
                .await
                .map_err(|error| {
                    bucket_discovery_authority_error(request_id.clone(), task_id.clone(), error)
                })?
        };
        let client = S3BucketDiscoveryClient::from_lease(lease, RemoteReadBudgetPolicy::default())
            .map_err(|error| {
                bucket_discovery_transport_error(request_id.clone(), task_id.clone(), error)
            })?;
        let result = client
            .discover_buckets(name_prefix.clone(), region_filter.clone(), page_size)
            .await
            .map_err(|error| {
                bucket_discovery_transport_error(request_id.clone(), task_id.clone(), error)
            })?;
        (result, None)
    };

    let next_cursor = match result.continuation {
        Some(continuation) => Some(
            state
                .insert_bucket_cursor(cursor_scope, continuation, chain_started)
                .await
                .map_err(|code| {
                    bucket_discovery_command_error(request_id.clone(), task_id.clone(), code, false)
                })?,
        ),
        None => None,
    };
    Ok(BucketDiscoveryResponse {
        request_id,
        task_id,
        capability: BucketDiscoveryCapabilityState::Available,
        page: result.page,
        remote_read_summary: result.remote_read_summary,
        next_cursor,
    })
}

/// Resolves an AWS bucket's region for one owner-Window Mount task. The
/// invoking WebviewWindow supplies the owner identity; the renderer cannot
/// redirect the task to another Window or provide an endpoint/credential.
#[tauri::command]
pub(crate) async fn resolve_aws_bucket_region<R: Runtime>(
    _owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    connection_id: String,
    connection_revision: String,
    bucket: String,
    request_id: String,
    task_id: String,
) -> Result<BucketRegionResolutionResponse, BucketRegionResolutionCommandError> {
    if validate_request_id(&request_id).is_err()
        || validate_request_id(&task_id).is_err()
        || connection_id.is_empty()
        || connection_revision.is_empty()
        || bucket.is_empty()
        || bucket.len() > 255
        || bucket.trim() != bucket
        || bucket.chars().any(char::is_control)
    {
        return Err(bucket_region_resolution_error(
            request_id,
            task_id,
            BucketDiscoveryErrorCode::InvalidRequest,
            false,
        ));
    }

    let lease = {
        let mut runtime = state.runtime.lock().await;
        let authority = ready_authority(&mut runtime).map_err(|_| {
            bucket_region_resolution_error(
                request_id.clone(),
                task_id.clone(),
                BucketDiscoveryErrorCode::CredentialUnavailable,
                false,
            )
        })?;
        let snapshot = authority.snapshot();
        let Some(connection) = snapshot
            .connections
            .iter()
            .find(|connection| connection.connection_id == connection_id)
        else {
            return Err(bucket_region_resolution_error(
                request_id,
                task_id,
                BucketDiscoveryErrorCode::InvalidRequest,
                false,
            ));
        };
        if connection.connection_revision != connection_revision {
            return Err(bucket_region_resolution_error(
                request_id,
                task_id,
                BucketDiscoveryErrorCode::StaleConnectionRevision,
                false,
            ));
        }
        if !matches!(connection.endpoint, ConnectionEndpoint::AwsRegional { .. }) {
            return Err(bucket_region_resolution_error(
                request_id,
                task_id,
                BucketDiscoveryErrorCode::Unsupported,
                false,
            ));
        }
        authority
            .acquire_bucket_discovery(&connection_id, &connection_revision)
            .await
            .map_err(|error| {
                bucket_region_resolution_authority_error(request_id.clone(), task_id.clone(), error)
            })?
    };

    let client = S3BucketDiscoveryClient::from_lease(lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            bucket_region_resolution_transport_error(request_id.clone(), task_id.clone(), error)
        })?;
    let resolution = client
        .resolve_aws_bucket_region(&bucket)
        .await
        .map_err(|error| {
            bucket_region_resolution_transport_error(request_id.clone(), task_id.clone(), error)
        })?;

    let still_current = {
        let runtime = state.runtime.lock().await;
        ready_authority_ref(&runtime)
            .ok()
            .and_then(|authority| {
                authority
                    .snapshot()
                    .connections
                    .into_iter()
                    .find(|connection| connection.connection_id == connection_id)
            })
            .is_some_and(|connection| {
                connection.connection_revision == connection_revision
                    && matches!(connection.endpoint, ConnectionEndpoint::AwsRegional { .. })
            })
    };
    if !still_current || resolution.connection_revision != connection_revision {
        return Err(bucket_region_resolution_error(
            request_id,
            task_id,
            BucketDiscoveryErrorCode::StaleConnectionRevision,
            false,
        ));
    }

    Ok(BucketRegionResolutionResponse {
        request_id,
        task_id,
        connection_revision,
        bucket,
        region: resolution.region,
        proof: BucketRegionResolutionProof::AwsHeadBucketRegionHeader,
        status: "resolved",
        remote_read_summary: resolution.remote_read_summary,
    })
}

/// Proves only that the exact current Connection Revision can complete one
/// bucket-scoped HeadBucket request. It is neither an account-wide auth probe
/// nor permission proof for the mounted prefix or later object reads.
#[tauri::command]
pub(crate) async fn check_mounted_root(
    workbench: CallerWorkbench,
    state: State<'_, ApplicationRegistryState>,
    mount_id: String,
    connection_revision: String,
    request_id: String,
    task_id: String,
    root_generation: Option<u64>,
) -> Result<MountedRootCheckResponse, MountedRootCheckCommandError> {
    if validate_request_id(&request_id).is_err()
        || validate_request_id(&task_id).is_err()
        || mount_id.is_empty()
        || connection_revision.is_empty()
    {
        return Err(mounted_root_check_error(
            request_id,
            task_id,
            MountedRootCheckErrorCode::InvalidRequest,
            false,
        ));
    }
    if let Some(generation) = root_generation
        && !prisena_core::mounted_workspace_root_generation_matches(
            workbench.inner(),
            &mount_id,
            generation,
        )
        .await
    {
        return Err(mounted_root_check_error(
            request_id,
            task_id,
            MountedRootCheckErrorCode::StaleRootGeneration,
            false,
        ));
    }

    let prepared = state
        .prepare_mounted_workspace_root_inner(&mount_id, Some(&connection_revision))
        .await
        .map_err(|error| {
            let code = if error == "staleConnectionRevision" {
                MountedRootCheckErrorCode::StaleConnectionRevision
            } else if error.contains("Credential") || error.contains("credential") {
                MountedRootCheckErrorCode::CredentialUnavailable
            } else {
                MountedRootCheckErrorCode::InvalidRequest
            };
            mounted_root_check_error(request_id.clone(), task_id.clone(), code, false)
        })?;
    let remote_read_summary = prisena_core::check_prepared_mounted_workspace_root(&prepared)
        .await
        .map_err(|error| {
            mounted_root_transport_error(request_id.clone(), task_id.clone(), error)
        })?;
    if let Some(generation) = root_generation
        && !prisena_core::mounted_workspace_root_generation_matches(
            workbench.inner(),
            &mount_id,
            generation,
        )
        .await
    {
        return Err(mounted_root_check_error(
            request_id,
            task_id,
            MountedRootCheckErrorCode::StaleRootGeneration,
            false,
        ));
    }
    Ok(MountedRootCheckResponse {
        request_id,
        task_id,
        mount_id,
        connection_revision,
        root_generation,
        proof: MountedRootCheckProof::HeadBucket,
        status: "available",
        remote_read_summary,
    })
}

#[tauri::command]
pub(crate) async fn revoke_previous_connection_revisions(
    state: State<'_, ApplicationRegistryState>,
    connection_id: String,
    current_connection_revision: String,
    request_id: String,
) -> Result<ConnectionRevocationResponse, String> {
    validate_request_id(&request_id)?;
    let mut runtime = state.runtime.lock().await;
    let authority = ready_authority(&mut runtime)?;
    let outcome = authority
        .revoke_previous(&connection_id, &current_connection_revision)
        .map_err(|error| error.to_string())?;
    drop(runtime);
    state
        .invalidate_prior_revision_bucket_cursors(&connection_id, &current_connection_revision)
        .await;
    Ok(ConnectionRevocationResponse {
        request_id,
        outcome,
    })
}

fn ready_authority(
    runtime: &mut ApplicationRegistryRuntime,
) -> Result<&mut ConnectionAuthority, String> {
    match runtime {
        ApplicationRegistryRuntime::Ready(authority) => Ok(authority),
        _ => Err("Connection registry is unavailable".to_owned()),
    }
}

fn ready_authority_ref(
    runtime: &ApplicationRegistryRuntime,
) -> Result<&ConnectionAuthority, String> {
    match runtime {
        ApplicationRegistryRuntime::Ready(authority) => Ok(authority),
        _ => Err("Connection registry is unavailable".to_owned()),
    }
}

fn bucket_discovery_authority_error(
    request_id: String,
    task_id: String,
    error: ConnectionAuthorityError,
) -> BucketDiscoveryCommandError {
    let code = match error {
        ConnectionAuthorityError::StaleConnectionRevision { .. } => {
            BucketDiscoveryErrorCode::StaleConnectionRevision
        }
        ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: prisena_core::connection_registry::ConnectionAvailability::Expired,
        } => BucketDiscoveryErrorCode::CredentialExpired,
        ConnectionAuthorityError::CredentialResolutionUnavailable { .. } => {
            BucketDiscoveryErrorCode::CredentialUnavailable
        }
        _ => BucketDiscoveryErrorCode::InvalidRequest,
    };
    bucket_discovery_command_error(request_id, task_id, code, false)
}

fn bucket_discovery_transport_error(
    request_id: String,
    task_id: String,
    error: BucketDiscoveryError,
) -> BucketDiscoveryCommandError {
    let mut command_error =
        bucket_discovery_command_error(request_id, task_id, error.code(), error.retryable());
    command_error.remote_read_summary = error.remote_read_summary().cloned();
    command_error
}

fn bucket_discovery_command_error(
    request_id: String,
    task_id: String,
    code: BucketDiscoveryErrorCode,
    retryable: bool,
) -> BucketDiscoveryCommandError {
    let safe_message = match code {
        BucketDiscoveryErrorCode::InvalidRequest => "Bucket Discovery request is invalid",
        BucketDiscoveryErrorCode::InvalidContinuation => {
            "Bucket Discovery cursor is invalid or stale"
        }
        BucketDiscoveryErrorCode::CursorLimit => "Too many Bucket Discovery cursors are active",
        BucketDiscoveryErrorCode::StaleConnectionRevision => {
            "The Connection changed; start Bucket Discovery again"
        }
        BucketDiscoveryErrorCode::OperationExpired => "Bucket Discovery expired",
        BucketDiscoveryErrorCode::LogicalRequestLimit
        | BucketDiscoveryErrorCode::AttemptLimit
        | BucketDiscoveryErrorCode::ResponseTooLarge => {
            "Bucket Discovery exceeded its bounded work policy"
        }
        BucketDiscoveryErrorCode::CredentialUnavailable => {
            "The selected Credential Source is unavailable"
        }
        BucketDiscoveryErrorCode::CredentialExpired => {
            "The selected Credential Generation has expired"
        }
        BucketDiscoveryErrorCode::AuthenticationFailed => {
            "The remote service rejected authentication"
        }
        BucketDiscoveryErrorCode::PermissionDenied => {
            "Bucket Discovery is not permitted; manual mounting remains available"
        }
        BucketDiscoveryErrorCode::Unsupported => {
            "Bucket Discovery is unsupported; manual mounting remains available"
        }
        BucketDiscoveryErrorCode::EndpointUnavailable
        | BucketDiscoveryErrorCode::TlsRejected
        | BucketDiscoveryErrorCode::Timeout
        | BucketDiscoveryErrorCode::RedirectRejected => {
            "The remote endpoint could not complete Bucket Discovery"
        }
        BucketDiscoveryErrorCode::InvalidResponse => {
            "The remote service returned an invalid Bucket Discovery response"
        }
        _ => "Bucket Discovery failed",
    };
    BucketDiscoveryCommandError {
        request_id,
        task_id,
        code,
        retryable,
        safe_message,
        remote_read_summary: None,
    }
}

fn bucket_region_resolution_authority_error(
    request_id: String,
    task_id: String,
    error: ConnectionAuthorityError,
) -> BucketRegionResolutionCommandError {
    let code = match error {
        ConnectionAuthorityError::StaleConnectionRevision { .. } => {
            BucketDiscoveryErrorCode::StaleConnectionRevision
        }
        ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: prisena_core::connection_registry::ConnectionAvailability::Expired,
        } => BucketDiscoveryErrorCode::CredentialExpired,
        ConnectionAuthorityError::CredentialResolutionUnavailable { .. } => {
            BucketDiscoveryErrorCode::CredentialUnavailable
        }
        _ => BucketDiscoveryErrorCode::InvalidRequest,
    };
    bucket_region_resolution_error(request_id, task_id, code, false)
}

fn bucket_region_resolution_transport_error(
    request_id: String,
    task_id: String,
    error: BucketDiscoveryError,
) -> BucketRegionResolutionCommandError {
    let mut command_error =
        bucket_region_resolution_error(request_id, task_id, error.code(), error.retryable());
    command_error.remote_read_summary = error.remote_read_summary().cloned();
    command_error
}

fn bucket_region_resolution_error(
    request_id: String,
    task_id: String,
    code: BucketDiscoveryErrorCode,
    retryable: bool,
) -> BucketRegionResolutionCommandError {
    let safe_message = match code {
        BucketDiscoveryErrorCode::InvalidRequest => {
            "AWS bucket-region resolution request is invalid"
        }
        BucketDiscoveryErrorCode::StaleConnectionRevision => {
            "The Connection changed; resolve the AWS bucket region again"
        }
        BucketDiscoveryErrorCode::CredentialUnavailable => {
            "The selected Credential Source is unavailable"
        }
        BucketDiscoveryErrorCode::CredentialExpired => {
            "The selected Credential Generation has expired"
        }
        BucketDiscoveryErrorCode::AuthenticationFailed => {
            "The remote service rejected authentication"
        }
        BucketDiscoveryErrorCode::PermissionDenied => {
            "AWS did not disclose a region for the selected bucket"
        }
        BucketDiscoveryErrorCode::Unsupported => {
            "AWS bucket-region resolution is available only for AWS Regional Connections"
        }
        BucketDiscoveryErrorCode::EndpointUnavailable
        | BucketDiscoveryErrorCode::TlsRejected
        | BucketDiscoveryErrorCode::Timeout
        | BucketDiscoveryErrorCode::OperationExpired
        | BucketDiscoveryErrorCode::RedirectRejected => {
            "The AWS endpoint could not resolve the selected bucket region"
        }
        BucketDiscoveryErrorCode::LogicalRequestLimit
        | BucketDiscoveryErrorCode::AttemptLimit
        | BucketDiscoveryErrorCode::ResponseTooLarge => {
            "AWS bucket-region resolution exceeded its bounded work policy"
        }
        BucketDiscoveryErrorCode::Revoked => "AWS bucket-region resolution was revoked",
        BucketDiscoveryErrorCode::InvalidResponse => "AWS returned invalid bucket-region evidence",
        BucketDiscoveryErrorCode::InvalidContinuation | BucketDiscoveryErrorCode::CursorLimit => {
            "AWS bucket-region resolution failed"
        }
        _ => "AWS bucket-region resolution failed",
    };
    BucketRegionResolutionCommandError {
        request_id,
        task_id,
        code,
        retryable,
        safe_message,
        remote_read_summary: None,
    }
}

fn mounted_root_transport_error(
    request_id: String,
    task_id: String,
    error: prisena_core::remote_access::RemoteAccessError,
) -> MountedRootCheckCommandError {
    let remote_read_summary = error.remote_read_summary().cloned();
    let code = error.code();
    let (code, retryable) = match code {
        RemoteAccessErrorCode::OperationExpired => {
            (MountedRootCheckErrorCode::OperationExpired, true)
        }
        RemoteAccessErrorCode::LogicalRequestLimit
        | RemoteAccessErrorCode::AttemptLimit
        | RemoteAccessErrorCode::SourceByteLimit
        | RemoteAccessErrorCode::WireByteLimit
        | RemoteAccessErrorCode::UniqueObjectLimit
        | RemoteAccessErrorCode::ConcurrencyLimit
        | RemoteAccessErrorCode::RangeTooLarge => {
            (MountedRootCheckErrorCode::BoundedWorkExceeded, false)
        }
        RemoteAccessErrorCode::Revoked => (MountedRootCheckErrorCode::Revoked, false),
        RemoteAccessErrorCode::CredentialExpired => {
            (MountedRootCheckErrorCode::CredentialExpired, false)
        }
        RemoteAccessErrorCode::PermissionDenied => {
            (MountedRootCheckErrorCode::PermissionDenied, false)
        }
        RemoteAccessErrorCode::AuthenticationFailed => {
            (MountedRootCheckErrorCode::AuthenticationFailed, false)
        }
        RemoteAccessErrorCode::RedirectRejected => {
            (MountedRootCheckErrorCode::RedirectRejected, false)
        }
        RemoteAccessErrorCode::EndpointUnavailable => {
            (MountedRootCheckErrorCode::EndpointUnavailable, true)
        }
        _ => (MountedRootCheckErrorCode::InvalidResponse, false),
    };
    let mut error = mounted_root_check_error(request_id, task_id, code, retryable);
    error.remote_read_summary = remote_read_summary;
    error
}

fn mounted_root_check_error(
    request_id: String,
    task_id: String,
    code: MountedRootCheckErrorCode,
    retryable: bool,
) -> MountedRootCheckCommandError {
    let safe_message = match code {
        MountedRootCheckErrorCode::InvalidRequest => "Mounted Root Check request is invalid",
        MountedRootCheckErrorCode::StaleConnectionRevision => {
            "The Connection changed; start Mounted Root Check again"
        }
        MountedRootCheckErrorCode::StaleRootGeneration => {
            "The Window path changed; start Mounted Root Check again"
        }
        MountedRootCheckErrorCode::CredentialUnavailable => {
            "The selected Credential Source is unavailable"
        }
        MountedRootCheckErrorCode::CredentialExpired => {
            "The selected Credential Generation has expired"
        }
        MountedRootCheckErrorCode::AuthenticationFailed => {
            "The remote service rejected authentication"
        }
        MountedRootCheckErrorCode::PermissionDenied => "The selected bucket cannot be checked",
        MountedRootCheckErrorCode::EndpointUnavailable
        | MountedRootCheckErrorCode::OperationExpired
        | MountedRootCheckErrorCode::RedirectRejected => {
            "The remote endpoint could not complete Mounted Root Check"
        }
        MountedRootCheckErrorCode::BoundedWorkExceeded => {
            "Mounted Root Check exceeded its bounded work policy"
        }
        MountedRootCheckErrorCode::InvalidResponse => {
            "The remote service returned an invalid Mounted Root Check response"
        }
        MountedRootCheckErrorCode::Revoked => "Mounted Root Check was revoked",
    };
    MountedRootCheckCommandError {
        request_id,
        task_id,
        code,
        retryable,
        safe_message,
        remote_read_summary: None,
    }
}

fn validate_request_id(request_id: &str) -> Result<(), String> {
    if request_id.is_empty()
        || request_id.len() > 128
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err("invalid request ID".to_owned());
    }
    Ok(())
}

impl ConnectionMutationRequest {
    fn requires_native_static_handoff(&self) -> bool {
        matches!(
            self,
            Self::CreateConnection {
                credential_source: CredentialSourceRequest::KeychainStatic {},
                ..
            } | Self::ReplaceConnectionAccess {
                credential: CredentialChangeRequest::Replace {
                    source: CredentialSourceRequest::KeychainStatic {},
                },
                ..
            }
        )
    }

    fn discovery_invalidation_connection_id(&self) -> Option<String> {
        match self {
            Self::ReplaceConnectionAccess { connection_id, .. }
            | Self::DeleteConnection { connection_id, .. } => Some(connection_id.clone()),
            _ => None,
        }
    }
}

impl From<CredentialSourceRequest> for CredentialSourceIntent {
    fn from(source: CredentialSourceRequest) -> Self {
        match source {
            CredentialSourceRequest::KeychainStatic {} => Self::KeychainStatic,
            CredentialSourceRequest::EnvironmentOnly {} => Self::EnvironmentOnly,
            CredentialSourceRequest::SharedStaticProfile { profile_name } => {
                Self::SharedStaticProfile { profile_name }
            }
            CredentialSourceRequest::Anonymous {} => Self::Anonymous,
        }
    }
}

impl From<CredentialChangeRequest> for CredentialChangeIntent {
    fn from(change: CredentialChangeRequest) -> Self {
        match change {
            CredentialChangeRequest::KeepCurrent {} => Self::KeepCurrent,
            CredentialChangeRequest::Replace { source } => Self::Replace(source.into()),
        }
    }
}

impl From<ConnectionMutationRequest> for ConnectionChangeIntent {
    fn from(request: ConnectionMutationRequest) -> Self {
        match request {
            ConnectionMutationRequest::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source,
            } => Self::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source: credential_source.into(),
            },
            ConnectionMutationRequest::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            } => Self::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            },
            ConnectionMutationRequest::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential,
            } => Self::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential: credential.into(),
            },
            ConnectionMutationRequest::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            } => Self::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            },
            ConnectionMutationRequest::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            } => Self::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            },
        }
    }
}

#[cfg(test)]
mod tests {

    /// Settings are application-wide, so a commit in one Window has to reach
    /// every other Window. Emitting from the owner Window instead of the app
    /// handle would silently make the broadcast Window-local.
    #[test]
    fn a_committed_settings_change_reaches_a_second_window() {
        use prisena_core::application_preferences::{
            AppearanceSection, EvidenceSection, OpenBudgetSection, QueryEngineSection,
            WorkerJobsSection,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tauri::Listener;

        let app = mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let owner = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("owner Window should build");
        let other = WebviewWindowBuilder::new(&app, "second", WebviewUrl::default())
            .build()
            .expect("second Window should build");

        let seen_by_other = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&seen_by_other);
        other.listen(APPLICATION_SETTINGS_CHANGED_EVENT, move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        });

        let view = ApplicationSettingsView {
            document_revision: 7,
            appearance: AppearanceSection::default().project(),
            query_engine: QueryEngineSection::default().project(),
            open_budget: OpenBudgetSection::default().project(),
            evidence: EvidenceSection::default().project(),
            worker_jobs: WorkerJobsSection::default().project(),
        };
        emit_application_settings_changed(&owner, &view);

        assert_eq!(
            seen_by_other.load(Ordering::Relaxed),
            1,
            "a Window that did not make the change must still be told about it"
        );
    }
    use super::*;
    use prisena_core::application_settings::SettingsStartup;
    use prisena_core::connection_registry::{
        NativeCredentialPayload, NativeCredentialStoreError, NativeCredentialStoreOperation,
    };
    use serde_json::json;
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{
        INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
    };
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn keychain_mutation_errors_are_safe_specific_codes() {
        assert_eq!(
            safe_connection_mutation_error(ConnectionAuthorityError::NativeCredentialStore {
                operation: NativeCredentialStoreOperation::Stage,
                status: NativeCredentialStoreError::MissingEntitlement,
            }),
            "keychainSigningRequired"
        );
        assert_eq!(
            safe_connection_mutation_error(ConnectionAuthorityError::NativeCredentialStore {
                operation: NativeCredentialStoreOperation::Stage,
                status: NativeCredentialStoreError::Locked,
            }),
            "keychainLocked"
        );
    }

    struct BucketCursorFixture {
        endpoint: String,
        requests: Arc<std::sync::atomic::AtomicUsize>,
        task: tokio::task::JoinHandle<()>,
    }

    impl BucketCursorFixture {
        async fn spawn() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated Bucket Discovery cursor fixture");
            let address = listener.local_addr().expect("read cursor fixture address");
            let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let captured = Arc::clone(&requests);
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let mut request = Vec::new();
                    let mut buffer = [0_u8; 2_048];
                    loop {
                        let read = stream
                            .read(&mut buffer)
                            .await
                            .expect("read cursor fixture request");
                        assert_ne!(read, 0, "cursor request ended before headers");
                        request.extend_from_slice(&buffer[..read]);
                        if request.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let request_number =
                        captured.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
                    let body = format!(
                        "<ListAllMyBucketsResult><Buckets><Bucket><Name>bucket-{request_number}</Name></Bucket></Buckets><ContinuationToken>token-{request_number}</ContinuationToken></ListAllMyBucketsResult>"
                    );
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream
                        .write_all(response.as_bytes())
                        .await
                        .expect("write cursor fixture response");
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                task,
            }
        }

        fn request_count(&self) -> usize {
            self.requests.load(std::sync::atomic::Ordering::Acquire)
        }
    }

    impl Drop for BucketCursorFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    struct ManualCursorClock {
        origin: Instant,
        elapsed_seconds: std::sync::atomic::AtomicU64,
    }

    impl ManualCursorClock {
        fn new() -> Self {
            Self {
                origin: Instant::now(),
                elapsed_seconds: std::sync::atomic::AtomicU64::new(0),
            }
        }

        fn now(&self) -> Instant {
            self.origin
                + Duration::from_secs(
                    self.elapsed_seconds
                        .load(std::sync::atomic::Ordering::Acquire),
                )
        }

        fn advance(&self, duration: Duration) {
            self.elapsed_seconds
                .fetch_add(duration.as_secs(), std::sync::atomic::Ordering::AcqRel);
        }
    }

    struct BucketCursorCommandHarness {
        _app_config_directory: tempfile::TempDir,
        _app: tauri::App<MockRuntime>,
        webview: WebviewWindow<MockRuntime>,
        connections: Vec<(String, String)>,
    }

    impl BucketCursorCommandHarness {
        fn new(
            endpoint: &str,
            bucket_cursors: BucketCursorRegistry,
            connection_count: usize,
        ) -> Self {
            let app_config_directory =
                tempfile::tempdir().expect("create isolated app config directory");
            let settings = match NativeSettings::open(app_config_directory.path())
                .expect("open isolated settings")
            {
                SettingsStartup::FirstRun(settings) => settings,
                _ => panic!("isolated registry begins at first run"),
            };
            let mut authority = ConnectionAuthority::new_with_native_credential_store(
                settings,
                unavailable_native_store(),
            );
            let mut connections = Vec::with_capacity(connection_count);
            for index in 0..connection_count {
                let created = authority
                    .apply(ConnectionChangeIntent::CreateConnection {
                        expected_document_revision: u64::try_from(index)
                            .expect("test Connection count fits the document revision"),
                        display_name: format!("Cursor fixture {index}"),
                        presentation_order: u32::try_from(index)
                            .expect("test Connection count fits presentation order"),
                        endpoint: ConnectionEndpoint::Custom {
                            base_url: endpoint.to_owned(),
                            signing_region: "us-east-1".to_owned(),
                            default_bucket_region: "us-east-1".to_owned(),
                        },
                        addressing: Addressing::PathStyle,
                        transport: TransportSecurity::HttpCleartext,
                        credential_source: CredentialSourceIntent::Anonymous,
                    })
                    .expect("create anonymous cursor fixture Connection");
                let ConnectionMutationOutcome::Applied(created) = created else {
                    panic!("anonymous Connection is applied directly")
                };
                let prisena_core::connection_registry::ConnectionMutationTarget::Connection {
                    connection_id,
                    connection_revision,
                    ..
                } = created.target
                else {
                    panic!("Connection mutation returns its identity")
                };
                connections.push((connection_id, connection_revision));
            }
            let state = ApplicationRegistryState {
                runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
                bucket_cursors: Arc::new(Mutex::new(bucket_cursors)),
            };
            let app = mock_builder()
                .manage(state)
                .invoke_handler(tauri::generate_handler![discover_buckets])
                .build(mock_context(noop_assets()))
                .expect("mock Tauri app should build");
            let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
                .build()
                .expect("mock Tauri WebView should build");
            Self {
                _app_config_directory: app_config_directory,
                _app: app,
                webview,
                connections,
            }
        }

        fn invoke(
            &self,
            connection_index: usize,
            request_id: &str,
            task_id: &str,
            cursor: Option<&str>,
        ) -> Result<serde_json::Value, serde_json::Value> {
            self.invoke_scoped(
                connection_index,
                request_id,
                task_id,
                None,
                None,
                500,
                cursor,
            )
        }

        #[allow(clippy::too_many_arguments)]
        fn invoke_scoped(
            &self,
            connection_index: usize,
            request_id: &str,
            task_id: &str,
            name_prefix: Option<&str>,
            region_filter: Option<&str>,
            page_size: usize,
            cursor: Option<&str>,
        ) -> Result<serde_json::Value, serde_json::Value> {
            let (connection_id, connection_revision) = &self.connections[connection_index];
            get_ipc_response(
                &self.webview,
                InvokeRequest {
                    cmd: "discover_buckets".to_owned(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: "tauri://localhost".parse().expect("test URL should parse"),
                    body: InvokeBody::Json(json!({
                        "connectionId": connection_id,
                        "connectionRevision": connection_revision,
                        "requestId": request_id,
                        "taskId": task_id,
                        "namePrefix": name_prefix,
                        "regionFilter": region_filter,
                        "pageSize": page_size,
                        "cursor": cursor
                    })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_owned(),
                },
            )
            .map(|response| {
                response
                    .deserialize::<serde_json::Value>()
                    .expect("Bucket Discovery response should deserialize")
            })
        }
    }

    fn unavailable_native_store() -> NativeCredentialStore {
        NativeCredentialStore::new(
            |_, _: NativeCredentialPayload| async { Err(NativeCredentialStoreError::Unavailable) },
            |_| async { Err(NativeCredentialStoreError::Unavailable) },
            |_| async { Err(NativeCredentialStoreError::Unavailable) },
        )
    }

    #[test]
    fn static_handoff_detection_cannot_be_triggered_by_an_unrelated_mutation() {
        let ordinary = ConnectionMutationRequest::CreateConnection {
            expected_document_revision: 0,
            display_name: "Anonymous".to_owned(),
            presentation_order: 0,
            endpoint: ConnectionEndpoint::Custom {
                base_url: "http://127.0.0.1:8333".to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceRequest::Anonymous {},
        };
        assert!(!ordinary.requires_native_static_handoff());
    }

    #[test]
    fn correlation_id_is_bounded_non_secret_ascii() {
        assert!(validate_request_id("window.1:check-7").is_ok());
        assert!(validate_request_id("").is_err());
        assert!(validate_request_id("contains a space").is_err());
        assert!(validate_request_id(&"x".repeat(129)).is_err());
    }

    #[tokio::test]
    async fn explicit_registry_recovery_restores_the_same_committed_revision() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Recoverable Silo".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: "http://127.0.0.1:8333".to_owned(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create one committed Connection");
        assert!(matches!(created, ConnectionMutationOutcome::Applied(_)));
        drop(authority);

        let primary = app_config_directory
            .path()
            .join("application-settings.json");
        std::fs::remove_file(&primary).expect("remove only the recoverable primary mirror");
        let recoverable = match NativeSettings::open(app_config_directory.path())
            .expect("classify the remaining committed backup")
        {
            SettingsStartup::RecoveryRequired(settings) => settings,
            _ => panic!("missing primary and valid backup require explicit recovery"),
        };
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::RecoveryRequired {
                settings: recoverable,
                native_credential_store: unavailable_native_store(),
            })),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
        };
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                get_connection_registry,
                recover_connection_registry
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let request = |cmd: &str| InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let before = get_ipc_response(&webview, request("get_connection_registry"))
            .expect("recovery-required projection should succeed")
            .deserialize::<serde_json::Value>()
            .expect("recovery-required projection should deserialize");
        assert_eq!(before["status"], "recoveryRequired");
        assert_eq!(before["documentRevision"], 1);

        let recovered = get_ipc_response(&webview, request("recover_connection_registry"))
            .expect("explicit recovery should succeed")
            .deserialize::<serde_json::Value>()
            .expect("recovered registry should deserialize");
        assert_eq!(recovered["status"], "ready");
        assert_eq!(recovered["registry"]["documentRevision"], 1);
        assert_eq!(
            recovered["registry"]["connections"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert!(
            primary.is_file(),
            "recovery restores the fixed primary mirror"
        );

        let after = get_ipc_response(&webview, request("get_connection_registry"))
            .expect("recovered projection should remain ready")
            .deserialize::<serde_json::Value>()
            .expect("recovered projection should deserialize");
        assert_eq!(after, recovered);
    }

    #[tokio::test]
    async fn file_exchange_state_exports_and_replaces_only_through_authority() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Portable".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-east-1".to_owned(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("seed one exportable Connection");
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
        };

        let exported = state
            .export_portable_settings()
            .await
            .expect("export through the ready authority");
        assert_eq!(exported.document_revision, 1);
        assert!(!exported.bytes.is_empty());

        let reset = state
            .reset_settings(1)
            .await
            .expect("reset through the ready authority");
        assert!(reset.changed);
        assert_eq!(reset.registry.document_revision, 2);
        assert_eq!(reset.removed_connection_ids.len(), 1);
        assert!(reset.registry.connections.is_empty());

        let imported = state
            .import_portable_settings(2, &exported.bytes)
            .await
            .expect("import through the ready authority");
        assert!(imported.changed);
        assert_eq!(imported.registry.document_revision, 3);
        assert_eq!(imported.registry.connections.len(), 1);
        assert_eq!(
            imported.registry.connections[0].credential_source,
            prisena_core::application_settings::CredentialSource::KeychainStatic {},
        );
    }

    #[tokio::test]
    async fn registry_commands_round_trip_only_safe_camel_case_payloads() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(
                ConnectionAuthority::new_with_native_credential_store(
                    settings,
                    unavailable_native_store(),
                ),
            ))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
        };
        let app = mock_builder()
            .manage(state)
            .manage(NativeWindowDirectory::default())
            .invoke_handler(tauri::generate_handler![
                get_connection_registry,
                apply_connection_mutation,
                check_connection,
                discover_buckets,
                resolve_aws_bucket_region,
                check_mounted_root,
                revoke_previous_connection_revisions
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let created = get_ipc_response(
            &webview,
            request(
                "apply_connection_mutation",
                json!({
                    "mutation": {
                        "kind": "createConnection",
                        "expectedDocumentRevision": 0,
                        "displayName": "Local Silo",
                        "presentationOrder": 0,
                        "endpoint": {
                            "kind": "custom",
                            "baseUrl": "http://127.0.0.1:8333",
                            "signingRegion": "us-east-1",
                            "defaultBucketRegion": "us-east-1"
                        },
                        "addressing": "pathStyle",
                        "transport": "httpCleartext",
                        "credentialSource": { "kind": "anonymous" }
                    }
                }),
            ),
        )
        .expect("anonymous Connection creation should succeed")
        .deserialize::<serde_json::Value>()
        .expect("creation response should deserialize");
        assert_eq!(created["kind"], "applied");
        assert_eq!(created["documentRevision"], 1);
        let connection_id = created["target"]["connectionId"]
            .as_str()
            .expect("safe response includes native Connection ID")
            .to_owned();
        let connection_revision = created["target"]["connectionRevision"]
            .as_str()
            .expect("safe response includes native Connection Revision")
            .to_owned();

        let registry = get_ipc_response(&webview, request("get_connection_registry", json!({})))
            .expect("registry projection should succeed")
            .deserialize::<serde_json::Value>()
            .expect("registry projection should deserialize");
        assert_eq!(registry["status"], "ready");
        assert_eq!(registry["registry"]["documentRevision"], 1);
        assert_eq!(
            registry["registry"]["connections"][0]["connectionId"],
            connection_id
        );

        let checked = get_ipc_response(
            &webview,
            request(
                "check_connection",
                json!({
                    "connectionId": connection_id,
                    "connectionRevision": connection_revision,
                    "requestId": "window.1:check-1"
                }),
            ),
        )
        .expect("local-only Check should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Check response should deserialize");
        assert_eq!(checked["requestId"], "window.1:check-1");
        assert_eq!(checked["outcome"]["availability"], "ready");
        assert_eq!(checked["outcome"]["proof"], "localConstructionOnly");

        let rejected_discovery = get_ipc_response(
            &webview,
            request(
                "discover_buckets",
                json!({
                    "connectionId": connection_id,
                    "connectionRevision": connection_revision,
                    "requestId": "window.1:discover-1",
                    "taskId": "window.1:mount-task-1",
                    "namePrefix": null,
                    "regionFilter": null,
                    "pageSize": 0,
                    "cursor": null
                }),
            ),
        )
        .expect_err("invalid page size must fail before remote dispatch");
        let rejected_discovery = rejected_discovery.to_string();
        assert!(rejected_discovery.contains("invalidRequest"));
        assert!(rejected_discovery.contains("window.1:discover-1"));

        let unsupported_region_resolution = get_ipc_response(
            &webview,
            request(
                "resolve_aws_bucket_region",
                json!({
                    "connectionId": connection_id,
                    "connectionRevision": connection_revision,
                    "bucket": "warehouse",
                    "requestId": "window.1:region-1",
                    "taskId": "window.1:mount-task-1"
                }),
            ),
        )
        .expect_err("custom endpoints never enter AWS bucket-region resolution")
        .to_string();
        assert!(unsupported_region_resolution.contains("unsupported"));
        assert!(unsupported_region_resolution.contains("window.1:region-1"));

        let stale_region_resolution = get_ipc_response(
            &webview,
            request(
                "resolve_aws_bucket_region",
                json!({
                    "connectionId": connection_id,
                    "connectionRevision": "revision.stale",
                    "bucket": "warehouse",
                    "requestId": "window.1:region-stale",
                    "taskId": "window.1:mount-task-1"
                }),
            ),
        )
        .expect_err("a stale exact Revision is rejected before endpoint or credential work")
        .to_string();
        assert!(stale_region_resolution.contains("staleConnectionRevision"));
        assert!(stale_region_resolution.contains("window.1:region-stale"));

        let stale_root_check = get_ipc_response(
            &webview,
            request(
                "check_mounted_root",
                json!({
                    "mountId": "mount.missing",
                    "connectionRevision": connection_revision,
                    "requestId": "window.1:mount-check-1",
                    "taskId": "window.1:mount-task-1",
                    "rootGeneration": 7
                }),
            ),
        )
        .expect_err("a bound-generation Check must reject a stale Window Root before I/O")
        .to_string();
        assert!(stale_root_check.contains("staleRootGeneration"));
        assert!(stale_root_check.contains("window.1:mount-check-1"));

        let serialized = format!(
            "{created}\n{registry}\n{checked}\n{rejected_discovery}\n{unsupported_region_resolution}\n{stale_region_resolution}\n{stale_root_check}"
        );
        assert!(!serialized.contains("accessKey"));
        assert!(!serialized.contains("secret"));
        assert!(!serialized.contains("sessionToken"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_limits_each_connection_revision_to_four_cursors() {
        let fixture = BucketCursorFixture::spawn().await;
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Cursor fixture".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: fixture.endpoint.clone(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create anonymous cursor fixture Connection");
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous Connection is applied directly")
        };
        let prisena_core::connection_registry::ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("Connection mutation returns its identity")
        };
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
        };
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![discover_buckets])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        for index in 1..=4 {
            let response = get_ipc_response(
                &webview,
                InvokeRequest {
                    cmd: "discover_buckets".to_owned(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: "tauri://localhost".parse().expect("test URL should parse"),
                    body: InvokeBody::Json(json!({
                        "connectionId": connection_id,
                        "connectionRevision": connection_revision,
                        "requestId": format!("cursor-request-{index}"),
                        "taskId": format!("cursor-task-{index}"),
                        "namePrefix": null,
                        "regionFilter": null,
                        "pageSize": 500,
                        "cursor": null
                    })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_owned(),
                },
            )
            .expect("the first four cursor owners are admitted")
            .deserialize::<serde_json::Value>()
            .expect("cursor response should deserialize");
            assert!(response["nextCursor"].is_string());
        }

        let error = get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: "discover_buckets".to_owned(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().expect("test URL should parse"),
                body: InvokeBody::Json(json!({
                    "connectionId": connection_id,
                    "connectionRevision": connection_revision,
                    "requestId": "cursor-request-5",
                    "taskId": "cursor-task-5",
                    "namePrefix": null,
                    "regionFilter": null,
                    "pageSize": 500,
                    "cursor": null
                })),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_owned(),
            },
        )
        .expect_err("the fifth cursor for one Revision is rejected")
        .to_string();
        assert!(error.contains("cursorLimit"), "{error}");
        assert_eq!(fixture.request_count(), 5);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_cursor_rejects_filter_drift_without_consuming_its_owner() {
        let fixture = BucketCursorFixture::spawn().await;
        let harness =
            BucketCursorCommandHarness::new(&fixture.endpoint, BucketCursorRegistry::new(), 1);
        let first = harness
            .invoke_scoped(
                0,
                "scope-cursor-request-1",
                "scope-cursor-task",
                Some("bucket"),
                None,
                500,
                None,
            )
            .expect("start one filter-bound cursor chain");
        let cursor = first["nextCursor"]
            .as_str()
            .expect("the first service page returns an opaque cursor")
            .to_owned();

        let mismatch = harness
            .invoke_scoped(
                0,
                "scope-cursor-request-2",
                "scope-cursor-task",
                Some("other"),
                None,
                500,
                Some(&cursor),
            )
            .expect_err("a changed prefix cannot reuse the native cursor")
            .to_string();
        assert!(mismatch.contains("invalidContinuation"), "{mismatch}");
        assert_eq!(
            fixture.request_count(),
            1,
            "filter drift is rejected before remote dispatch"
        );

        let continued = harness
            .invoke_scoped(
                0,
                "scope-cursor-request-3",
                "scope-cursor-task",
                Some("bucket"),
                None,
                500,
                Some(&cursor),
            )
            .expect("the exact owner scope may still consume its cursor");
        assert!(continued["nextCursor"].is_string());
        assert_eq!(fixture.request_count(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_limits_the_process_to_two_hundred_fifty_six_cursors() {
        let fixture = BucketCursorFixture::spawn().await;
        let harness =
            BucketCursorCommandHarness::new(&fixture.endpoint, BucketCursorRegistry::new(), 65);

        for connection_index in 0..64 {
            for cursor_index in 0..4 {
                let response = harness
                    .invoke(
                        connection_index,
                        &format!("process-cursor-request-{connection_index}-{cursor_index}"),
                        &format!("process-cursor-task-{connection_index}-{cursor_index}"),
                        None,
                    )
                    .expect("the first 256 process cursors are admitted");
                assert!(response["nextCursor"].is_string());
            }
        }

        let error = harness
            .invoke(
                64,
                "process-cursor-request-256",
                "process-cursor-task-256",
                None,
            )
            .expect_err("the 257th process cursor is rejected")
            .to_string();
        assert!(error.contains("cursorLimit"), "{error}");
        assert_eq!(fixture.request_count(), 257);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_cursor_remains_usable_before_five_idle_minutes() {
        let fixture = BucketCursorFixture::spawn().await;
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Cursor lifetime fixture".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: fixture.endpoint.clone(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create anonymous cursor lifetime Connection");
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous Connection is applied directly")
        };
        let prisena_core::connection_registry::ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("Connection mutation returns its identity")
        };
        let clock = Arc::new(ManualCursorClock::new());
        let registry_clock = Arc::clone(&clock);
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new_with_clock(Arc::new(
                move || registry_clock.now(),
            )))),
        };
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![discover_buckets])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let invoke = |request_id: &str, cursor: Option<&str>| InvokeRequest {
            cmd: "discover_buckets".to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({
                "connectionId": connection_id,
                "connectionRevision": connection_revision,
                "requestId": request_id,
                "taskId": "idle-cursor-task",
                "namePrefix": null,
                "regionFilter": null,
                "pageSize": 500,
                "cursor": cursor
            })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let first = get_ipc_response(&webview, invoke("idle-cursor-request-1", None))
            .expect("start the cursor chain")
            .deserialize::<serde_json::Value>()
            .expect("cursor response should deserialize");
        let cursor = first["nextCursor"]
            .as_str()
            .expect("first response returns a native cursor")
            .to_owned();
        clock.advance(Duration::from_secs(4 * 60));

        let second = get_ipc_response(&webview, invoke("idle-cursor-request-2", Some(&cursor)))
            .expect("a cursor idle for less than five minutes remains usable")
            .deserialize::<serde_json::Value>()
            .expect("continued cursor response should deserialize");
        assert!(second["nextCursor"].is_string());
        assert_eq!(fixture.request_count(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_cursor_expires_after_five_idle_minutes() {
        let fixture = BucketCursorFixture::spawn().await;
        let clock = Arc::new(ManualCursorClock::new());
        let registry_clock = Arc::clone(&clock);
        let harness = BucketCursorCommandHarness::new(
            &fixture.endpoint,
            BucketCursorRegistry::new_with_clock(Arc::new(move || registry_clock.now())),
            1,
        );

        let first = harness
            .invoke(0, "idle-expiry-request-1", "idle-expiry-task", None)
            .expect("start the cursor chain");
        let cursor = first["nextCursor"]
            .as_str()
            .expect("first response returns a native cursor")
            .to_owned();
        clock.advance(Duration::from_secs(5 * 60 + 1));

        let error = harness
            .invoke(
                0,
                "idle-expiry-request-2",
                "idle-expiry-task",
                Some(&cursor),
            )
            .expect_err("a cursor idle for more than five minutes is rejected before I/O")
            .to_string();
        assert!(error.contains("invalidContinuation"), "{error}");
        assert_eq!(fixture.request_count(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bucket_discovery_cursor_chain_expires_after_fifteen_minutes() {
        let fixture = BucketCursorFixture::spawn().await;
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Cursor chain lifetime fixture".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: fixture.endpoint.clone(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create anonymous cursor chain Connection");
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous Connection is applied directly")
        };
        let prisena_core::connection_registry::ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("Connection mutation returns its identity")
        };
        let clock = Arc::new(ManualCursorClock::new());
        let registry_clock = Arc::clone(&clock);
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new_with_clock(Arc::new(
                move || registry_clock.now(),
            )))),
        };
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![discover_buckets])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let invoke = |request_id: &str, cursor: Option<&str>| InvokeRequest {
            cmd: "discover_buckets".to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({
                "connectionId": connection_id,
                "connectionRevision": connection_revision,
                "requestId": request_id,
                "taskId": "absolute-cursor-task",
                "namePrefix": null,
                "regionFilter": null,
                "pageSize": 500,
                "cursor": cursor
            })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let first = get_ipc_response(&webview, invoke("absolute-cursor-request-1", None))
            .expect("start the cursor chain")
            .deserialize::<serde_json::Value>()
            .expect("cursor response should deserialize");
        let mut cursor = first["nextCursor"]
            .as_str()
            .expect("first response returns a native cursor")
            .to_owned();

        for request_number in 2..=4 {
            clock.advance(Duration::from_secs(4 * 60));
            let response = get_ipc_response(
                &webview,
                invoke(
                    &format!("absolute-cursor-request-{request_number}"),
                    Some(&cursor),
                ),
            )
            .expect("the cursor chain remains usable before fifteen minutes")
            .deserialize::<serde_json::Value>()
            .expect("continued cursor response should deserialize");
            cursor = response["nextCursor"]
                .as_str()
                .expect("continued response returns a native cursor")
                .to_owned();
        }

        clock.advance(Duration::from_secs(4 * 60));
        let error = get_ipc_response(&webview, invoke("absolute-cursor-request-5", Some(&cursor)))
            .expect_err("a cursor chain older than fifteen minutes is rejected before I/O")
            .to_string();
        assert!(error.contains("invalidContinuation"), "{error}");
        assert_eq!(fixture.request_count(), 4);
    }

    #[tokio::test]
    async fn committed_mount_prepares_an_object_store_root_without_remote_io() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = match NativeSettings::open(app_config_directory.path())
            .expect("open isolated settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated registry begins at first run"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            unavailable_native_store(),
        );
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "No-network fixture".to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: "http://127.0.0.1:9".to_owned(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create anonymous Connection");
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous Connection applies synchronously")
        };
        let prisena_core::connection_registry::ConnectionMutationTarget::Connection {
            connection_id,
            ..
        } = created.target
        else {
            panic!("Connection creation returns an identity")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id,
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create Mounted Root");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mounted Root applies synchronously")
        };
        let prisena_core::connection_registry::ConnectionMutationTarget::MountedRoot {
            mount_id,
            ..
        } = mounted.target
        else {
            panic!("Mounted Root creation returns an identity")
        };
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
            bucket_cursors: Arc::new(Mutex::new(BucketCursorRegistry::new())),
        };

        let prepared = state
            .prepare_mounted_workspace_root(&mount_id)
            .await
            .expect("resolve the committed Mount without dispatching network I/O");
        let directory = NativeWindowDirectory::default();
        let app = mock_builder()
            .manage(directory.clone())
            .build(mock_context(noop_assets()))
            .expect("build mock native Window application");
        let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("build owner Window");
        let caller = directory.caller_workbench_for_test(window.label());
        let crate::window_runtime::OpenRootOutcome::BoundCaller { root } = directory
            .open_mounted_root(
                &window,
                &caller,
                &prepared,
                crate::window_runtime::OpenRootDisposition::FocusOrOpen,
            )
            .await
            .expect("bind prepared Root through the native Window directory")
        else {
            panic!("a blank caller Window must own the Mounted Root")
        };
        let projected = serde_json::to_value(root).expect("serialize Root projection");
        assert_eq!(projected["kind"], "objectStore");
        assert_eq!(projected["displayName"], "Warehouse");
        assert_eq!(projected["displayPath"], "s3://warehouse/tables");
        let second_window = WebviewWindowBuilder::new(&app, "second", WebviewUrl::default())
            .build()
            .expect("build second caller Window");
        let second_caller = directory.caller_workbench_for_test(second_window.label());
        let crate::window_runtime::OpenRootOutcome::FocusedExisting { window_id } = directory
            .open_mounted_root(
                &second_window,
                &second_caller,
                &prepared,
                crate::window_runtime::OpenRootDisposition::NewWindow,
            )
            .await
            .expect("duplicate Mounted Root focuses its sole owner")
        else {
            panic!("duplicate Mounted Root ownership must never be created")
        };
        assert_eq!(window_id, "main");
        assert_eq!(
            directory
                .invalidate_mounted_roots(std::slice::from_ref(&mount_id))
                .await,
            1
        );
        assert!(
            prisena_core::current_workspace_root(&directory.workbench_for_label(window.label()))
                .await
                .is_none(),
            "a changed Mount unbinds only the runtime Root"
        );
    }

    #[test]
    fn mutation_schema_rejects_secret_fields_in_every_webview_source() {
        const SECRET_SENTINEL: &str = "must-never-enter-native-handoff";
        let rejected = serde_json::from_value::<ConnectionMutationRequest>(json!({
            "kind": "createConnection",
            "expectedDocumentRevision": 0,
            "displayName": "Rejected",
            "presentationOrder": 0,
            "endpoint": {
                "kind": "custom",
                "baseUrl": "http://127.0.0.1:8333",
                "signingRegion": "us-east-1",
                "defaultBucketRegion": "us-east-1"
            },
            "addressing": "pathStyle",
            "transport": "httpCleartext",
            "credentialSource": {
                "kind": "keychainStatic",
                "secretAccessKey": SECRET_SENTINEL
            }
        }));
        let error = rejected.expect_err("unknown secret field must be rejected before command");
        assert!(!error.to_string().contains(SECRET_SENTINEL));
    }
}
