//! Rust-only observations over the generated ordinary factory/declaration.
//! No alternate manifest/profile/source/runtime/account is selected.
use super::{PaimonAdapter, PrivatePkTestEvent, declaration};
use datafusion::execution::{TaskContext, memory_pool::MemoryPool};
use prisena_format_worker_runtime::LocalExecutionHandle;
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::sync::{Arc, Weak};

/// Only the actual callback supplies these observations. Weak engine values
/// and the non-owning account handle grant no Task/source/account/issuer.
pub struct PrivatePreviewObservation {
    pub account: LocalExecutionHandle,
    pub task: Weak<TaskContext>,
    pub pool: Weak<dyn MemoryPool>,
}

/// Caller-paid Rust observers only. Construction, manifest, compiled profile,
/// Open and execution are the ordinary generated Paimon path.
pub fn create_with_preview_observer_for_tests(
    admission: Arc<SessionAdmission>,
    entered: Option<Arc<dyn Fn(PrivatePreviewObservation) + Send + Sync>>,
    after_file_eof: Option<Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>>,
) -> Arc<dyn DefaultFormatAdapter> {
    let mut ordinary = PaimonAdapter::new(admission);
    ordinary.private_pk_after_file_eof = after_file_eof;
    ordinary.private_preview_entered = entered;
    Arc::new(declaration::PaimonPlugin(ordinary))
}
