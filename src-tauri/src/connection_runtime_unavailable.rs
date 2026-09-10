//! The non-macOS counterpart of [`crate::connection_runtime`].
//!
//! Connections, the application settings document and Mounted Roots are
//! implemented against the macOS Keychain and its credential sheet, so the real
//! module is `#[cfg(target_os = "macos")]`. Every command that names it,
//! however, is registered unconditionally, and five Open commands take the
//! registry so a remote Session can re-acquire credentials. Removing those from
//! the handler list on another platform would silently delete command names the
//! frontend still calls; leaving the module ungated made the crate impossible
//! to compile anywhere else.
//!
//! This module is mounted at the same `connection_runtime` path and mirrors
//! only the surface the rest of the shell uses. It holds no state and
//! duplicates no behaviour: everything remote answers one refusal, and every
//! purely local flow keeps working, because `reacquire_session_access` is only
//! reached with a remote access intent and `reconcile_credential_cleanup`
//! reports that nothing changed.
//!
//! Nothing here is a portability claim. macOS remains the only supported
//! platform; this only keeps the crate from being wrong by construction.

use prisena_core::application_preferences::EffectiveQueryEngine;
use prisena_core::connection_registry::{
    AccessLease, ConnectionAuthorityError, ConnectionAvailability, ConnectionRegistrySnapshot,
    SessionAccessIntent,
};
use tauri::{App, AppHandle, Manager, Runtime, WebviewWindow};

/// The single answer every Connection-facing command gives off macOS.
const CONNECTIONS_UNAVAILABLE: &str =
    "Connections and remote Roots are not available on this platform";

/// The managed registry handle. It carries nothing: the type exists so the
/// command signatures that take `State<'_, ApplicationRegistryState>` compile
/// and resolve, and so the local Open paths that consult it get a definite
/// "no remote authority here" answer instead of a panic.
#[derive(Clone, Default)]
pub(crate) struct ApplicationRegistryState;

impl ApplicationRegistryState {
    /// No credential is ever stored, so no cleanup can change the document.
    /// `Ok(None)` keeps the Session close and Window close paths on their
    /// "nothing to announce" branch rather than reporting a failure.
    pub(crate) async fn reconcile_credential_cleanup(
        &self,
    ) -> Result<Option<ConnectionRegistrySnapshot>, String> {
        Ok(None)
    }

    /// Only a live remote Session can mint an intent, and no Session here can
    /// be remote, so this is unreachable in practice. It still answers with the
    /// registry's own unavailability rather than panicking.
    pub(crate) async fn reacquire_session_access(
        &self,
        _intent: SessionAccessIntent,
    ) -> Result<AccessLease, ConnectionAuthorityError> {
        Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
            availability: ConnectionAvailability::Unavailable,
        })
    }

    /// Bucket discovery never runs, so no Window owns a discovery cursor.
    pub(crate) async fn invalidate_window_bucket_cursors(&self, _owner_window: &str) {}

    /// `None` puts a Run on the registered Query Engine defaults, which is the
    /// same fallback the real registry uses when no settings owner is ready.
    pub(crate) async fn query_engine_settings(&self) -> Option<EffectiveQueryEngine> {
        None
    }
}

pub(crate) fn emit_connection_registry_changed<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    document_revision: u64,
) {
    emit_connection_registry_changed_from_app(owner_window.app_handle(), document_revision);
}

pub(crate) fn emit_connection_registry_changed_from_app<R: Runtime>(
    _app: &AppHandle<R>,
    _document_revision: u64,
) {
}

/// Manages the empty registry so `State<'_, ApplicationRegistryState>` resolves
/// on every platform. The macOS counterpart takes the native credential store
/// as well; there is nothing to hand over here.
pub(crate) fn install_application_registry<R: Runtime>(app: &App<R>) {
    app.manage(ApplicationRegistryState);
}

#[cfg(test)]
pub(crate) fn unavailable_application_registry_for_test() -> ApplicationRegistryState {
    ApplicationRegistryState
}

/// The one refusal, shared with the four settings and Mounted Root commands
/// that stay in `lib.rs`.
pub(crate) async fn unavailable<T>() -> Result<T, String> {
    Err(CONNECTIONS_UNAVAILABLE.to_owned())
}

macro_rules! unavailable_command {
    ($($name:ident),+ $(,)?) => {
        $(
            #[tauri::command]
            pub(crate) async fn $name() -> Result<(), String> {
                unavailable().await
            }
        )+
    };
}

// The same eleven names the macOS module registers, so `generate_handler!` and
// therefore the frontend's command surface are identical on every platform.
// Each takes no argument: an unknown payload field is ignored, so the caller
// receives the refusal rather than a deserialization error about a type that
// does not exist here.
unavailable_command!(
    get_connection_registry,
    recover_connection_registry,
    read_application_settings,
    read_engine_options,
    apply_application_settings_mutation,
    apply_connection_mutation,
    check_connection,
    discover_buckets,
    resolve_aws_bucket_region,
    check_mounted_root,
    revoke_previous_connection_revisions,
);
