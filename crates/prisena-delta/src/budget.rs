use crate::DeltaError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaLimit {
    LogEntries,
    NameBytes,
    Commits,
    CommitBytes,
    SourceBytes,
    ActionBytes,
    Actions,
    JsonNodes,
    JsonStrings,
    JsonWork,
    SchemaBytes,
    SchemaNodes,
    SchemaDepth,
    References,
    PathBytes,
    PathDepth,
    StatsBytes,
    RetainedBytes,
    WorkingBytes,
}

#[derive(Clone, Debug)]
pub struct DeltaOpenBudget {
    pub max_log_entries: usize,
    pub max_name_bytes: usize,
    pub max_commits: usize,
    pub max_commit_bytes: usize,
    pub max_source_bytes: u64,
    pub max_action_bytes: usize,
    pub max_actions: usize,
    pub max_json_nodes: usize,
    pub max_json_depth: usize,
    pub max_total_string_bytes: usize,
    pub max_json_work: usize,
    pub max_schema_bytes: usize,
    pub max_schema_nodes: usize,
    pub max_schema_depth: usize,
    pub max_references: usize,
    pub max_path_bytes: usize,
    pub max_path_depth: usize,
    pub max_stats_bytes: usize,
    pub max_retained_bytes: u64,
    pub max_working_bytes: u64,
}
impl Default for DeltaOpenBudget {
    fn default() -> Self {
        Self {
            max_log_entries: 1024,
            max_name_bytes: 255,
            max_commits: 64,
            max_commit_bytes: 1024 * 1024,
            max_source_bytes: 8 * 1024 * 1024,
            max_action_bytes: 64 * 1024,
            max_actions: 16_384,
            max_json_nodes: 262_144,
            max_json_depth: 32,
            max_total_string_bytes: 8 * 1024 * 1024,
            max_json_work: 64 * 1024 * 1024,
            max_schema_bytes: 32 * 1024,
            max_schema_nodes: 512,
            max_schema_depth: 16,
            max_references: 256,
            max_path_bytes: 4096,
            max_path_depth: 32,
            max_stats_bytes: 32 * 1024,
            max_retained_bytes: 64 * 1024 * 1024,
            max_working_bytes: 64 * 1024 * 1024,
        }
    }
}
impl DeltaOpenBudget {
    pub(crate) fn validate<E>(&self) -> Result<(), DeltaError<E>> {
        let d = Self::default();
        macro_rules! bounded { ($($field:ident),+ $(,)?) => { $(if self.$field > d.$field { return Err(DeltaError::InvalidBudget); })+ }; }
        bounded!(
            max_log_entries,
            max_name_bytes,
            max_commits,
            max_commit_bytes,
            max_source_bytes,
            max_action_bytes,
            max_actions,
            max_json_nodes,
            max_json_depth,
            max_total_string_bytes,
            max_json_work,
            max_schema_bytes,
            max_schema_nodes,
            max_schema_depth,
            max_references,
            max_path_bytes,
            max_path_depth,
            max_stats_bytes,
            max_retained_bytes,
            max_working_bytes
        );
        Ok(())
    }
}

pub(crate) fn limit<E>(
    axis: DeltaLimit,
    attempted: usize,
    maximum: usize,
) -> Result<(), DeltaError<E>> {
    limit64(axis, attempted as u64, maximum as u64)
}
pub(crate) fn limit64<E>(
    axis: DeltaLimit,
    attempted: u64,
    maximum: u64,
) -> Result<(), DeltaError<E>> {
    if attempted > maximum {
        Err(DeltaError::Limit {
            axis,
            limit: maximum,
            attempted,
        })
    } else {
        Ok(())
    }
}

pub(crate) struct Meter<'a> {
    pub budget: &'a DeltaOpenBudget,
    pub source: u64,
    pub retained: u64,
    pub peak_working: u64,
    pub actions: usize,
    pub nodes: usize,
    pub strings: usize,
    pub work: usize,
    pub references: usize,
}
impl<'a> Meter<'a> {
    pub fn new(budget: &'a DeltaOpenBudget) -> Self {
        Self {
            budget,
            source: 0,
            retained: 0,
            peak_working: 0,
            actions: 0,
            nodes: 0,
            strings: 0,
            work: 0,
            references: 0,
        }
    }
    pub fn retain<E>(&mut self, n: u64) -> Result<(), DeltaError<E>> {
        let next = self.retained.checked_add(n).ok_or(DeltaError::Allocation)?;
        limit64(
            DeltaLimit::RetainedBytes,
            next,
            self.budget.max_retained_bytes,
        )?;
        limit64(
            DeltaLimit::WorkingBytes,
            next,
            self.budget.max_working_bytes,
        )?;
        self.retained = next;
        self.peak_working = self.peak_working.max(next);
        Ok(())
    }
    pub fn working<E>(&mut self, n: u64) -> Result<(), DeltaError<E>> {
        let next = self.retained.checked_add(n).ok_or(DeltaError::Allocation)?;
        limit64(
            DeltaLimit::WorkingBytes,
            next,
            self.budget.max_working_bytes,
        )?;
        self.peak_working = self.peak_working.max(next);
        Ok(())
    }
    pub fn source<E>(&mut self, n: usize) -> Result<(), DeltaError<E>> {
        let next = self
            .source
            .checked_add(n as u64)
            .ok_or(DeltaError::Allocation)?;
        limit64(DeltaLimit::SourceBytes, next, self.budget.max_source_bytes)?;
        self.source = next;
        self.retain(n as u64 + 64)
    }
    pub fn action<E>(&mut self) -> Result<(), DeltaError<E>> {
        self.actions = self.actions.checked_add(1).ok_or(DeltaError::Allocation)?;
        limit(DeltaLimit::Actions, self.actions, self.budget.max_actions)
    }
}
