//! Query-only resource cohort and weighted scheduling state.

use prisena_format_plugin_contract::{
    QueryResourceSnapshotV1, WorkerJobSettingsV1, worker_policy_revision_v1,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct QueryLimits {
    pub memory_mib: Option<u64>,
    pub execution_units: Option<u64>,
}

impl From<WorkerJobSettingsV1> for QueryLimits {
    fn from(settings: WorkerJobSettingsV1) -> Self {
        Self {
            memory_mib: settings.query_memory_mib,
            execution_units: settings.query_execution_units,
        }
    }
}

pub(super) struct ProtectedHead {
    pub job_id: String,
    pub bypass_remaining: usize,
}

#[derive(Default)]
pub(super) struct QueryResourceState {
    pub effective: QueryLimits,
    pub effective_revision: u64,
    pub cohort: u64,
    pub units_in_use: u64,
    pub protected: Option<ProtectedHead>,
}

impl QueryResourceState {
    pub fn fits(&self, weight: u64) -> bool {
        self.units_in_use.checked_add(weight).is_some_and(|total| {
            self.effective
                .execution_units
                .is_none_or(|limit| total <= limit)
        })
    }

    pub fn snapshot(&self, weight: u64) -> QueryResourceSnapshotV1 {
        QueryResourceSnapshotV1 {
            cohort_id: format!("query-cohort-{}", self.cohort),
            policy_revision: worker_policy_revision_v1(self.effective_revision),
            query_memory_mib: self.effective.memory_mib,
            query_execution_units: self.effective.execution_units,
            execution_weight: weight,
        }
    }
}
