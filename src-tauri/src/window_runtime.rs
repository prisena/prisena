//! Native Window to Workbench and one-path ownership directory.
//!
//! Tauri injects the invoking Window, so command payloads never select a
//! Workbench or cross a Window boundary with a renderer-supplied identifier.

use prisena_core::model::OpenBudgetPolicy;
use prisena_core::workspace_root::{
    LocalWorkspaceRoot, LocalWorkspaceRootIdentity, MountedWorkspaceRootIdentity,
    PreparedLocalWorkspaceRoot, PreparedMountedWorkspaceRoot,
};
use prisena_core::{CommandResult, ProcessWorkbenchRuntime, Workbench};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tauri::{
    AppHandle, LogicalPosition, Manager, Runtime, TitleBarStyle, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

fn is_editor_window_url(owner: &tauri::Url, requested: &tauri::Url) -> bool {
    // A custom-protocol URL has an opaque origin in `url`; comparing two
    // freshly produced origins would reject even the same tauri:// page.
    let mut expected = owner.clone();
    expected.set_fragment(requested.fragment());
    expected == *requested
        && requested
            .fragment()
            .and_then(|fragment| fragment.strip_prefix("editor-window=editor-"))
            .is_some_and(|sequence| {
                !sequence.is_empty() && sequence.bytes().all(|byte| byte.is_ascii_digit())
            })
}

pub(crate) fn build_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
) -> tauri::Result<WebviewWindow<R>> {
    let popup_app = app.clone();
    let owner_label = label.to_owned();
    WebviewWindowBuilder::new(app, label, WebviewUrl::default())
        .on_new_window(move |url, features| {
            let Some(owner) = popup_app.get_webview_window(&owner_label) else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            let Ok(owner_url) = owner.url() else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            if !is_editor_window_url(&owner_url, &url) {
                return tauri::webview::NewWindowResponse::Deny;
            }
            #[cfg(target_os = "macos")]
            {
                let Some(main_thread) = objc2::MainThreadMarker::new() else {
                    return tauri::webview::NewWindowResponse::Deny;
                };
                crate::editor_window_configuration::prepare_editor_window_configuration(
                    &features.opener().target_configuration,
                    main_thread,
                );
            }
            let directory = popup_app.state::<NativeWindowDirectory>();
            let child_label = format!("prisena-editor-{}", directory.next_native_window_label());
            let admitted_url = url.clone();
            let result = WebviewWindowBuilder::new(
                &popup_app,
                &child_label,
                WebviewUrl::External("about:blank".parse().expect("static URL")),
            )
            .window_features(features)
            .title("Prisena — Prototype")
            .inner_size(1080.0, 700.0)
            .min_inner_size(720.0, 500.0)
            .decorations(true)
            .title_bar_style(TitleBarStyle::Visible)
            .hidden_title(false)
            .on_navigation(move |next| next.as_str() == "about:blank" || next == &admitted_url)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .on_document_title_changed(|window, title| {
                let _ = window.set_title(&title);
            })
            .build();
            match result {
                Ok(window) => {
                    directory
                        .editor_windows
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(child_label, owner_label.clone());
                    tauri::webview::NewWindowResponse::Create { window }
                }
                Err(_) => tauri::webview::NewWindowResponse::Deny,
            }
        })
        .title("Prisena — Prototype")
        .inner_size(1440.0, 920.0)
        .min_inner_size(1080.0, 700.0)
        .decorations(true)
        .title_bar_style(TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(LogicalPosition::new(14.0, 17.0))
        .build()
}

#[derive(Clone)]
pub(crate) struct NativeWindowDirectory {
    editor_windows: Arc<Mutex<BTreeMap<String, String>>>,
    process_runtime: ProcessWorkbenchRuntime,
    generator: prisena_core::generator::GeneratorRuntime,
    closing_generators: Arc<Mutex<BTreeSet<String>>>,
    closing_opens: Arc<Mutex<BTreeSet<String>>>,
    open_shutdown_started: Arc<AtomicBool>,
    workbenches: Arc<Mutex<BTreeMap<String, Arc<Workbench>>>>,
    root_owners: Arc<tokio::sync::Mutex<RootOwners>>,
    next_window_sequence: Arc<AtomicU64>,
    /// The committed Open budget policy a newly created Window adopts, so a
    /// Window opened after a settings change does not start on the defaults.
    open_budget_policy: Arc<Mutex<OpenBudgetPolicy>>,
}

#[derive(Default)]
struct RootOwners {
    by_identity: BTreeMap<WorkspaceRootIdentity, String>,
    by_window: BTreeMap<String, WorkspaceRootIdentity>,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
enum WorkspaceRootIdentity {
    Local(LocalWorkspaceRootIdentity),
    Mounted(MountedWorkspaceRootIdentity),
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum OpenRootDisposition {
    FocusOrOpen,
    NewWindow,
}

pub(crate) enum OpenRootOutcome {
    BoundCaller {
        root: LocalWorkspaceRoot,
    },
    FocusedExisting {
        window_id: String,
    },
    OpenedWindow {
        window_id: String,
        root: LocalWorkspaceRoot,
    },
}

/// Command extractor that derives one Workbench from the invoking native
/// WebView. It is impossible to construct from a payload field.
pub(crate) struct CallerWorkbench(Arc<Workbench>);

impl CallerWorkbench {
    pub(crate) fn inner(&self) -> &Workbench {
        &self.0
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for CallerWorkbench {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let directory = command
            .message
            .state_ref()
            .try_get::<NativeWindowDirectory>()
            .ok_or_else(|| InvokeError::from("native Window directory is unavailable"))?;
        let owner_label = command.message.webview().window().label().to_owned();
        Ok(Self(directory.workbench_for_label(&owner_label)))
    }
}

impl Default for NativeWindowDirectory {
    fn default() -> Self {
        Self {
            editor_windows: Arc::new(Mutex::new(BTreeMap::new())),
            process_runtime: ProcessWorkbenchRuntime::default(),
            generator: prisena_core::generator::GeneratorRuntime::default(),
            closing_generators: Arc::new(Mutex::new(BTreeSet::new())),
            closing_opens: Arc::new(Mutex::new(BTreeSet::new())),
            open_shutdown_started: Arc::new(AtomicBool::new(false)),
            workbenches: Arc::new(Mutex::new(BTreeMap::new())),
            root_owners: Arc::new(tokio::sync::Mutex::new(RootOwners::default())),
            next_window_sequence: Arc::new(AtomicU64::new(0)),
            open_budget_policy: Arc::new(Mutex::new(OpenBudgetPolicy::default())),
        }
    }
}

impl NativeWindowDirectory {
    pub(crate) fn close_editor_windows<R: Runtime>(&self, app: &AppHandle<R>, owner: &str) {
        let labels: Vec<_> = self
            .editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(_, parent)| parent.as_str() == owner)
            .map(|(label, _)| label.clone())
            .collect();
        for label in labels {
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.close();
            }
        }
    }
    pub(crate) fn pending_open_workbench(&self, label: &str) -> Option<Arc<Workbench>> {
        self.lock_workbenches()
            .get(label)
            .filter(|workbench| workbench.has_pending_opens())
            .cloned()
    }
    pub(crate) fn claim_open_close(&self, label: &str) -> bool {
        self.closing_opens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(label.to_owned())
    }
    pub(crate) fn has_pending_opens(&self) -> bool {
        self.lock_workbenches()
            .values()
            .any(|w| w.has_pending_opens())
    }
    pub(crate) fn claim_open_shutdown(&self) -> bool {
        !self.open_shutdown_started.swap(true, Ordering::AcqRel)
    }
    pub(crate) async fn shutdown_opens(&self) {
        let workbenches: Vec<_> = self.lock_workbenches().values().cloned().collect();
        for workbench in &workbenches {
            workbench.stop_open_admission();
        }
        for workbench in workbenches {
            workbench.shutdown_opens().await;
        }
    }
    pub(crate) fn generator(&self) -> &prisena_core::generator::GeneratorRuntime {
        &self.generator
    }

    pub(crate) fn claim_generator_close(&self, owner: &str) -> bool {
        self.closing_generators
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(owner.to_owned())
    }

    pub(crate) fn workbench_for<R: Runtime>(
        &self,
        owner_window: &WebviewWindow<R>,
    ) -> Arc<Workbench> {
        self.workbench_for_label(owner_window.label())
    }

    pub(crate) fn workbench_for_label(&self, owner_window_label: &str) -> Arc<Workbench> {
        let policy = self
            .open_budget_policy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut workbenches = self.lock_workbenches();
        Arc::clone(
            workbenches
                .entry(owner_window_label.to_owned())
                .or_insert_with(|| {
                    Arc::new(
                        self.process_runtime
                            .new_window_workbench_with_policy(policy)
                            .unwrap_or_else(|_| self.process_runtime.new_window_workbench()),
                    )
                }),
        )
    }

    /// Releases only one Window's Roots, Sessions, attempts, and registries.
    /// Application-wide Connection settings live under a separate owner.
    pub(crate) async fn close_window(&self, owner_window_label: &str) -> bool {
        self.editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(owner_window_label);
        // Twice, and both are load-bearing. This one drains before the Roots,
        // generator and registries this Window owns are released, so a reader
        // still in flight is not left holding a Root that has gone. The one
        // after the map removal covers work admitted while that release ran.
        // `Workbench::shutdown_opens` closes its own admission first and is
        // idempotent, so the second call is free when the first already drained.
        if let Some(workbench) = self.pending_open_workbench(owner_window_label) {
            workbench.shutdown_opens().await;
        }
        self.closing_opens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(owner_window_label);
        let generator = self.generator.clone();
        let owner = owner_window_label.to_owned();
        let _ = tokio::task::spawn_blocking(move || generator.drain_window(&owner)).await;
        self.closing_generators
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(owner_window_label);
        self.release_root_ownership(owner_window_label).await;
        let workbench = self.lock_workbenches().remove(owner_window_label);
        if let Some(workbench) = &workbench {
            workbench.shutdown_opens().await;
        }
        workbench.is_some()
    }

    pub(crate) fn next_native_window_label(&self) -> String {
        let sequence = self
            .next_window_sequence
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        format!("prisena-window-{sequence}")
    }

    /// Focuses an existing path owner, binds a truly blank caller, or creates
    /// a new native Window. The canonical identity and owner map never cross
    /// IPC, and one identity decision is serialized through this method.
    pub(crate) async fn open_local_root<R: Runtime>(
        &self,
        caller: &WebviewWindow<R>,
        prepared: &PreparedLocalWorkspaceRoot,
    ) -> CommandResult<OpenRootOutcome> {
        let identity = WorkspaceRootIdentity::Local(prepared.identity());
        let caller_label = caller.label().to_owned();
        let mut owners = self.root_owners.lock().await;

        if let Some(owner_label) = owners.by_identity.get(&identity).cloned() {
            if owner_label == caller_label {
                let workbench = self.workbench_for(caller);
                let root = prisena_core::current_workspace_root(&workbench)
                    .await
                    .ok_or_else(|| "The caller Window lost its local Root binding".to_owned())?;
                return Ok(OpenRootOutcome::BoundCaller { root });
            }
            if let Some(owner_window) = caller.app_handle().get_webview_window(&owner_label) {
                owner_window
                    .set_focus()
                    .map_err(|_| "Could not focus the Window that owns this path".to_owned())?;
                return Ok(OpenRootOutcome::FocusedExisting {
                    window_id: owner_label,
                });
            }

            // A missing native Window cannot retain authority. Remove the
            // stale directory entry before making the fresh decision.
            owners.by_identity.remove(&identity);
            owners.by_window.remove(&owner_label);
            self.lock_workbenches().remove(&owner_label);
        }

        let caller_workbench = self.workbench_for(caller);
        if let Some(root) =
            prisena_core::bind_prepared_local_workspace_root_if_blank(&caller_workbench, prepared)
                .await?
        {
            owners
                .by_identity
                .insert(identity.clone(), caller_label.clone());
            owners.by_window.insert(caller_label, identity);
            return Ok(OpenRootOutcome::BoundCaller { root });
        }

        let window_id = self.next_native_window_label();
        let workbench = self.workbench_for_label(&window_id);
        let root = prisena_core::bind_prepared_local_workspace_root_if_blank(&workbench, prepared)
            .await?
            .ok_or_else(|| "A newly created Window was not empty".to_owned())?;
        let new_window = build_workbench_window(caller.app_handle(), &window_id);
        if new_window.is_err() {
            self.lock_workbenches().remove(&window_id);
            return Err("Could not create a Window for the selected path".to_owned());
        }
        owners
            .by_identity
            .insert(identity.clone(), window_id.clone());
        owners.by_window.insert(window_id.clone(), identity);
        Ok(OpenRootOutcome::OpenedWindow { window_id, root })
    }

    /// Applies the same one-path ownership rule to one committed Mounted Root.
    /// `newWindow` skips blank-caller binding, but an already owned Mount still
    /// focuses its sole owner rather than creating duplicate authority.
    pub(crate) async fn open_mounted_root<R: Runtime>(
        &self,
        caller: &WebviewWindow<R>,
        prepared: &PreparedMountedWorkspaceRoot,
        disposition: OpenRootDisposition,
    ) -> CommandResult<OpenRootOutcome> {
        let identity = WorkspaceRootIdentity::Mounted(prepared.identity());
        let caller_label = caller.label().to_owned();
        let mut owners = self.root_owners.lock().await;

        if let Some(owner_label) = owners.by_identity.get(&identity).cloned() {
            if owner_label == caller_label {
                let workbench = self.workbench_for(caller);
                let root = prisena_core::current_workspace_root(&workbench)
                    .await
                    .ok_or_else(|| "The caller Window lost its Mounted Root binding".to_owned())?;
                return Ok(OpenRootOutcome::BoundCaller { root });
            }
            if let Some(owner_window) = caller.app_handle().get_webview_window(&owner_label) {
                owner_window.set_focus().map_err(|_| {
                    "Could not focus the Window that owns this Mounted Root".to_owned()
                })?;
                return Ok(OpenRootOutcome::FocusedExisting {
                    window_id: owner_label,
                });
            }
            owners.by_identity.remove(&identity);
            owners.by_window.remove(&owner_label);
            self.lock_workbenches().remove(&owner_label);
        }

        if matches!(disposition, OpenRootDisposition::FocusOrOpen) {
            let caller_workbench = self.workbench_for(caller);
            if let Some(root) = prisena_core::bind_prepared_mounted_workspace_root_if_blank(
                &caller_workbench,
                prepared,
            )
            .await?
            {
                owners
                    .by_identity
                    .insert(identity.clone(), caller_label.clone());
                owners.by_window.insert(caller_label, identity);
                return Ok(OpenRootOutcome::BoundCaller { root });
            }
        }

        let window_id = self.next_native_window_label();
        let workbench = self.workbench_for_label(&window_id);
        let root =
            prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, prepared)
                .await?
                .ok_or_else(|| "A newly created Window was not empty".to_owned())?;
        let new_window = build_workbench_window(caller.app_handle(), &window_id);
        if new_window.is_err() {
            self.lock_workbenches().remove(&window_id);
            return Err("Could not create a Window for the Mounted Root".to_owned());
        }
        owners
            .by_identity
            .insert(identity.clone(), window_id.clone());
        owners.by_window.insert(window_id.clone(), identity);
        Ok(OpenRootOutcome::OpenedWindow { window_id, root })
    }

    pub(crate) async fn close_workspace_path(&self, owner_window_label: &str) -> bool {
        let workbench = self.workbench_for_label(owner_window_label);
        let mut owners = self.root_owners.lock().await;
        if let Some(identity) = owners.by_window.remove(owner_window_label) {
            owners.by_identity.remove(&identity);
        }
        prisena_core::close_workspace_path(&workbench).await
    }

    pub(crate) async fn remove_workspace_root(
        &self,
        owner_window_label: &str,
        root_id: String,
    ) -> CommandResult<bool> {
        let workbench = self.workbench_for_label(owner_window_label);
        let mut owners = self.root_owners.lock().await;
        let removed = prisena_core::remove_workspace_root(&workbench, root_id).await?;
        if removed && let Some(identity) = owners.by_window.remove(owner_window_label) {
            owners.by_identity.remove(&identity);
        }
        Ok(removed)
    }

    pub(crate) async fn release_root_ownership(&self, owner_window_label: &str) {
        let mut owners = self.root_owners.lock().await;
        if let Some(identity) = owners.by_window.remove(owner_window_label) {
            owners.by_identity.remove(&identity);
        }
    }

    /// Unbinds every Window whose runtime Root came from one of the changed or
    /// forgotten application-wide Mount specifications. Existing Sessions and
    /// retained evidence remain in those Window Workbenches.
    pub(crate) async fn invalidate_mounted_roots(&self, mount_ids: &[String]) -> usize {
        if mount_ids.is_empty() {
            return 0;
        }
        let owner_labels = {
            let mut owners = self.root_owners.lock().await;
            let identities = owners
                .by_identity
                .keys()
                .filter(|identity| {
                    matches!(
                        identity,
                        WorkspaceRootIdentity::Mounted(mounted)
                            if mount_ids.iter().any(|mount_id| mounted.matches_mount_id(mount_id))
                    )
                })
                .cloned()
                .collect::<Vec<_>>();
            let mut labels = Vec::with_capacity(identities.len());
            for identity in identities {
                if let Some(label) = owners.by_identity.remove(&identity) {
                    owners.by_window.remove(&label);
                    labels.push(label);
                }
            }
            labels
        };
        for label in &owner_labels {
            let workbench = self.workbench_for_label(label);
            prisena_core::close_workspace_path(&workbench).await;
        }
        owner_labels.len()
    }

    #[cfg(test)]
    pub(crate) fn window_count(&self) -> usize {
        self.lock_workbenches().len()
    }

    fn lock_workbenches(&self) -> MutexGuard<'_, BTreeMap<String, Arc<Workbench>>> {
        self.workbenches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Routes one committed Open budget policy to every Window. Replacement
    /// affects later Open Attempts only, so an attempt already running and a
    /// published Session keep the policy version they froze.
    pub(crate) async fn replace_open_budget_policy(&self, policy: &OpenBudgetPolicy) {
        let workbenches: Vec<Arc<Workbench>> = {
            *self
                .open_budget_policy
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = policy.clone();
            self.lock_workbenches().values().map(Arc::clone).collect()
        };
        for workbench in workbenches {
            // A refused policy leaves that Window on its previous one rather
            // than failing the commit the user already made.
            let _ = workbench.replace_open_budget_policy(policy.clone()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_popups_admit_only_the_owners_exact_application_page() {
        for base in ["http://localhost:1420/", "tauri://localhost/"] {
            let owner: tauri::Url = base.parse().unwrap();
            let approved: tauri::Url = format!("{base}#editor-window=editor-1").parse().unwrap();
            assert!(is_editor_window_url(&owner, &approved));
            for rejected in [
                format!("{base}#editor-window=editor-"),
                format!("{base}#editor-window=editor-../main"),
                format!("{base}other#editor-window=editor-1"),
                format!("{base}?source=other#editor-window=editor-1"),
                "https://example.com/#editor-window=editor-1".to_owned(),
                "about:blank".to_owned(),
            ] {
                assert!(!is_editor_window_url(&owner, &rejected.parse().unwrap()));
            }
        }
    }
    use prisena_core::application_preferences::EffectiveOpenBudget;
    use prisena_core::open_budget_config::open_budget_policy;

    const MEBIBYTE: u64 = 1024 * 1024;

    fn committed_policy(process_sessions: u32) -> OpenBudgetPolicy {
        open_budget_policy(EffectiveOpenBudget {
            session_retained_mib: 192,
            process_retained_mib: 512,
            process_sessions,
            open_deadline_seconds: 45,
        })
    }

    /// Opening & Resources applies natively rather than in the WebView, so a
    /// commit has to reach every Window that already exists.
    #[tokio::test]
    async fn a_committed_policy_reaches_every_open_window() {
        let directory = NativeWindowDirectory::default();
        let first = directory.workbench_for_label("window-1");
        let second = directory.workbench_for_label("window-2");
        assert_eq!(first.open_budget_policy().await.process.sessions, 32);
        assert_eq!(second.open_budget_policy().await.process.sessions, 32);

        directory
            .replace_open_budget_policy(&committed_policy(8))
            .await;

        for workbench in [&first, &second] {
            let policy = workbench.open_budget_policy().await;
            assert_eq!(policy.process.sessions, 8);
            assert_eq!(policy.common.session_retained_bytes, 192 * MEBIBYTE);
            assert_eq!(policy.common.deadline_millis, 45_000);
        }
    }

    /// A Window opened after the commit must not start on the defaults.
    #[tokio::test]
    async fn a_window_opened_later_adopts_the_committed_policy() {
        let directory = NativeWindowDirectory::default();
        directory
            .replace_open_budget_policy(&committed_policy(4))
            .await;

        let opened_later = directory.workbench_for_label("window-late");
        assert_eq!(opened_later.open_budget_policy().await.process.sessions, 4);
    }

    /// Closing one Window releases only its own Workbench; the rest keep the
    /// policy they adopted.
    #[tokio::test]
    async fn closing_one_window_leaves_the_others_on_the_committed_policy() {
        let directory = NativeWindowDirectory::default();
        let kept = directory.workbench_for_label("window-kept");
        directory.workbench_for_label("window-closed");
        directory
            .replace_open_budget_policy(&committed_policy(6))
            .await;

        assert!(directory.close_window("window-closed").await);
        assert_eq!(kept.open_budget_policy().await.process.sessions, 6);

        // Reopening that label gets a fresh Workbench on the committed policy.
        let reopened = directory.workbench_for_label("window-closed");
        assert_eq!(reopened.open_budget_policy().await.process.sessions, 6);
    }
}
