//! One state reducer: an unordered checkpoint base followed by ordered commits.
use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

use crate::actions::DeltaAction;
use crate::budget::{DeltaLimit, Meter, limit};
use crate::json::invalid;
use crate::*;

pub(crate) struct InspectionParts {
    pub version: u64,
    pub latest: u64,
    pub requested: Option<u64>,
    pub recipe: DeltaReplayRecipe,
    pub history: Vec<DeltaCommit>,
    pub captured_logs: Vec<DeltaCapturedLog>,
    pub last_checkpoint: Option<DeltaCheckpointHint>,
    pub checkpoint_versions: Vec<u64>,
    pub coverage: DeltaCoverage,
}
pub(crate) struct Reducer {
    active: BTreeMap<DeltaFileIdentity, DeltaFile>,
    tombstones: BTreeMap<DeltaFileIdentity, DeltaTombstone>,
    transactions: BTreeMap<String, DeltaTransaction>,
    domains: BTreeMap<String, DeltaDomainMetadata>,
    references: BTreeMap<String, Vec<DeltaReference>>,
    metadata: Option<DeltaMetadata>,
    protocol: Option<DeltaProtocol>,
    json_version: Option<u64>,
    json_files: BTreeSet<DeltaFileIdentity>,
    base_started: bool,
    base_finished: bool,
    has_dv: bool,
    has_cdf: bool,
    cdf_state: DeltaCdfEnablement,
    failed: bool,
}
fn node<K, V>() -> u64 {
    (11 * (size_of::<K>() + size_of::<V>()) + 12 * size_of::<usize>() + 128) as u64
}
fn identity_allowance(id: &DeltaFileIdentity) -> u64 {
    (id.path.len() * 2
        + id.deletion_vector
            .as_ref()
            .map_or(0, |d| d.path_or_inline.len() * 2)
        + 128) as u64
}
impl Reducer {
    pub(crate) fn cdf_enabled(&self) -> DeltaCdfEnablement {
        self.cdf_state
    }
    pub(crate) fn new() -> Self {
        Self {
            active: BTreeMap::new(),
            tombstones: BTreeMap::new(),
            transactions: BTreeMap::new(),
            domains: BTreeMap::new(),
            references: BTreeMap::new(),
            metadata: None,
            protocol: None,
            json_version: None,
            json_files: BTreeSet::new(),
            base_started: false,
            base_finished: false,
            has_dv: false,
            has_cdf: false,
            cdf_state: DeltaCdfEnablement::Unknown,
            failed: false,
        }
    }
    fn reference<E>(
        &mut self,
        raw: &str,
        relative: &str,
        kind: DeltaReferenceKind,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if let Some(existing) = self.references.get(relative) {
            if existing.iter().any(|r| r.raw_path != raw) {
                return Err(DeltaError::AmbiguousPath);
            }
            if existing.iter().any(|r| r.kind == kind) {
                return Ok(());
            }
        }
        let count = meter
            .references
            .checked_add(1)
            .ok_or(DeltaError::Allocation)?;
        limit(DeltaLimit::References, count, meter.budget.max_references)?;
        let bytes = (raw.len() as u64)
            .checked_add(relative.len() as u64)
            .and_then(|n| n.checked_mul(4))
            .and_then(|n| n.checked_add(node::<String, Vec<DeltaReference>>() + 256))
            .ok_or(DeltaError::Allocation)?;
        meter.retain(bytes)?;
        let entries = self.references.entry(relative.to_owned()).or_default();
        entries
            .try_reserve_exact(1)
            .map_err(|_| DeltaError::Allocation)?;
        entries.push(DeltaReference {
            raw_path: raw.to_owned(),
            relative_path: relative.to_owned(),
            kind,
        });
        meter.references = count;
        Ok(())
    }
    fn metadata<E>(
        &mut self,
        next: DeltaMetadata,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.metadata.as_ref().is_some_and(|m| m.id != next.id) {
            return Err(invalid(
                "metadata",
                "table ID changed within the selected history",
            ));
        }
        // Prepay the new inspection-only configuration lookup/comparisons.
        // Summing lengths reads no string bodies and bounds every visited key
        // and either Boolean comparison before the actual lookup. Cache the
        // result so commits without Metadata add no repeated string walk.
        let cdf_work = next
            .configuration
            .iter()
            .try_fold(32usize, |work, (key, value)| {
                work.checked_add(key.len())
                    .and_then(|n| n.checked_add(value.as_ref().map_or(0, String::len)))
                    .and_then(|n| n.checked_add(1))
                    .ok_or(DeltaError::Allocation)
            })?;
        let work = meter
            .work
            .checked_add(cdf_work)
            .ok_or(DeltaError::Allocation)?;
        limit(DeltaLimit::JsonWork, work, meter.budget.max_json_work)?;
        meter.work = work;
        self.cdf_state = DeltaCdfEnablement::from_configuration(&next.configuration);
        self.metadata = Some(next);
        Ok(())
    }
    fn file_reference<E>(
        &mut self,
        id: &DeltaFileIdentity,
        path: &str,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        self.reference(&id.path, path, DeltaReferenceKind::Data, meter)?;
        self.has_dv |= id.deletion_vector.is_some();
        Ok(())
    }
    #[cfg(any(feature = "checkpoints", test))]
    fn checkpoint_origin<E>(origin: &DeltaActionOrigin) -> Result<(), DeltaError<E>> {
        if matches!(origin, DeltaActionOrigin::Checkpoint { .. }) {
            Ok(())
        } else {
            Err(invalid("checkpoint", "JSON origin in checkpoint state"))
        }
    }
    fn transaction<E>(
        &mut self,
        value: DeltaTransaction,
        base: bool,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if value.app_id.is_empty() {
            return Err(invalid("txn", "empty application ID"));
        }
        if self
            .transactions
            .get(&value.app_id)
            .is_some_and(|previous| base || same_json_version(&previous.origin, &value.origin))
        {
            return Err(invalid(
                if base { "checkpoint" } else { "commit" },
                "duplicate transaction application ID",
            ));
        }
        meter.retain(node::<String, DeltaTransaction>() + value.app_id.len() as u64)?;
        self.transactions.insert(value.app_id.clone(), value);
        Ok(())
    }
    fn domain<E>(
        &mut self,
        value: DeltaDomainMetadata,
        base: bool,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if value.domain.is_empty() {
            return Err(invalid("domain metadata", "empty domain"));
        }
        if base && value.removed {
            return Err(invalid("checkpoint", "removed domain in base state"));
        }
        if self
            .domains
            .get(&value.domain)
            .is_some_and(|previous| base || same_json_version(&previous.origin, &value.origin))
        {
            return Err(invalid(
                if base { "checkpoint" } else { "commit" },
                "duplicate metadata domain",
            ));
        }
        meter.retain(node::<String, DeltaDomainMetadata>() + value.domain.len() as u64)?;
        self.domains.insert(value.domain.clone(), value);
        Ok(())
    }
    /// Caller meters exactly one source action/row before construction. Base
    /// rows never become DeltaCommit history or use their order to resolve files.
    #[cfg(any(feature = "checkpoints", test))]
    pub(crate) fn apply_checkpoint<E>(
        &mut self,
        action: DeltaAction,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.failed {
            return Err(invalid("replay", "previous action failed"));
        }
        let result = self.checkpoint_action(action, meter);
        self.failed |= result.is_err();
        result
    }
    #[cfg(any(feature = "checkpoints", test))]
    fn checkpoint_action<E>(
        &mut self,
        action: DeltaAction,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.base_finished || self.json_version.is_some() {
            return Err(invalid("checkpoint", "base state already closed"));
        }
        self.base_started = true;
        match action {
            DeltaAction::Add(file) => {
                Self::checkpoint_origin(&file.origin)?;
                if self.active.contains_key(&file.identity)
                    || self.tombstones.contains_key(&file.identity)
                {
                    return Err(invalid(
                        "checkpoint",
                        "duplicate or conflicting file identity",
                    ));
                }
                self.file_reference(&file.identity, &file.relative_path, meter)?;
                limit(
                    DeltaLimit::References,
                    self.active.len() + 1,
                    meter.budget.max_references,
                )?;
                meter.retain(
                    node::<DeltaFileIdentity, DeltaFile>() + identity_allowance(&file.identity),
                )?;
                self.active.insert(file.identity.clone(), file);
            }
            DeltaAction::Remove(file) => {
                Self::checkpoint_origin(&file.origin)?;
                if self.tombstones.contains_key(&file.identity)
                    || self.active.contains_key(&file.identity)
                {
                    return Err(invalid(
                        "checkpoint",
                        "duplicate or conflicting file identity",
                    ));
                }
                self.file_reference(&file.identity, &file.relative_path, meter)?;
                limit(
                    DeltaLimit::References,
                    self.tombstones.len() + 1,
                    meter.budget.max_references,
                )?;
                meter.retain(
                    node::<DeltaFileIdentity, DeltaTombstone>()
                        + identity_allowance(&file.identity),
                )?;
                self.tombstones.insert(file.identity.clone(), file);
            }
            DeltaAction::Metadata(next) => {
                if self.metadata.is_some() {
                    return Err(invalid("checkpoint", "multiple metadata actions"));
                }
                self.metadata(next, meter)?;
            }
            DeltaAction::Protocol(next) => {
                if self.protocol.is_some() {
                    return Err(invalid("checkpoint", "multiple protocol actions"));
                }
                self.protocol = Some(next);
            }
            DeltaAction::Txn(value) => {
                Self::checkpoint_origin(&value.origin)?;
                self.transaction(value, true, meter)?;
            }
            DeltaAction::Domain(value) => {
                Self::checkpoint_origin(&value.origin)?;
                self.domain(value, true, meter)?;
            }
            DeltaAction::CommitInfo { .. } | DeltaAction::Cdc(_) => {
                return Err(invalid(
                    "checkpoint",
                    "commit history action in checkpoint state",
                ));
            }
        }
        Ok(())
    }
    /// Validate complete snapshot state only at the boundary, so an ordered
    /// Add-new/Remove-old DV transition may temporarily contain two path keys.
    fn active_paths<I: DeltaInput>(
        &self,
        input: &mut I,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<I::Error>> {
        input.checkpoint().map_err(DeltaError::Input)?;
        let mut previous = None;
        for identity in self.active.keys() {
            input.checkpoint().map_err(DeltaError::Input)?;
            let work = identity
                .path
                .len()
                .checked_add(1)
                .ok_or(DeltaError::Allocation)?;
            meter.work = meter.work.checked_add(work).ok_or(DeltaError::Allocation)?;
            limit(DeltaLimit::JsonWork, meter.work, meter.budget.max_json_work)?;
            let path = identity.path.as_str();
            if previous == Some(path) {
                return Err(invalid("snapshot", "multiple active Adds share one path"));
            }
            previous = Some(path);
        }
        input.checkpoint().map_err(DeltaError::Input)
    }
    #[cfg(any(feature = "checkpoints", test))]
    pub(crate) fn finish_checkpoint<I: DeltaInput>(
        &mut self,
        input: &mut I,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<I::Error>> {
        if self.failed || !self.base_started || self.metadata.is_none() || self.protocol.is_none() {
            self.failed = true;
            return Err(invalid(
                "checkpoint",
                "complete metadata and protocol state required",
            ));
        }
        let result = self.active_paths(input, meter);
        self.failed |= result.is_err();
        result?;
        self.base_finished = true;
        Ok(())
    }
    /// Preserve the actual completed base before tail actions can replace it.
    /// The original meter prepays every clone String/Vec request first.
    #[cfg(any(feature = "checkpoints", test))]
    pub(crate) fn checkpoint_state<I: DeltaInput>(
        &self,
        input: &mut I,
        meter: &mut Meter<'_>,
    ) -> Result<DeltaCheckpointState, DeltaError<I::Error>> {
        input.checkpoint().map_err(DeltaError::Input)?;
        if self.failed || !self.base_finished {
            return Err(invalid("checkpoint", "base state is not complete"));
        }
        let protocol = self
            .protocol
            .as_ref()
            .ok_or_else(|| invalid("checkpoint", "base protocol missing"))?;
        let metadata = self
            .metadata
            .as_ref()
            .ok_or_else(|| invalid("checkpoint", "base metadata missing"))?;
        let bytes = crate::allowance::checkpoint_state_copy_allowance(protocol, metadata)
            .map_err(|_| DeltaError::Allocation)?;
        meter.retain(bytes)?;
        Ok(DeltaCheckpointState {
            protocol: protocol.clone(),
            metadata: DeltaMetadataChange {
                id: metadata.id.clone(),
                schema_string: metadata.schema.raw.clone(),
                partition_columns: metadata.partition_columns.clone(),
            },
            format_provider: metadata.format_provider.clone(),
            format_options: metadata.format_options.clone(),
            configuration: metadata.configuration.clone(),
        })
    }
    pub(crate) fn finish_json_commit<I: DeltaInput>(
        &mut self,
        input: &mut I,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<I::Error>> {
        if self.failed {
            return Err(invalid("replay", "previous action failed"));
        }
        let result = self.active_paths(input, meter);
        self.failed |= result.is_err();
        result
    }
    fn json_identity<E>(
        &mut self,
        id: &DeltaFileIdentity,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.json_files.contains(id) {
            return Err(invalid("commit", "multiple file actions have one identity"));
        }
        meter.retain(node::<DeltaFileIdentity, ()>() + identity_allowance(id))?;
        self.json_files.insert(id.clone());
        Ok(())
    }
    pub(crate) fn apply_json<E>(
        &mut self,
        action: DeltaAction,
        commit: &mut DeltaCommit,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.failed {
            return Err(invalid("replay", "previous action failed"));
        }
        let result = self.json_action(action, commit, meter);
        self.failed |= result.is_err();
        result
    }
    fn json_action<E>(
        &mut self,
        action: DeltaAction,
        commit: &mut DeltaCommit,
        meter: &mut Meter<'_>,
    ) -> Result<(), DeltaError<E>> {
        if self.base_started && !self.base_finished {
            return Err(invalid("checkpoint", "base state is not finalized"));
        }
        if self.json_version != Some(commit.version) {
            if self.json_version.is_some_and(|v| v >= commit.version) {
                return Err(invalid("history", "JSON versions are not increasing"));
            }
            self.json_files.clear();
            self.json_version = Some(commit.version);
        }
        let origin = match &action {
            DeltaAction::Add(v) => Some(&v.origin),
            DeltaAction::Remove(v) => Some(&v.origin),
            DeltaAction::Txn(v) => Some(&v.origin),
            DeltaAction::Domain(v) => Some(&v.origin),
            DeltaAction::Cdc(v) => Some(&v.origin),
            _ => None,
        };
        if origin.is_some_and(
            |o| !matches!(o,DeltaActionOrigin::Json{version,..} if *version==commit.version),
        ) {
            return Err(invalid(
                "history",
                "action origin does not match JSON version",
            ));
        }
        match action {
            DeltaAction::Add(file) => {
                self.json_identity(&file.identity, meter)?;
                self.file_reference(&file.identity, &file.relative_path, meter)?;
                if !self.active.contains_key(&file.identity) {
                    limit(
                        DeltaLimit::References,
                        self.active.len() + 1,
                        meter.budget.max_references,
                    )?;
                }
                meter.retain(
                    node::<DeltaFileIdentity, DeltaFile>() + identity_allowance(&file.identity),
                )?;
                self.tombstones.remove(&file.identity);
                self.active.insert(file.identity.clone(), file);
                commit.counts.add += 1;
            }
            DeltaAction::Remove(file) => {
                self.json_identity(&file.identity, meter)?;
                self.file_reference(&file.identity, &file.relative_path, meter)?;
                if !self.tombstones.contains_key(&file.identity) {
                    limit(
                        DeltaLimit::References,
                        self.tombstones.len() + 1,
                        meter.budget.max_references,
                    )?;
                }
                meter.retain(
                    node::<DeltaFileIdentity, DeltaTombstone>()
                        + identity_allowance(&file.identity),
                )?;
                self.active.remove(&file.identity);
                self.tombstones.insert(file.identity.clone(), file);
                commit.counts.remove += 1;
            }
            DeltaAction::Metadata(next) => {
                if commit.counts.metadata != 0 {
                    return Err(invalid("commit", "multiple metadata actions"));
                }
                meter.retain(
                    (next.id.len()
                        + next.schema.raw.len()
                        + next
                            .partition_columns
                            .iter()
                            .map(String::len)
                            .sum::<usize>()
                        + 256) as u64,
                )?;
                commit.metadata_change = Some(DeltaMetadataChange {
                    id: next.id.clone(),
                    schema_string: next.schema.raw.clone(),
                    partition_columns: next.partition_columns.clone(),
                });
                self.metadata(next, meter)?;
                commit.cdf_configuration_change = Some(self.cdf_state);
                commit.counts.metadata = 1;
            }
            DeltaAction::Protocol(next) => {
                if commit.counts.protocol != 0 {
                    return Err(invalid("commit", "multiple protocol actions"));
                }
                meter.retain(
                    (256 + next
                        .reader_features
                        .iter()
                        .chain(&next.writer_features)
                        .map(String::len)
                        .sum::<usize>()) as u64,
                )?;
                commit.protocol_change = Some(next.clone());
                self.protocol = Some(next);
                commit.counts.protocol = 1;
            }
            DeltaAction::CommitInfo {
                value,
                timestamp,
                operation,
            } => {
                if commit.counts.commit_info != 0 {
                    return Err(invalid("commit", "multiple commitInfo actions"));
                }
                commit.commit_info = Some(value);
                commit.timestamp = timestamp;
                commit.operation = operation;
                commit.counts.commit_info = 1;
            }
            DeltaAction::Txn(value) => {
                self.transaction(value, false, meter)?;
                commit.counts.txn += 1;
            }
            DeltaAction::Domain(value) => {
                self.domain(value, false, meter)?;
                commit.counts.domain_metadata += 1;
            }
            DeltaAction::Cdc(value) => {
                self.reference(
                    &value.raw_path,
                    &value.relative_path,
                    DeltaReferenceKind::ChangeData,
                    meter,
                )?;
                crate::action_history::reserve_next(&mut commit.change_data, meter)?;
                commit.change_data.push(value);
                self.has_cdf = true;
                commit.counts.cdc += 1;
            }
        }
        Ok(())
    }
    pub(crate) fn finish<I: DeltaInput>(
        self,
        input: &mut I,
        meter: &mut Meter<'_>,
        parts: InspectionParts,
    ) -> Result<DeltaInspection, DeltaError<I::Error>> {
        if self.failed {
            return Err(invalid("replay", "previous action failed"));
        }
        if self.base_started && !self.base_finished {
            return Err(invalid("checkpoint", "base state is not finalized"));
        }
        validate_recipe(&parts)?;
        let metadata = self
            .metadata
            .ok_or_else(|| invalid("history", "no metadata action"))?;
        let protocol = self
            .protocol
            .ok_or_else(|| invalid("history", "no protocol action"))?;
        let fields = metadata
            .schema
            .nodes
            .iter()
            .filter(|n| n.parent == Some(0))
            .count();
        meter.retain(
            (fields as u64)
                .checked_mul(512)
                .ok_or(DeltaError::Allocation)?,
        )?;
        let root_fields: BTreeSet<_> = metadata
            .schema
            .nodes
            .iter()
            .filter(|n| n.parent == Some(0))
            .map(|n| n.name.as_str())
            .collect();
        if metadata
            .partition_columns
            .iter()
            .any(|n| !root_fields.contains(n.as_str()))
        {
            return Err(invalid(
                "metadata",
                "partition column is absent from schema",
            ));
        }
        let strings = protocol
            .reader_features
            .iter()
            .map(String::len)
            .sum::<usize>()
            + metadata.format_provider.len()
            + metadata
                .configuration
                .get("delta.columnMapping.mode")
                .and_then(Option::as_ref)
                .map_or(0, String::len);
        meter.retain(
            (strings as u64)
                .checked_mul(2)
                .and_then(|n| n.checked_add((protocol.reader_features.len() as u64 + 8) * 256))
                .ok_or(DeltaError::Allocation)?,
        )?;
        let mut rows = Vec::new();
        rows.try_reserve_exact(protocol.reader_features.len() + 8)
            .map_err(|_| DeltaError::Allocation)?;
        rows.push(DeltaRowUnadmitted::MetadataOnly);
        if protocol.min_reader_version > 1 {
            rows.push(DeltaRowUnadmitted::ReaderVersion(
                protocol.min_reader_version,
            ));
        }
        for feature in &protocol.reader_features {
            rows.push(DeltaRowUnadmitted::ReaderFeature(feature.clone()));
        }
        if let Some(Some(mode)) = metadata.configuration.get("delta.columnMapping.mode")
            && mode != "none"
        {
            rows.push(DeltaRowUnadmitted::ColumnMapping(mode.clone()));
        }
        if metadata.format_provider != "parquet" {
            rows.push(DeltaRowUnadmitted::NonParquet(
                metadata.format_provider.clone(),
            ));
        }
        if self.has_dv {
            rows.push(DeltaRowUnadmitted::DeletionVectors);
        }
        if self.has_cdf
            || metadata
                .configuration
                .get("delta.enableChangeDataFeed")
                .and_then(Option::as_deref)
                == Some("true")
        {
            rows.push(DeltaRowUnadmitted::ChangeData);
        }
        meter.retain(
            ((self.active.len()
                + self.tombstones.len()
                + self.transactions.len()
                + self.domains.len()
                + meter.references
                + rows.len()
                + parts.checkpoint_versions.len()) as u64)
                .checked_mul(512)
                .ok_or(DeltaError::Allocation)?,
        )?;
        let mut references = Vec::new();
        references
            .try_reserve_exact(meter.references)
            .map_err(|_| DeltaError::Allocation)?;
        for entries in self.references.into_values() {
            references.extend(entries);
        }
        input.checkpoint().map_err(DeltaError::Input)?;
        if meter.temporary_bytes() != 0 {
            return Err(invalid("capture", "temporary reader scope was not drained"));
        }
        Ok(DeltaInspection {
            version: parts.version,
            latest_observed_version: parts.latest,
            requested_version: parts.requested,
            recipe: parts.recipe,
            protocol,
            metadata,
            history: parts.history,
            active_files: values(self.active)?,
            tombstones: values(self.tombstones)?,
            transactions: values(self.transactions)?,
            domains: values(self.domains)?,
            referenced_files: references,
            captured_logs: parts.captured_logs,
            last_checkpoint: parts.last_checkpoint,
            checkpoint_versions: parts.checkpoint_versions,
            coverage: parts.coverage,
            rows_unadmitted: rows,
            retained_bytes_upper_bound: meter.retained(),
            peak_working_bytes_upper_bound: meter.peak_working(),
            metadata_source_bytes: meter.source,
            action_count: meter.actions,
        })
    }
}
fn same_json_version(a: &DeltaActionOrigin, b: &DeltaActionOrigin) -> bool {
    matches!((a,b),(DeltaActionOrigin::Json{version:a,..},DeltaActionOrigin::Json{version:b,..}) if a==b)
}
fn validate_recipe<E>(parts: &InspectionParts) -> Result<(), DeltaError<E>> {
    if parts.version > parts.latest || parts.requested.is_some_and(|v| v != parts.version) {
        return Err(invalid(
            "recipe",
            "selected Version disagrees with observed/requested identity",
        ));
    }
    let first = match &parts.recipe.base {
        Some(base) => {
            if base.version > parts.version
                || !matches!(parts.coverage,DeltaCoverage::CompleteCheckpointReplay{checkpoint_version} if checkpoint_version==base.version)
            {
                return Err(invalid(
                    "recipe",
                    "checkpoint identity and coverage disagree",
                ));
            }
            base.version.checked_add(1).ok_or(DeltaError::Allocation)?
        }
        None => {
            if parts.coverage != DeltaCoverage::CompleteJsonActionReplay {
                return Err(invalid("recipe", "JSON coverage without complete history"));
            }
            0
        }
    };
    let expected = if first > parts.version {
        None
    } else {
        Some(DeltaJsonRecipe {
            first_version: first,
            last_version: parts.version,
        })
    };
    if parts.recipe.tail != expected {
        return Err(invalid("recipe", "tail interval does not follow base"));
    }
    let count = match expected {
        Some(ref tail) => usize::try_from(tail.last_version - tail.first_version + 1)
            .map_err(|_| DeltaError::Allocation)?,
        None => 0,
    };
    if parts.history.len() != count || parts.captured_logs.len() != count {
        return Err(invalid(
            "recipe",
            "history and captured tail lengths disagree",
        ));
    }
    for (index, (commit, log)) in parts.history.iter().zip(&parts.captured_logs).enumerate() {
        let version = first
            .checked_add(index as u64)
            .ok_or(DeltaError::Allocation)?;
        if commit.version != version || log.version != version {
            return Err(invalid(
                "recipe",
                "history is not the exact contiguous JSON tail",
            ));
        }
    }
    Ok(())
}
fn values<K: Ord, V, E>(map: BTreeMap<K, V>) -> Result<Vec<V>, DeltaError<E>> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(map.len())
        .map_err(|_| DeltaError::Allocation)?;
    result.extend(map.into_values());
    Ok(result)
}
#[cfg(test)]
#[path = "reconcile_tests.rs"]
mod tests;
