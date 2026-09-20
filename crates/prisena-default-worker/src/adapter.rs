use std::collections::{BTreeMap, btree_map::Entry};
use std::sync::{Arc, Mutex};

use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    RetainedProjectionRequest,
};

use crate::catalog::{
    AdapterContribution, CatalogError, CatalogMode, CompiledFormatSet,
    ValidatedDefaultWorkerCatalog, validate_adapter_catalog,
};

pub trait DefaultFormatAdapter: Send + Sync + 'static {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution;

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure>;

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _ = request;
        Err(AdapterFailure::new("unsupported", "projection"))
    }

    fn release_session(&self, _session_id: &str) {}

    fn release_owner(&self, _owner: &OwnerReference) {}

    fn revoke_connection_revision(&self, _connection_revision: &str) -> Result<(), AdapterFailure> {
        Ok(())
    }
}

pub struct WorkerAssembly {
    catalog: ValidatedDefaultWorkerCatalog,
    adapter: Arc<AdapterSet>,
}

impl WorkerAssembly {
    pub fn catalog(&self) -> &ValidatedDefaultWorkerCatalog {
        &self.catalog
    }

    pub fn runtime_adapter(&self) -> Arc<dyn FormatWorkerAdapter> {
        self.adapter.clone()
    }
}

pub fn assemble_worker(
    platform: &PlatformIdentity,
    mode: CatalogMode,
    compiled: &CompiledFormatSet,
    adapters: Vec<Arc<dyn DefaultFormatAdapter>>,
) -> Result<WorkerAssembly, CatalogError> {
    let contributions = adapters
        .iter()
        .map(|adapter| {
            let mut contribution = adapter.contribution(platform);
            if !compiled.has_lifecycle_test_adapter() {
                compiled.retain_compiled_capabilities(&mut contribution);
            }
            contribution
        })
        .collect::<Vec<_>>();
    let catalog = validate_adapter_catalog(platform, mode, compiled, &contributions)?;
    let mut routes = BTreeMap::new();
    for (adapter, contribution) in adapters.iter().zip(&contributions) {
        for operation in &contribution.operations {
            routes.insert(
                operation.operation.operation_key.clone(),
                Arc::clone(adapter),
            );
        }
    }
    Ok(WorkerAssembly {
        catalog,
        adapter: Arc::new(AdapterSet {
            routes,
            adapters,
            sessions: Mutex::new(BTreeMap::new()),
        }),
    })
}

struct AdapterSet {
    routes: BTreeMap<String, Arc<dyn DefaultFormatAdapter>>,
    adapters: Vec<Arc<dyn DefaultFormatAdapter>>,
    sessions: Mutex<BTreeMap<String, SessionAdapterBinding>>,
}

struct SessionAdapterBinding {
    adapter: Arc<dyn DefaultFormatAdapter>,
    window_id: Option<String>,
}

impl AdapterSet {
    fn operation_adapter(
        &self,
        operation_key: &str,
        session_id: Option<&str>,
    ) -> Result<Arc<dyn DefaultFormatAdapter>, AdapterFailure> {
        let operation_adapter = self
            .routes
            .get(operation_key)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownOperation", "operation"))?;
        let Some(session_id) = session_id else {
            return Ok(operation_adapter);
        };
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let session_adapter = sessions
            .get(session_id)
            .map(|binding| &binding.adapter)
            .ok_or_else(|| AdapterFailure::new("unknownSessionRoute", "session"))?;
        if Arc::ptr_eq(&operation_adapter, session_adapter) {
            Ok(operation_adapter)
        } else {
            Err(AdapterFailure::new("sessionOperationMismatch", "session"))
        }
    }

    fn record_session(
        &self,
        session_id: &str,
        adapter: &Arc<dyn DefaultFormatAdapter>,
        owner: &OwnerReference,
    ) -> Result<bool, AdapterFailure> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        match sessions.entry(session_id.into()) {
            Entry::Vacant(entry) => {
                entry.insert(SessionAdapterBinding {
                    adapter: Arc::clone(adapter),
                    window_id: owner.window_id.clone(),
                });
                Ok(true)
            }
            Entry::Occupied(_) => {
                // The common runtime owns the authoritative Session registry.
                // Preserve this first routing entry and return the publication
                // unchanged so its duplicate check fences the Worker epoch.
                Ok(false)
            }
        }
    }
}

impl FormatWorkerAdapter for AdapterSet {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let adapter = self.operation_adapter(&job.operation_key, job.session_id.as_deref())?;
        let owner = job.owner.clone();
        let result = adapter.execute(job, context)?;
        if let Some(session_id) = &result.published_session_id {
            self.record_session(session_id, &adapter, &owner)?;
        }
        Ok(result)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.operation_adapter(&request.operation_key, Some(&request.session_id))?
            .project_retained(request)
    }

    fn release_session(&self, session_id: &str) {
        let binding = self
            .sessions
            .lock()
            .expect("adapter session routing mutex poisoned")
            .remove(session_id);
        if let Some(binding) = binding {
            binding.adapter.release_session(session_id);
        }
    }

    fn release_owner(&self, owner: &OwnerReference) {
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => self
                .sessions
                .lock()
                .expect("adapter session routing mutex poisoned")
                .retain(|_, binding| binding.window_id != owner.window_id),
            Some(OwnerKind::Session) => {
                if let Some(session_id) = &owner.owner_id {
                    self.sessions
                        .lock()
                        .expect("adapter session routing mutex poisoned")
                        .remove(session_id);
                }
            }
            _ => {}
        }
        for adapter in &self.adapters {
            adapter.release_owner(owner);
        }
    }

    fn revoke_connection_revision(&self, connection_revision: &str) -> Result<(), AdapterFailure> {
        for adapter in &self.adapters {
            adapter.revoke_connection_revision(connection_revision)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingAdapter {
        released_sessions: AtomicUsize,
        released_owners: AtomicUsize,
    }

    impl CountingAdapter {
        fn new() -> Self {
            Self {
                released_sessions: AtomicUsize::new(0),
                released_owners: AtomicUsize::new(0),
            }
        }
    }

    impl DefaultFormatAdapter for CountingAdapter {
        fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
            panic!("the routing test does not assemble a catalog")
        }

        fn execute(
            &self,
            _job: AdapterJob,
            _context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            panic!("the routing test records publication directly")
        }

        fn release_session(&self, _session_id: &str) {
            self.released_sessions.fetch_add(1, Ordering::Relaxed);
        }

        fn release_owner(&self, _owner: &OwnerReference) {
            self.released_owners.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn duplicate_publication_does_not_replace_the_first_session_owner() {
        let first = Arc::new(CountingAdapter::new());
        let second = Arc::new(CountingAdapter::new());
        let first_dyn: Arc<dyn DefaultFormatAdapter> = first.clone();
        let second_dyn: Arc<dyn DefaultFormatAdapter> = second.clone();
        let adapters = AdapterSet {
            routes: BTreeMap::new(),
            adapters: vec![first_dyn.clone(), second_dyn.clone()],
            sessions: Mutex::new(BTreeMap::new()),
        };

        let owner = OwnerReference {
            kind: OwnerKind::Open as i32,
            window_id: Some("window-1".into()),
            owner_id: Some("open-1".into()),
        };
        adapters
            .record_session("session-1", &first_dyn, &owner)
            .unwrap();
        assert!(
            !adapters
                .record_session("session-1", &second_dyn, &owner)
                .unwrap()
        );
        adapters.release_session("session-1");
        assert_eq!(first.released_sessions.load(Ordering::Relaxed), 1);
        assert_eq!(second.released_sessions.load(Ordering::Relaxed), 0);

        adapters.release_owner(&OwnerReference::default());
        assert_eq!(first.released_owners.load(Ordering::Relaxed), 1);
        assert_eq!(second.released_owners.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn process_release_drops_session_routes_for_its_window() {
        let adapter = Arc::new(CountingAdapter::new());
        let adapter_dyn: Arc<dyn DefaultFormatAdapter> = adapter.clone();
        let adapters = AdapterSet {
            routes: BTreeMap::new(),
            adapters: vec![adapter_dyn.clone()],
            sessions: Mutex::new(BTreeMap::new()),
        };
        for (session, window) in [("session-1", "window-1"), ("session-2", "window-2")] {
            adapters
                .record_session(
                    session,
                    &adapter_dyn,
                    &OwnerReference {
                        kind: OwnerKind::Open as i32,
                        window_id: Some(window.into()),
                        owner_id: Some(format!("open-{session}")),
                    },
                )
                .unwrap();
        }

        adapters.release_owner(&OwnerReference {
            kind: OwnerKind::Process as i32,
            window_id: Some("window-1".into()),
            owner_id: Some("process-1".into()),
        });
        let sessions = adapters.sessions.lock().unwrap();
        assert!(!sessions.contains_key("session-1"));
        assert!(sessions.contains_key("session-2"));
    }

    #[test]
    fn session_routes_reject_an_operation_owned_by_another_adapter() {
        let first = Arc::new(CountingAdapter::new());
        let second = Arc::new(CountingAdapter::new());
        let first_dyn: Arc<dyn DefaultFormatAdapter> = first;
        let second_dyn: Arc<dyn DefaultFormatAdapter> = second;
        let adapters = AdapterSet {
            routes: BTreeMap::from([
                ("first.query".into(), first_dyn.clone()),
                ("second.query".into(), second_dyn),
            ]),
            adapters: vec![first_dyn.clone()],
            sessions: Mutex::new(BTreeMap::new()),
        };
        adapters
            .record_session(
                "session-1",
                &first_dyn,
                &OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-1".into()),
                    owner_id: Some("open-1".into()),
                },
            )
            .unwrap();

        assert!(
            adapters
                .operation_adapter("first.query", Some("session-1"))
                .is_ok()
        );
        assert_eq!(
            adapters
                .operation_adapter("second.query", Some("session-1"))
                .err()
                .unwrap()
                .code,
            "sessionOperationMismatch"
        );
    }

    #[test]
    fn session_owner_release_removes_its_route() {
        let adapter = Arc::new(CountingAdapter::new());
        let adapter_dyn: Arc<dyn DefaultFormatAdapter> = adapter;
        let adapters = AdapterSet {
            routes: BTreeMap::new(),
            adapters: vec![adapter_dyn.clone()],
            sessions: Mutex::new(BTreeMap::new()),
        };
        adapters
            .record_session(
                "session-1",
                &adapter_dyn,
                &OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-1".into()),
                    owner_id: Some("open-1".into()),
                },
            )
            .unwrap();
        adapters.release_owner(&OwnerReference {
            kind: OwnerKind::Session as i32,
            window_id: Some("window-1".into()),
            owner_id: Some("session-1".into()),
        });
        assert!(adapters.sessions.lock().unwrap().is_empty());
    }
}
