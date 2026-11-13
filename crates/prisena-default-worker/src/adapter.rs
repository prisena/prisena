//! Assembly of the one adapter a Worker process serves.

use std::collections::BTreeMap;
use std::sync::Arc;

use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1, PlatformIdentity};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, HdfsExecutionError,
    JobExecutionContext, NativeHdfsBaseCensus, NativeHdfsBaseOwner, NativeHdfsBaseRetirement,
    NativeHdfsBaseRoot, NativeHdfsBaseTracker, QueryMemoryLedger, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::plugin::{DeclaredQuerySetting, PluginManifest};

use crate::catalog::{
    CatalogError, ValidatedDefaultWorkerCatalog, retain_compiled, validate_adapter_catalog,
};

pub struct WorkerAssembly {
    catalog: ValidatedDefaultWorkerCatalog,
    adapter: Arc<AssembledAdapter>,
    roots: Option<NativeWorkerRoots>,
}

struct NativeWorkerRoots {
    outer: NativeHdfsBaseRetirement,
    native: NativeHdfsBaseRetirement,
    admission: NativeHdfsBaseRetirement,
}

impl NativeWorkerRoots {
    fn retire_joined(self) -> Result<(), HdfsExecutionError> {
        let Self {
            outer,
            native,
            admission,
        } = self;
        let mut pending = [outer, native, admission].into_iter();
        while let Some(root) = pending.next() {
            if let Err(refused) = root.retire_after_join() {
                if let Some(owner) = refused.owner {
                    std::mem::forget(owner);
                }
                for owner in pending {
                    std::mem::forget(owner);
                }
                return Err(refused.error);
            }
        }
        Ok(())
    }
}

impl WorkerAssembly {
    pub fn catalog(&self) -> &ValidatedDefaultWorkerCatalog {
        &self.catalog
    }

    pub fn runtime_adapter(&self) -> Arc<dyn FormatWorkerAdapter> {
        self.adapter.clone()
    }

    pub(crate) fn native_factory_layouts(
        &self,
    ) -> Result<[prisena_format_worker_runtime::NativeHdfsBaseSourceLayouts; 3], HdfsExecutionError>
    {
        Ok([
            self.adapter.native_hdfs_source_layouts()?,
            self.adapter.adapter.native_factory_root_layouts()?,
            self.adapter
                .hdfs_admission
                .as_ref()
                .ok_or(HdfsExecutionError::Authority)?
                .native_hdfs_source_layouts()?,
        ])
    }

    /// Called only after the actual native runtime's successful joined return.
    pub(crate) fn retire_joined(self) -> Result<(), HdfsExecutionError> {
        let Self {
            catalog,
            adapter,
            roots,
        } = self;
        drop(adapter);
        drop(catalog);
        if let Some(roots) = roots {
            roots.retire_joined()?;
        }
        Ok(())
    }

    /// An error return is not proof that a spawned runtime joined.
    pub(crate) fn retain_unresolved_roots(self) {
        if self.roots.is_some() {
            std::mem::forget(self);
        }
    }
}

/// Assemble the one adapter a process serves. A repository plugin's
/// contribution is narrowed to what this binary compiles and checked against
/// its manifest; only the non-shipping lifecycle adapter has none.
pub fn assemble_worker(
    platform: &PlatformIdentity,
    adapter: Arc<dyn DefaultFormatAdapter>,
    manifest: Option<&PluginManifest>,
) -> Result<WorkerAssembly, CatalogError> {
    assemble_worker_parts(platform, adapter, manifest, None)
}

pub(crate) fn assemble_worker_native_owned(
    platform: &PlatformIdentity,
    bundle: prisena_plugin_sdk::plugin::NativeAdapterFactoryBundle,
    manifest: &PluginManifest,
    admission: NativeHdfsBaseOwner<prisena_plugin_sdk::session_admission::SessionAdmission>,
) -> Result<WorkerAssembly, CatalogError> {
    let native = bundle.retirement;
    let admission_alias = admission.alias();
    let admission_retirement = admission.into_retirement();
    assemble_worker_parts(
        platform,
        bundle.adapter,
        Some(manifest),
        Some((native, admission_retirement, admission_alias)),
    )
}

fn assemble_worker_parts(
    platform: &PlatformIdentity,
    adapter: Arc<dyn DefaultFormatAdapter>,
    manifest: Option<&PluginManifest>,
    native: Option<(
        NativeHdfsBaseRetirement,
        NativeHdfsBaseRetirement,
        Arc<prisena_plugin_sdk::session_admission::SessionAdmission>,
    )>,
) -> Result<WorkerAssembly, CatalogError> {
    let mut contribution = adapter.contribution(platform);
    if let Some(manifest) = manifest {
        retain_compiled(&mut contribution, manifest);
    }
    let catalog = validate_adapter_catalog(platform, &contribution, manifest)?;
    let declarations = contribution
        .operations
        .iter()
        .map(|operation| {
            Ok((
                operation.operation.operation_key.clone(),
                ResolvedDeclaration {
                    declaration: operation.operation.clone(),
                    local: adapter
                        .local_live_read_profile(&operation.operation.operation_key)
                        .map(crate::local_live_read::PreparedLocalProfile::resolve)
                        .transpose()
                        .map_err(|_| CatalogError {
                            code: crate::catalog::CatalogErrorCode::InvalidOperationCatalog,
                            subject: operation.operation.operation_key.clone(),
                        })?,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>, CatalogError>>()?;
    let admission = native.as_ref().map(|(_, _, admission)| admission.clone());
    let assembled = AssembledAdapter {
        adapter,
        declarations,
        query_settings: manifest.map_or(&[], |manifest| manifest.query_settings),
        query_resources: Arc::new(QueryMemoryLedger::default()),
        native_tracker: NativeHdfsBaseTracker::default(),
        hdfs_admission: admission,
    };
    let (adapter, roots) = if let Some((native, admission, _)) = native {
        let outer = NativeHdfsBaseOwner::new_non_hdfs(assembled).map_err(|_| CatalogError {
            code: crate::catalog::CatalogErrorCode::InvalidOperationCatalog,
            subject: "native-base-root".into(),
        })?;
        (
            outer.alias(),
            Some(NativeWorkerRoots {
                outer: outer.into_retirement(),
                native,
                admission,
            }),
        )
    } else {
        (Arc::new(assembled), None)
    };
    Ok(WorkerAssembly {
        catalog,
        adapter,
        roots,
    })
}

/// The one adapter a Worker process serves, behind the operations its
/// catalog declares. Its Sessions are the adapter's own (`SessionStore`); the
/// common runtime's registry decides which of them exist in this epoch.
struct AssembledAdapter {
    adapter: Arc<dyn DefaultFormatAdapter>,
    declarations: BTreeMap<String, ResolvedDeclaration>,
    /// The plugin's declared Query settings, which the shared executor applies.
    query_settings: &'static [DeclaredQuerySetting],
    query_resources: Arc<QueryMemoryLedger>,
    native_tracker: NativeHdfsBaseTracker,
    hdfs_admission: Option<Arc<prisena_plugin_sdk::session_admission::SessionAdmission>>,
}

struct ResolvedDeclaration {
    declaration: OperationDeclarationV1,
    local: Option<crate::local_live_read::PreparedLocalProfile>,
}

impl NativeHdfsBaseRoot for AssembledAdapter {
    fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker {
        &self.native_tracker
    }
    fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker {
        &mut self.native_tracker
    }
    fn native_hdfs_components(
        &self,
        _census: &mut NativeHdfsBaseCensus,
    ) -> Result<(), HdfsExecutionError> {
        // HDFS Open never reads the preexisting declarations BTree or Query ledger.
        Ok(())
    }
}

impl AssembledAdapter {
    fn declaration(&self, operation_key: &str) -> Result<&OperationDeclarationV1, AdapterFailure> {
        self.declarations
            .get(operation_key)
            .map(|resolved| &resolved.declaration)
            .ok_or_else(|| AdapterFailure::new("unknownOperation", "operation"))
    }
}

impl FormatWorkerAdapter for AssembledAdapter {
    fn install_native_factory_roots(
        &self,
        base: &prisena_format_worker_runtime::NativeFactoryBase<'_>,
    ) -> Result<(), HdfsExecutionError> {
        let admission = self
            .hdfs_admission
            .as_ref()
            .ok_or(HdfsExecutionError::Authority)?;
        self.install_native_factory_base(base, "outer")?;
        self.adapter.install_native_factory_root(base)?;
        admission.install_native_factory_base(base, "admission")
    }

    fn execute_hdfs_open(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> prisena_format_worker_runtime::OwnedHdfsOpenOutcome {
        use prisena_format_worker_runtime::OwnedHdfsOpenOutcome as Outcome;
        let fail = |code| Outcome::Failure(context.owned_hdfs_open_failure(code, "reader"));
        let Some(execution) = job.hdfs_execution.as_ref() else {
            return fail("nativeOriginalMissing");
        };
        if context.validate_original_hdfs_execution(execution).is_err()
            || job.reader_input.is_none()
            || job.hdfs_native_bases.is_some()
        {
            return fail("nativeOriginalMismatch");
        }
        let outer = match self.adopt_current_native_base(execution) {
            Ok(value) => value,
            Err(_) => return fail("nativeOuterBaseRefused"),
        };
        let native = match self.adapter.adopt_hdfs_native_base(&context, execution) {
            Ok(value) => value,
            Err(_) => return fail("nativeAdapterBaseRefused"),
        };
        let Some(admission) = self.hdfs_admission.as_ref() else {
            return fail("nativeAdmissionMissing");
        };
        let admission = match admission.adopt_current_native_base(execution) {
            Ok(value) => value,
            Err(_) => return fail("nativeAdmissionBaseRefused"),
        };
        job.hdfs_native_bases = Some(
            match context.bind_hdfs_session_bases(outer, native, admission) {
                Ok(value) => value,
                Err(_) => return fail("nativeBaseBindingRefused"),
            },
        );
        self.adapter.execute_hdfs_open(job, context)
    }

    fn project_hdfs_retained(
        &self,
        mut request: RetainedProjectionRequest,
    ) -> prisena_format_worker_runtime::OwnedHdfsProjectionOutcome {
        use prisena_format_worker_runtime::OwnedHdfsProjectionOutcome as Outcome;
        let failure = |request: &RetainedProjectionRequest, code| {
            Outcome::Failure(request.owned_hdfs_projection_failure(code, "reader"))
        };
        if request
            .hdfs_session
            .as_ref()
            .is_none_or(|marker| marker.validate(&request).is_err())
        {
            return failure(&request, "nativeProjectionIdentityRefused");
        }
        let Some(current) = request.memory.as_ref() else {
            return failure(&request, "nativeProjectionIssuerMissing");
        };
        let outer = match self.adopt_current_projection_base(current) {
            Ok(value) => value,
            Err(_) => return failure(&request, "nativeProjectionOuterRefused"),
        };
        request.native_base = Some(match self.adapter.adopt_hdfs_projection_base(current) {
            Ok(value) => value,
            Err(_) => return failure(&request, "nativeProjectionBaseRefused"),
        });
        let result = self.adapter.project_hdfs_retained(request);
        drop(outer);
        result
    }

    fn hdfs_open_resource_profile(
        &self,
        operation_key: &str,
    ) -> Option<prisena_format_worker_runtime::HdfsOpenResourceProfile> {
        let declaration = self.declarations.get(operation_key)?;
        if declaration.declaration.class != OperationClassV1::Open
            || !declaration.declaration.required_authority.contains(
                &prisena_format_plugin_contract::OperationAuthorityKindV1::ReaderRangeRead,
            )
        {
            return None;
        }
        // The actual runtime freezes this compiled value once at startup.
        self.adapter.hdfs_open_resource_profile(operation_key)
    }

    fn local_live_read_profile(
        &self,
        operation_key: &str,
    ) -> Option<prisena_format_worker_runtime::LocalExecutionResourceProfile> {
        self.declarations
            .get(operation_key)
            .and_then(|resolved| resolved.local.as_ref())
            .map(|prepared| prepared.profile.resources)
    }

    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        Some(Arc::clone(&self.query_resources))
    }

    fn query_execution_weight(
        &self,
        operation_key: &str,
        settings: &prisena_format_plugin_contract::QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        let declaration = self.declaration(operation_key)?;
        let query = declaration
            .query
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("queryDeclarationMissing", "query"))?;
        prisena_format_plugin_contract::validate_query_settings_v1(query, settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
        crate::query_engine::DataFusionSettings::decode(settings, self.query_settings)
            .map(|settings| settings.executor_threads)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.hdfs_execution.is_some() {
            return Err(AdapterFailure::new("ownedNativeOutcomeRequired", "reader"));
        }
        let declaration = self.declaration(&job.operation_key)?;
        if declaration.class == OperationClassV1::EngineExecution {
            if let Some(account) = &job.local_execution {
                account.poison();
                return Err(AdapterFailure::new("localExecutionInvalid", "account"));
            }
            return crate::query_engine::execute_query_job(
                self.adapter.as_ref(),
                declaration,
                self.query_settings,
                job,
                context,
            );
        }
        if let Some(local) = self
            .declarations
            .get(&job.operation_key)
            .and_then(|resolved| resolved.local.as_ref())
        {
            return crate::local_live_read::execute(self.adapter.as_ref(), local, job, context);
        }
        if let Some(account) = &job.local_execution {
            account.poison();
            return Err(AdapterFailure::new("localExecutionInvalid", "account"));
        }
        self.adapter.execute(job, context)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        if request.hdfs_session.is_some() {
            return Err(AdapterFailure::new("ownedNativeOutcomeRequired", "reader"));
        }
        self.declaration(&request.operation_key)?;
        self.adapter.project_retained(request)
    }

    fn release_hdfs_session(
        &self,
        session_id: &str,
        original: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<(), prisena_format_worker_runtime::NativeHdfsSessionReleaseError> {
        self.adapter.release_hdfs_session(session_id, original)
    }

    fn release_session(&self, session_id: &str) {
        self.adapter.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.adapter.release_owner(owner);
    }

    fn revoke_connection_revision(&self, connection_revision: &str) -> Result<(), AdapterFailure> {
        self.adapter.revoke_connection_revision(connection_revision)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use prisena_plugin_sdk::catalog::AdapterContribution;

    use super::*;

    #[derive(Default)]
    struct CountingAdapter {
        released_sessions: AtomicUsize,
        released_owners: AtomicUsize,
        revocations: AtomicUsize,
        profile_requests: AtomicUsize,
        reader_profile_requests: AtomicUsize,
    }

    impl DefaultFormatAdapter for CountingAdapter {
        fn hdfs_open_resource_profile(
            &self,
            _operation_key: &str,
        ) -> Option<prisena_format_worker_runtime::HdfsOpenResourceProfile> {
            self.reader_profile_requests.fetch_add(1, Ordering::Relaxed);
            None
        }

        fn local_live_read_profile(
            &self,
            _operation_key: &str,
        ) -> Option<prisena_plugin_sdk::adapter::LocalLiveReadProfile> {
            self.profile_requests.fetch_add(1, Ordering::Relaxed);
            Some(profile())
        }

        fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
            panic!("the test assembles its declarations directly")
        }

        fn execute(
            &self,
            _job: AdapterJob,
            _context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            panic!("the test executes nothing")
        }

        fn release_session(&self, _session_id: &str) {
            self.released_sessions.fetch_add(1, Ordering::Relaxed);
        }

        fn release_owner(&self, _owner: &OwnerReference) {
            self.released_owners.fetch_add(1, Ordering::Relaxed);
        }

        fn revoke_connection_revision(&self, _revision: &str) -> Result<(), AdapterFailure> {
            self.revocations.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    fn profile() -> prisena_plugin_sdk::adapter::LocalLiveReadProfile {
        prisena_plugin_sdk::adapter::LocalLiveReadProfile {
            resources: prisena_format_worker_runtime::LocalExecutionResourceProfile::new(8, 1)
                .unwrap(),
            execution: prisena_plugin_sdk::adapter::LocalExecutionOptions {
                executor_threads: 1,
                target_partitions: 1,
                batch_size: 2,
                enforce_batch_size_in_joins: true,
            },
        }
    }
    fn declaration(key: &str) -> ResolvedDeclaration {
        ResolvedDeclaration {
            declaration: OperationDeclarationV1 {
                operation_key: key.into(),
                function_id: "first.preview".into(),
                class: OperationClassV1::LiveRead,
                max_request_bytes: 1024,
                max_response_bytes: 1024,
                cancellable: true,
                requires_execution_permit: false,
                required_authority: Vec::new(),
                local_file_read_lease: None,
                opened_target_kind: None,
                query: None,
            },
            local: None,
        }
    }

    struct OwnershipRoot {
        tracker: NativeHdfsBaseTracker,
        child: Option<Arc<OwnershipRoot>>,
        dropped: Arc<AtomicUsize>,
        order: usize,
    }
    impl NativeHdfsBaseRoot for OwnershipRoot {
        fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker {
            &self.tracker
        }
        fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker {
            &mut self.tracker
        }
        fn native_hdfs_components(
            &self,
            _census: &mut NativeHdfsBaseCensus,
        ) -> Result<(), HdfsExecutionError> {
            Ok(())
        }
    }
    impl Drop for OwnershipRoot {
        fn drop(&mut self) {
            assert_eq!(self.dropped.fetch_add(1, Ordering::AcqRel), self.order);
            drop(self.child.take());
        }
    }
    fn ownership_chain() -> (NativeWorkerRoots, Arc<AtomicUsize>, Arc<OwnershipRoot>) {
        let dropped = Arc::new(AtomicUsize::new(0));
        let admission = NativeHdfsBaseOwner::new_non_hdfs(OwnershipRoot {
            tracker: Default::default(),
            child: None,
            dropped: dropped.clone(),
            order: 2,
        })
        .unwrap();
        let native = NativeHdfsBaseOwner::new_non_hdfs(OwnershipRoot {
            tracker: Default::default(),
            child: Some(admission.alias()),
            dropped: dropped.clone(),
            order: 1,
        })
        .unwrap();
        let outer = NativeHdfsBaseOwner::new_non_hdfs(OwnershipRoot {
            tracker: Default::default(),
            child: Some(native.alias()),
            dropped: dropped.clone(),
            order: 0,
        })
        .unwrap();
        let live = outer.alias();
        (
            NativeWorkerRoots {
                outer: outer.into_retirement(),
                native: native.into_retirement(),
                admission: admission.into_retirement(),
            },
            dropped,
            live,
        )
    }
    #[test]
    fn actual_factory_roots_retire_outer_native_admission_only_after_last_runtime_alias() {
        let (roots, dropped, runtime_alias) = ownership_chain();
        assert_eq!(dropped.load(Ordering::Acquire), 0);
        drop(runtime_alias);
        roots.retire_joined().unwrap();
        assert_eq!(dropped.load(Ordering::Acquire), 3);
    }
    #[test]
    fn unresolved_factory_alias_preserves_all_later_root_owners() {
        let (roots, dropped, runtime_alias) = ownership_chain();
        assert_eq!(roots.retire_joined(), Err(HdfsExecutionError::Authority));
        assert_eq!(dropped.load(Ordering::Acquire), 0);
        drop(runtime_alias);
        // The process-level fallback owns all unresolved roots; dropping an
        // unrelated alias cannot manufacture successful joined retirement.
        assert_eq!(dropped.load(Ordering::Acquire), 0);
    }

    #[test]
    fn the_one_adapter_serves_its_declared_operations_and_every_release() {
        let counting = Arc::new(CountingAdapter::default());
        let assembled = AssembledAdapter {
            adapter: counting.clone(),
            declarations: BTreeMap::from([(
                "first.preview.v1".to_owned(),
                declaration("first.preview.v1"),
            )]),
            query_settings: &[],
            query_resources: Arc::new(QueryMemoryLedger::default()),
            native_tracker: NativeHdfsBaseTracker::default(),
            hdfs_admission: None,
        };
        assert!(assembled.declaration("first.preview.v1").is_ok());
        assert_eq!(
            assembled.declaration("second.preview.v1").unwrap_err().code,
            "unknownOperation"
        );

        assembled.release_session("session-1");
        assembled.release_owner(&OwnerReference::default());
        assembled.revoke_connection_revision("revision-1").unwrap();
        assert_eq!(counting.released_sessions.load(Ordering::Relaxed), 1);
        assert_eq!(counting.released_owners.load(Ordering::Relaxed), 1);
        assert_eq!(counting.revocations.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn compiled_reader_profile_hook_needs_a_selected_declared_reader_open() {
        let counting = Arc::new(CountingAdapter::default());
        let mut plain = declaration("first.open.v1");
        plain.declaration.class = OperationClassV1::Open;
        let mut reader = declaration("reader.open.v1");
        reader.declaration.class = OperationClassV1::Open;
        reader.declaration.required_authority =
            vec![prisena_format_plugin_contract::OperationAuthorityKindV1::ReaderRangeRead];
        let mut later = declaration("later.preview.v1");
        later.declaration.required_authority = reader.declaration.required_authority.clone();
        let assembled = AssembledAdapter {
            adapter: counting.clone(),
            declarations: BTreeMap::from([
                ("first.open.v1".into(), plain),
                ("reader.open.v1".into(), reader),
                ("later.preview.v1".into(), later),
            ]),
            query_settings: &[],
            query_resources: Arc::new(QueryMemoryLedger::default()),
            native_tracker: NativeHdfsBaseTracker::default(),
            hdfs_admission: None,
        };
        for key in ["unselected.open.v1", "first.open.v1", "later.preview.v1"] {
            assert_eq!(assembled.hdfs_open_resource_profile(key), None);
            assert_eq!(counting.reader_profile_requests.load(Ordering::Relaxed), 0);
        }
        // A declaration reaches the concrete hook but cannot manufacture Some.
        assert_eq!(assembled.hdfs_open_resource_profile("reader.open.v1"), None);
        assert_eq!(counting.reader_profile_requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn compiled_local_profiles_forward_only_for_selected_declared_operations() {
        let counting = Arc::new(CountingAdapter::default());
        let assembled = AssembledAdapter {
            adapter: counting.clone(),
            declarations: BTreeMap::from([(
                "first.preview.v1".into(),
                declaration("first.preview.v1"),
            )]),
            query_settings: &[],
            query_resources: Arc::new(QueryMemoryLedger::default()),
            native_tracker: NativeHdfsBaseTracker::default(),
            hdfs_admission: None,
        };
        assert_eq!(
            assembled.local_live_read_profile("unselected.preview.v1"),
            None
        );
        assert_eq!(counting.profile_requests.load(Ordering::Relaxed), 0);
        assert_eq!(assembled.local_live_read_profile("first.preview.v1"), None);
        assert_eq!(counting.profile_requests.load(Ordering::Relaxed), 0);
        let mut declaration = declaration("first.preview.v1");
        declaration.local =
            Some(crate::local_live_read::PreparedLocalProfile::resolve(profile()).unwrap());
        let assembled = AssembledAdapter {
            adapter: counting.clone(),
            declarations: BTreeMap::from([("first.preview.v1".into(), declaration)]),
            query_settings: &[],
            query_resources: Arc::new(QueryMemoryLedger::default()),
            native_tracker: NativeHdfsBaseTracker::default(),
            hdfs_admission: None,
        };
        for _ in 0..2 {
            assert_eq!(
                assembled.local_live_read_profile("first.preview.v1"),
                Some(profile().resources)
            );
        }
        assert_eq!(counting.profile_requests.load(Ordering::Relaxed), 0);
    }
}
