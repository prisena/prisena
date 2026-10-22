use crate::DeltaError;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaLimit {
    LogEntries,
    NameBytes,
    Commits,
    CommitBytes,
    CheckpointBytes,
    CheckpointParts,
    Sidecars,
    MetadataMembers,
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
    pub max_checkpoint_bytes: usize,
    pub max_checkpoint_parts: usize,
    pub max_sidecars: usize,
    pub max_metadata_members: usize,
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
            max_checkpoint_bytes: 1024 * 1024,
            max_checkpoint_parts: 32,
            max_sidecars: 32,
            max_metadata_members: 128,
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
            max_checkpoint_bytes,
            max_checkpoint_parts,
            max_sidecars,
            max_metadata_members,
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

/// One inspection's cumulative semantic ownership and live temporary scopes.
/// The ledger lives on its caller's stack, outside Meter and physical controls,
/// so a temporary permit never borrows the mutable parser that requested it.
#[derive(Debug)]
pub(crate) struct WorkingLedger {
    retained_limit: u64,
    working_limit: u64,
    retained: Cell<u64>,
    temporary: Cell<u64>,
    peak: Cell<u64>,
}
impl WorkingLedger {
    pub fn new(budget: &DeltaOpenBudget) -> Self {
        Self {
            retained_limit: budget.max_retained_bytes,
            working_limit: budget.max_working_bytes,
            retained: Cell::new(0),
            temporary: Cell::new(0),
            peak: Cell::new(0),
        }
    }
    fn retain<E>(&self, bytes: u64) -> Result<(), DeltaError<E>> {
        let retained = self
            .retained
            .get()
            .checked_add(bytes)
            .ok_or(DeltaError::Allocation)?;
        limit64(DeltaLimit::RetainedBytes, retained, self.retained_limit)?;
        let working = retained
            .checked_add(self.temporary.get())
            .ok_or(DeltaError::Allocation)?;
        limit64(DeltaLimit::WorkingBytes, working, self.working_limit)?;
        self.retained.set(retained);
        self.peak.set(self.peak.get().max(working));
        Ok(())
    }
    fn reserve<E>(&self, bytes: u64) -> Result<WorkingPermit<'_>, DeltaError<E>> {
        let temporary = self
            .temporary
            .get()
            .checked_add(bytes)
            .ok_or(DeltaError::Allocation)?;
        let working = self
            .retained
            .get()
            .checked_add(temporary)
            .ok_or(DeltaError::Allocation)?;
        limit64(DeltaLimit::WorkingBytes, working, self.working_limit)?;
        self.temporary.set(temporary);
        self.peak.set(self.peak.get().max(working));
        Ok(WorkingPermit {
            ledger: self,
            bytes,
        })
    }
}

/// A live temporary allowance; dropping it releases only this scope's charge.
/// It is deliberately non-cloneable and retains no input, Job or parser state.
#[must_use = "keep the permit alive until its temporary owners have drained"]
#[derive(Debug)]
pub(crate) struct WorkingPermit<'a> {
    ledger: &'a WorkingLedger,
    bytes: u64,
}
impl Drop for WorkingPermit<'_> {
    fn drop(&mut self) {
        // Each successful reservation creates exactly one private permit.
        self.ledger
            .temporary
            .set(self.ledger.temporary.get() - self.bytes);
    }
}

pub(crate) struct Meter<'a> {
    pub budget: &'a DeltaOpenBudget,
    ledger: &'a WorkingLedger,
    pub source: u64,
    pub metadata_members: usize,
    pub actions: usize,
    pub nodes: usize,
    pub strings: usize,
    pub work: usize,
    pub references: usize,
}
impl<'a> Meter<'a> {
    pub fn new(budget: &'a DeltaOpenBudget, ledger: &'a WorkingLedger) -> Self {
        Self {
            budget,
            ledger,
            source: 0,
            metadata_members: 0,
            actions: 0,
            nodes: 0,
            strings: 0,
            work: 0,
            references: 0,
        }
    }
    pub fn retained(&self) -> u64 {
        self.ledger.retained.get()
    }
    pub fn peak_working(&self) -> u64 {
        self.ledger.peak.get()
    }
    pub fn temporary_bytes(&self) -> u64 {
        self.ledger.temporary.get()
    }
    pub fn retain<E>(&mut self, n: u64) -> Result<(), DeltaError<E>> {
        self.ledger.retain(n)
    }
    /// The returned lifetime belongs to the external ledger, not this Meter
    /// borrow. Semantic ownership can grow while a temporary permit is held.
    pub fn working<E>(&self, n: u64) -> Result<WorkingPermit<'a>, DeltaError<E>> {
        self.ledger.reserve(n)
    }
    /// Precharge one distinct captured metadata member before source allocation.
    /// Callers reject duplicate/aliased recipes before invoking this method.
    pub fn source<E>(&mut self, n: usize) -> Result<(), DeltaError<E>> {
        let members = self
            .metadata_members
            .checked_add(1)
            .ok_or(DeltaError::Allocation)?;
        limit(
            DeltaLimit::MetadataMembers,
            members,
            self.budget.max_metadata_members,
        )?;
        let next = self
            .source
            .checked_add(n as u64)
            .ok_or(DeltaError::Allocation)?;
        limit64(DeltaLimit::SourceBytes, next, self.budget.max_source_bytes)?;
        let allowance = (n as u64).checked_add(64).ok_or(DeltaError::Allocation)?;
        self.retain(allowance)?;
        self.source = next;
        self.metadata_members = members;
        Ok(())
    }
    pub fn action<E>(&mut self) -> Result<(), DeltaError<E>> {
        self.actions = self.actions.checked_add(1).ok_or(DeltaError::Allocation)?;
        limit(DeltaLimit::Actions, self.actions, self.budget.max_actions)
    }
}

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
