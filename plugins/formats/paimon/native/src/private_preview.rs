//! Rust-only actual-Job fixture entry. Production create/MANIFEST stay unchanged.
//! There is one ordinary Paimon adapter/classifier/source path. Caller-owned
//! observations and this wrapper are test scaffolding, not native P/W prices.
use std::sync::{Arc, Weak};

use datafusion::execution::{TaskContext, memory_pool::MemoryPool};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationClassV1, PlatformIdentity};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryBinding, QueryTable,
    QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::plugin::{DeclaredFunction, PluginManifest};
use prisena_plugin_sdk::plugin_support::declared_contribution;
use prisena_plugin_sdk::session_admission::SessionAdmission;

use super::{PaimonAdapter, PrivatePkTestEvent, append_preview, declaration};

/// Original four functions plus one private, ordinary LiveRead declaration.
/// Not generated/shipping registration and never selected by a WebView flag.
pub const PRIVATE_PREVIEW_MANIFEST: PluginManifest = PluginManifest {
    functions: &[
        DeclaredFunction {
            id: "paimon.open",
            class: OperationClassV1::Open,
        },
        DeclaredFunction {
            id: "paimon.page",
            class: OperationClassV1::RetainedProjection,
        },
        DeclaredFunction {
            id: "paimon.query",
            class: OperationClassV1::EngineExecution,
        },
        DeclaredFunction {
            id: "paimon.recognize",
            class: OperationClassV1::Control,
        },
        DeclaredFunction {
            id: "paimon.preview",
            class: OperationClassV1::LiveRead,
        },
    ],
    ..declaration::MANIFEST
};

/// Only the actual callback can supply these observations. Weak engine values
/// and the non-owning account handle cannot mint a Task, source, account or issuer.
pub struct PrivatePreviewObservation {
    pub account: LocalExecutionHandle,
    pub task: Weak<TaskContext>,
    pub pool: Weak<dyn MemoryPool>,
}

type Entered = Arc<dyn Fn(PrivatePreviewObservation) + Send + Sync>;

struct PrivatePreview {
    ordinary: declaration::PaimonPlugin<PaimonAdapter>,
    profile: LocalLiveReadProfile,
    entered: Option<Entered>,
}

/// An explicit Rust test caller supplies a finite typed profile. The tests use
/// 1GiB/active1 and one thread/partition with batch256; none is a production M/K
/// choice. No source/reader factory, alternate capture or runtime is introduced.
pub fn create_private_preview_for_tests(
    admission: Arc<SessionAdmission>,
    profile: LocalLiveReadProfile,
    entered: Option<Arc<dyn Fn(PrivatePreviewObservation) + Send + Sync>>,
    after_file_eof: Option<Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>>,
) -> Arc<dyn DefaultFormatAdapter> {
    let mut ordinary = PaimonAdapter::new(admission);
    ordinary.private_pk_after_file_eof = after_file_eof;
    Arc::new(PrivatePreview {
        ordinary: declaration::PaimonPlugin(ordinary),
        profile,
        entered,
    })
}
impl DefaultFormatAdapter for PrivatePreview {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        declared_contribution(&PRIVATE_PREVIEW_MANIFEST)
    }
    fn local_live_read_profile(&self, operation_key: &str) -> Option<LocalLiveReadProfile> {
        if operation_key == "paimon.preview.v1" {
            Some(self.profile)
        } else {
            self.ordinary.local_live_read_profile(operation_key)
        }
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != "paimon.preview.v1" {
            return self.ordinary.execute_local_live_read(job, context, actual);
        }
        if let Some(observe) = &self.entered {
            let account = job
                .local_execution
                .as_ref()
                .ok_or_else(|| AdapterFailure::new("localExecutionInvalid", "paimon-preview"))?;
            observe(PrivatePreviewObservation {
                account: account.clone(),
                task: Arc::downgrade(actual.task_context),
                pool: Arc::downgrade(actual.task_context.memory_pool()),
            });
        }
        append_preview::execute_private(
            &self.ordinary.0,
            job,
            context,
            actual,
            self.profile.resources,
        )
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.ordinary.execute(job, context)
    }
    fn table_provider(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.ordinary.table_provider(session, request)
    }
    fn query_binding(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        self.ordinary.query_binding(session, request)
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.ordinary.project_retained(request)
    }
    fn release_session(&self, session: &str) {
        self.ordinary.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.ordinary.release_owner(owner);
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.ordinary.revoke_connection_revision(revision)
    }
}
