//! Explicit unit-harness contribution: an actual Delta Session/Job/source join.
//! The generated plugin declaration and every production profile stay unchanged.
use super::{DeltaAdapter, HeldFixtureOpen, declaration, row_source};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationClassV1, PlatformIdentity};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::plugin::{DeclaredFunction, PluginManifest};
use prisena_plugin_sdk::plugin_support::declared_contribution;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const OPERATION: &str = "delta.funded-input-probe.v1";
const FUNCTIONS: &[DeclaredFunction] = &[DeclaredFunction {
    id: "delta.funded-input-probe",
    class: OperationClassV1::LiveRead,
}];
// This test-only manifest is complete: retain_compiled and normal catalog
// validation still run against every ordinary function plus this real LiveRead.
const ALL_FUNCTIONS: [DeclaredFunction; declaration::MANIFEST.functions.len() + 1] = {
    let mut functions = [FUNCTIONS[0]; declaration::MANIFEST.functions.len() + 1];
    let mut index = 0;
    while index < declaration::MANIFEST.functions.len() {
        functions[index] = declaration::MANIFEST.functions[index];
        index += 1;
    }
    functions
};
pub const MANIFEST: PluginManifest = PluginManifest {
    functions: &ALL_FUNCTIONS,
    ..declaration::MANIFEST
};
pub type SameSessionInputProbe = Arc<
    dyn for<'a> Fn(
            AdapterJob,
            JobExecutionContext,
            LocalLiveReadContext<'a>,
            HeldFixtureOpen,
        ) -> Result<AdapterResult, AdapterFailure>
        + Send
        + Sync,
>;

/// Add exactly one synthetic LiveRead for actual Job/source tests. Ordinary
/// generated factories never call this constructor. The caller owns this
/// setup/profile; it is neither a numeric production budget nor a new grant.
pub fn create(
    admission: Arc<SessionAdmission>,
    expected_root: &Path,
    profile: LocalLiveReadProfile,
    callback: SameSessionInputProbe,
) -> Arc<dyn DefaultFormatAdapter> {
    let mut adapter = DeltaAdapter::new(admission);
    adapter.row_source_policy = row_source::RowSourcePolicy::STRICT_CANDIDATE;
    Arc::new(SameSessionProbe {
        inner: declaration::DeltaPlugin(adapter),
        expected_root: Arc::new(expected_root.to_owned()),
        profile,
        callback,
    })
}
struct SameSessionProbe {
    inner: declaration::DeltaPlugin<DeltaAdapter>,
    expected_root: Arc<PathBuf>,
    profile: LocalLiveReadProfile,
    callback: SameSessionInputProbe,
}
impl DefaultFormatAdapter for SameSessionProbe {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        let mut current = self.inner.contribution(platform);
        let manifest = PluginManifest {
            functions: FUNCTIONS,
            ..declaration::MANIFEST
        };
        let probe = declared_contribution(&manifest);
        assert!(probe.profiles.is_empty());
        current.functions.extend(probe.functions);
        current.operations.extend(probe.operations);
        current
    }
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        if operation == OPERATION {
            Some(self.profile)
        } else {
            self.inner.local_live_read_profile(operation)
        }
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key != OPERATION {
            return Err(AdapterFailure::new("unsupported", "same-session-probe"));
        }
        let id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "same-session-probe"))?;
        let session = self.inner.0.sessions.owned(
            id,
            job.owner.window_id.as_deref(),
            "same-session-probe",
        )?;
        let authority = job
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "same-session-probe"))?;
        if authority.is_remote()
            || authority.source_reference() != session.source_reference.as_str()
        {
            return Err(AdapterFailure::new(
                "sessionSourceMismatch",
                "same-session-probe",
            ));
        }
        if authority.local_table_root_path() != Some(self.expected_root.as_path()) {
            return Err(AdapterFailure::new(
                "sourceRootMismatch",
                "same-session-probe",
            ));
        }
        if !matches!(&session.row_sources, row_source::RowSources::Bound(_)) {
            return Err(AdapterFailure::new(
                "fixtureNoStrictClosure",
                "same-session-probe",
            ));
        }
        context.authorize_read_attempt()?;
        (self.callback)(
            job,
            context,
            actual,
            HeldFixtureOpen {
                session,
                root: Some(self.expected_root.clone()),
            },
        )
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}
