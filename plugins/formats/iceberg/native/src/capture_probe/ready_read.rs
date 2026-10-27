//! Explicit submitted-Job reader/binding probes. The normal factory never
//! installs them. Test callbacks are owned before Open and never enter Session.
use super::*;
use prisena_format_plugin_contract::{OperationClassV1, PlatformIdentity};
use prisena_plugin_sdk::adapter::{
    LocalLiveReadContext, LocalLiveReadProfile, QueryTable, QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::plugin::{DeclaredFunction, PluginManifest};
use prisena_plugin_sdk::plugin_support::declared_contribution;

pub const READ: &str = "iceberg.funded-read-probe.v1";
pub const QUERY: &str = "iceberg.funded-query-probe";
const EXTRA: [DeclaredFunction; 2] = [
    DeclaredFunction {
        id: "iceberg.funded-read-probe",
        class: OperationClassV1::LiveRead,
    },
    DeclaredFunction {
        id: QUERY,
        class: OperationClassV1::EngineExecution,
    },
];
const ALL: [DeclaredFunction; crate::declaration::MANIFEST.functions.len() + 2] = {
    let mut functions = [EXTRA[0]; crate::declaration::MANIFEST.functions.len() + 2];
    let mut index = 0;
    while index < crate::declaration::MANIFEST.functions.len() {
        functions[index] = crate::declaration::MANIFEST.functions[index];
        index += 1;
    }
    functions[index + 1] = EXTRA[1];
    functions
};
pub const MANIFEST: PluginManifest = PluginManifest {
    functions: &ALL,
    ..crate::declaration::MANIFEST
};
pub type ReadCallback = Arc<
    dyn for<'a> Fn(
            AdapterJob,
            JobExecutionContext,
            LocalLiveReadContext<'a>,
            Arc<CoveredSession<RetainedSnapshot>>,
        ) -> Result<AdapterResult, AdapterFailure>
        + Send
        + Sync,
>;
pub type QueryCallback = Arc<
    dyn for<'a> Fn(
            &SessionStore<CoveredSession<RetainedSnapshot>>,
            &str,
            QueryTableRequest<'a>,
        ) -> Result<QueryTable, AdapterFailure>
        + Send
        + Sync,
>;
pub fn create_ready_probe(
    admission: Arc<SessionAdmission>,
    probe: Arc<CaptureProbe>,
    profile: LocalLiveReadProfile,
    read: ReadCallback,
    query: QueryCallback,
) -> Arc<dyn DefaultFormatAdapter> {
    Arc::new(ReadyProbe {
        inner: IcebergPlugin(CaptureAdapter {
            sessions: SessionStore::new(admission),
            probe,
            rows: true,
        }),
        profile,
        read,
        query,
    })
}
struct ReadyProbe {
    inner: IcebergPlugin<CaptureAdapter>,
    profile: LocalLiveReadProfile,
    read: ReadCallback,
    query: QueryCallback,
}
impl DefaultFormatAdapter for ReadyProbe {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        let mut contribution = self.inner.contribution(platform);
        let extras = declared_contribution(&PluginManifest {
            functions: &EXTRA,
            ..crate::declaration::MANIFEST
        });
        contribution.functions.extend(extras.functions);
        contribution.operations.extend(extras.operations);
        // The ordinary Query already declares these same format-wide profiles.
        assert_eq!(contribution.profiles, extras.profiles);
        contribution
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        (operation == READ).then_some(self.profile)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != READ {
            return Err(refused());
        }
        let id = job.session_id.as_deref().ok_or_else(refused)?;
        let held = self
            .inner
            .0
            .sessions
            .owned(id, job.owner.window_id.as_deref(), "ready-read")?;
        context.authorize_read_attempt()?;
        let current = job.source.as_ref().ok_or_else(refused)?;
        held.source().bind_current_source(current)?;
        let receiver_context = context.clone();
        let result = (self.read)(job, context, actual, held)?;
        fixture_payload(&receiver_context, result)
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        (self.query)(&self.inner.0.sessions, id, request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}

// Test-support only: migrate the known fixture reply while its original bytes
// remain owned. This deliberate copy is not the production direct encoder and
// grants no native allocation/source/row qualification.
fn fixture_payload(
    context: &JobExecutionContext,
    mut result: AdapterResult,
) -> Result<AdapterResult, AdapterFailure> {
    use prisena_format_worker_runtime::PayloadMemoryError;
    let failure = |error| match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        _ => AdapterFailure::new("fixtureResultMemory", "fixture"),
    };
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| failure(PayloadMemoryError::Foreign))?;
    let size = result.private_result.len();
    let quote = receiver.encoded_bytes_quote(size).map_err(failure)?;
    let permit = receiver.reserve(quote).map_err(failure)?;
    let mut writer = receiver
        .writer(context, permit, size)
        .map_err(|e| failure(e.error()))?;
    std::io::Write::write_all(&mut writer, result.private_result.as_slice())
        .map_err(|_| AdapterFailure::new("fixtureResultWrite", "fixture"))?;
    let payload = writer.mint(context).map_err(|e| failure(e.error()))?;
    result.private_result = payload;
    Ok(result)
}
