//! Original-Open held data closure for the finite append recipe.
//!
//! The caller's still-live 64MiB semantic Open prepayment covers this phase
//! AFTER metadata decoder scratch has drained: the leaf's 1MiB+4KiB workspace,
//! <=256KiB recipe and the separately bounded native binding overlap below.
//! SDK descriptors, original source/path/witness storage and native temporary
//! traversal FDs remain in that same TableInputCapture's independent account.
//! This module does not change its 128-member/133-FD limits or read any data.
//!
//! Unknown row profiles and known finite capacity shortfalls keep metadata.
//! Once an observe_member call starts, every error aborts this Open; no partial
//! row closure is downgraded to metadata. The outer caller still owns finish,
//! independent retained audit, covered publication and final Required fences.

use std::mem::size_of;
use std::path::Path;

use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext, LocalSourceWitness};
use prisena_paimon::append::{
    self, AppendAdmission, AppendError, AppendInput, AppendLimits, AppendRecipe, AppendRefusal,
    ScalarKind,
};
use prisena_paimon::{manifest, partition};
use prisena_plugin_sdk::local_table::{TableInputCapture, TableMemberId};
use sha2::{Digest, Sha256};

use super::input::{self, Inspection, ListRole, Member};

const MAX_FILES: usize = 16;
const MAX_COLUMNS: usize = 32;
const MAX_PATH_BYTES: usize = 4096;
const RECIPE_STORAGE_BYTES: usize = 256 * 1024;
const REVISION_PREFIX: &str = "rev·paimon-append-held-v1·";
const REVISION_BYTES: usize = REVISION_PREFIX.len() + 64;
const MAX_METADATA_REVISION_BYTES: usize = 256;
const PROFILE: &[u8] = b"ordinary-append/parquet-uncompressed/flat-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RowRefusal {
    Profile(AppendRefusal),
    AppendLimit(&'static str),
    ManifestLimit(manifest::ManifestLimit),
    InvalidPartition,
    UnsupportedPartition(&'static str),
    PartitionLimit(&'static str),
    WorkspaceLayout,
    MemberCapacity,
    DescriptorCapacity,
    BindingCapacity,
}

#[derive(Debug)]
pub(super) enum RowAdmission {
    MetadataOnly(RowRefusal),
    Append(RowBindings),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ColumnBinding {
    /// Index into the exact selected retained Schema, not an Arrow ordinal guess.
    pub field_index: usize,
    pub kind: ScalarKind,
    pub nullable: bool,
}

#[derive(Debug)]
pub(super) struct DataBinding {
    /// Obtained only from this original SDK capture's observe_member call.
    pub member: TableMemberId,
    pub entry_index: usize,
    pub relative_path: String,
    pub declared_size: u64,
    pub declared_rows: Option<u64>,
    pub witness: LocalSourceWitness,
}

#[derive(Debug)]
pub(super) struct RowBindings {
    pub schema_id: i64,
    pub snapshot_id: Option<i64>,
    pub columns: Vec<ColumnBinding>,
    pub files: Vec<DataBinding>,
    /// A new held-append domain, binding the original metadata Revision and the
    /// exact selected data observations. Assign to Inspection before Document.
    pub revision: String,
}
impl RowBindings {
    /// Full inline value plus ACTUAL Vec/String capacities. SDK member/FD/path
    /// ownership is audited separately through FrozenTableInput; no double bill.
    pub(super) fn retained_bytes(&self) -> Result<u64, AdapterFailure> {
        audit_bindings(
            self.columns.capacity(),
            self.files.capacity(),
            self.files.iter().map(|file| &file.relative_path),
            &self.revision,
        )
        .map(|bytes| bytes as u64)
    }
}

/// Pure source-level requested storage; it is not a new runtime reservation,
/// production Query budget, stack/RSS bound or native allocator qualification.
pub(super) fn working_storage_bytes() -> Result<usize, AdapterFailure> {
    checked_add(
        checked_add(append::working_storage_bytes(), RECIPE_STORAGE_BYTES)?,
        maximum_bindings_bytes()?,
    )
}
fn maximum_bindings_bytes() -> Result<usize, AdapterFailure> {
    checked_add(
        checked_add(
            checked_add(
                size_of::<RowBindings>(),
                checked_mul(MAX_COLUMNS, size_of::<ColumnBinding>())?,
            )?,
            checked_mul(MAX_FILES, size_of::<DataBinding>())?,
        )?,
        checked_add(checked_mul(MAX_FILES, MAX_PATH_BYTES)?, REVISION_BYTES)?,
    )
}
fn invalid() -> AdapterFailure {
    AdapterFailure::new("paimonInvalidMetadata", "append-held-closure")
}
fn budget() -> AdapterFailure {
    AdapterFailure::new("paimonCaptureLimit", "append-held-closure")
}
fn allocation() -> AdapterFailure {
    AdapterFailure::new("paimonAllocationFailed", "append-held-closure")
}
fn checked_add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b).ok_or_else(budget)
}
fn checked_mul(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_mul(b).ok_or_else(budget)
}

fn capacity(
    metadata_members: usize,
    data_members: usize,
) -> Result<Option<RowRefusal>, AdapterFailure> {
    let limits = input::table_input_limits();
    if metadata_members > input::MAX_MEMBERS || data_members > MAX_FILES {
        return Err(invalid());
    }
    let members = checked_add(metadata_members, data_members)?;
    if members > limits.max_members {
        return Ok(Some(RowRefusal::MemberCapacity));
    }
    // One root plus all held files; four temporary verifier descriptors is the
    // larger existing SDK cohort (observe requires only two traversal slots).
    if checked_add(members, 5)? > limits.max_descriptors {
        return Ok(Some(RowRefusal::DescriptorCapacity));
    }
    Ok(None)
}

enum Recipe<'a> {
    MetadataOnly(RowRefusal),
    Append(AppendRecipe<'a>),
}
fn plan<'a>(
    inspection: &'a Inspection,
    mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Recipe<'a>, AdapterFailure> {
    checkpoint()?;
    if inspection.members.len() > input::MAX_MEMBERS
        || inspection.schemas.len() > input::MAX_SCHEMAS
        || inspection.lists.len() > 3
        || inspection.manifests.len() > input::MAX_MANIFESTS
        || inspection.entries.len() > input::MAX_ENTRIES
        || inspection.changelog_entries.len() > input::MAX_ENTRIES
    {
        return Err(invalid());
    }
    let Some(selected) = inspection.schemas.first() else {
        return Err(invalid());
    };
    // P3 captures the one exact Snapshot index manifest. A foreign multiple
    // role vector is an invariant failure; do not silently flatten a prefix.
    let indexes = match inspection.indexes.as_slice() {
        [] => None,
        [index] => Some(index.entries.as_slice()),
        _ => return Err(invalid()),
    };
    let changelog_declared = !inspection.changelog_entries.is_empty()
        || inspection
            .lists
            .iter()
            .any(|list| list.role == ListRole::Changelog)
        || inspection
            .manifests
            .iter()
            .any(|manifest| manifest.role == ListRole::Changelog);
    let input = AppendInput {
        schema: &selected.schema,
        snapshot: inspection.snapshot.as_ref(),
        entries: &inspection.entries,
        indexes,
        changelog: changelog_declared.then_some(inspection.changelog_entries.as_slice()),
    };
    match append::plan_append(input, AppendLimits::default(), &mut checkpoint) {
        Ok(AppendAdmission::Unsupported(reason)) => {
            Ok(Recipe::MetadataOnly(RowRefusal::Profile(reason)))
        }
        Ok(AppendAdmission::Append(recipe)) => Ok(Recipe::Append(recipe)),
        Err(AppendError::Interrupted(cause)) => Err(cause),
        Err(AppendError::Limit(axis)) => Ok(Recipe::MetadataOnly(RowRefusal::AppendLimit(axis))),
        Err(AppendError::WorkspaceLayout) => Ok(Recipe::MetadataOnly(RowRefusal::WorkspaceLayout)),
        Err(AppendError::Manifest(manifest::ManifestError::Limit(axis))) => {
            Ok(Recipe::MetadataOnly(RowRefusal::ManifestLimit(axis)))
        }
        // The P3 Document retained these original bytes as opaque BinaryRow.
        // Invalid row interpretation does not invalidate inspectable metadata.
        Err(AppendError::Partition(partition::Error::Invalid(_))) => {
            Ok(Recipe::MetadataOnly(RowRefusal::InvalidPartition))
        }
        Err(AppendError::Partition(partition::Error::Unsupported(reason))) => Ok(
            Recipe::MetadataOnly(RowRefusal::UnsupportedPartition(reason)),
        ),
        Err(AppendError::Partition(partition::Error::Limit(axis))) => {
            Ok(Recipe::MetadataOnly(RowRefusal::PartitionLimit(axis)))
        }
        Err(AppendError::Partition(partition::Error::Interrupted(cause)))
        | Err(AppendError::Manifest(manifest::ManifestError::Interrupted(cause))) => Err(cause),
        Err(AppendError::Allocation)
        | Err(AppendError::Partition(partition::Error::Allocation))
        | Err(AppendError::Manifest(manifest::ManifestError::Allocation)) => Err(allocation()),
        Err(AppendError::Invalid(_)) | Err(AppendError::Manifest(_)) => Err(invalid()),
    }
}

/// Call once, directly after P3 metadata capture in the existing blocking Open
/// body, before capture.finish/Document. Inspection.members must describe that
/// capture's complete current metadata member set; the SDK exposes no mutable
/// capture headroom getter. An actual later SDK path/reserve refusal aborts Open.
/// The original semantic prepayment must remain live through return and the
/// caller's independent final retained audit/transfer. No context is retained.
pub(super) fn capture(
    inspection: &Inspection,
    capture: &mut TableInputCapture,
    context: &JobExecutionContext,
) -> Result<RowAdmission, AdapterFailure> {
    let recipe = match plan(inspection, || {
        capture.checkpoint(&mut || context.authorize_read_attempt())
    })? {
        Recipe::Append(recipe) => recipe,
        Recipe::MetadataOnly(reason) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(reason));
        }
    };
    if let Some(reason) = capacity(inspection.members.len(), recipe.files.len())? {
        context.admit_read_completion()?;
        return Ok(RowAdmission::MetadataOnly(reason));
    }
    if recipe.columns.len() > MAX_COLUMNS
        || recipe.requested_storage_bytes > RECIPE_STORAGE_BYTES
        || working_storage_bytes()? > 2 * 1024 * 1024
    {
        context.admit_read_completion()?;
        return Ok(RowAdmission::MetadataOnly(RowRefusal::BindingCapacity));
    }
    // Validate every source-free path/reference before the first native open.
    for file in &recipe.files {
        capture.checkpoint(&mut || context.authorize_read_attempt())?;
        if file.entry_index >= inspection.entries.len()
            || file.relative_path.len() > MAX_PATH_BYTES
            || file.relative_path.capacity() > MAX_PATH_BYTES
        {
            return Err(invalid());
        }
        if inspection
            .members
            .iter()
            .any(|member| member.relative == file.relative_path)
        {
            return Err(AdapterFailure::new(
                "paimonDataMemberAlias",
                "metadata-path",
            ));
        }
    }
    let mut columns = Vec::new();
    columns
        .try_reserve_exact(recipe.columns.len())
        .map_err(|_| allocation())?;
    let mut files = Vec::new();
    files
        .try_reserve_exact(recipe.files.len())
        .map_err(|_| allocation())?;
    if columns.capacity() != recipe.columns.len() || files.capacity() != recipe.files.len() {
        return Err(allocation());
    }
    for column in &recipe.columns {
        columns.push(ColumnBinding {
            field_index: column.field_index,
            kind: column.kind,
            nullable: column.nullable,
        });
    }
    let mut revision = Revision::new(
        &inspection.source_revision,
        recipe.schema_id,
        recipe.snapshot_id,
        &columns,
        recipe.files.len(),
    )?;
    for file in recipe.files {
        // From this point onward, including a failing first observe attempt,
        // never return MetadataOnly. A poisoned/incomplete native capture dies.
        let member = capture.observe_member(Path::new(&file.relative_path), &mut || {
            context.authorize_read_attempt()
        })?;
        let witness = capture.member_witness(member)?;
        verify_observation(
            &file.relative_path,
            file.declared_size,
            witness,
            &inspection.members,
            files
                .iter()
                .map(|previous: &DataBinding| (previous.relative_path.as_str(), previous.witness)),
        )?;
        revision.file(
            &inspection.entries[file.entry_index],
            &file.relative_path,
            file.declared_size,
            file.declared_rows,
            witness,
            || capture.checkpoint(&mut || context.authorize_read_attempt()),
        )?;
        files.push(DataBinding {
            member,
            entry_index: file.entry_index,
            relative_path: file.relative_path,
            declared_size: file.declared_size,
            declared_rows: file.declared_rows,
            witness,
        });
    }
    capture.checkpoint(&mut || context.authorize_read_attempt())?;
    context.admit_read_completion()?;
    let bindings = RowBindings {
        schema_id: recipe.schema_id,
        snapshot_id: recipe.snapshot_id,
        columns,
        files,
        revision: revision.finish()?,
    };
    bindings.retained_bytes()?;
    Ok(RowAdmission::Append(bindings))
}

fn verify_observation<'a>(
    path: &str,
    declared_size: u64,
    witness: LocalSourceWitness,
    metadata: &[Member],
    previous: impl IntoIterator<Item = (&'a str, LocalSourceWitness)>,
) -> Result<(), AdapterFailure> {
    if witness.length != declared_size {
        return Err(AdapterFailure::new("sourceChanged", "paimon-data-size"));
    }
    for member in metadata {
        // Discovery-only LATEST is deliberately included here. It cannot also
        // be a physical data file, even though its updates do not move Revision.
        if member.relative == path || same_inode(member.witness, witness) {
            return Err(AdapterFailure::new(
                "paimonDataMemberAlias",
                "metadata-file",
            ));
        }
    }
    for (previous_path, previous_witness) in previous {
        if previous_path == path || same_inode(previous_witness, witness) {
            return Err(AdapterFailure::new("paimonDataMemberAlias", "data-file"));
        }
    }
    Ok(())
}
fn same_inode(left: LocalSourceWitness, right: LocalSourceWitness) -> bool {
    left.device == right.device && left.inode == right.inode
}

struct Revision {
    hash: Sha256,
    output: String,
    expected_files: usize,
    observed_files: usize,
}
impl Revision {
    fn new(
        metadata_revision: &str,
        schema_id: i64,
        snapshot_id: Option<i64>,
        columns: &[ColumnBinding],
        files: usize,
    ) -> Result<Self, AdapterFailure> {
        if metadata_revision.is_empty()
            || metadata_revision.len() > MAX_METADATA_REVISION_BYTES
            || columns.len() > MAX_COLUMNS
            || files > MAX_FILES
        {
            return Err(invalid());
        }
        let mut hash = Sha256::new();
        hash.update(b"prisena-paimon-append-held-source-v1\0");
        hash_bytes(&mut hash, PROFILE);
        hash_bytes(&mut hash, metadata_revision.as_bytes());
        hash.update(schema_id.to_le_bytes());
        hash_optional_i64(&mut hash, snapshot_id);
        hash.update((columns.len() as u64).to_le_bytes());
        for column in columns {
            hash.update((column.field_index as u64).to_le_bytes());
            hash.update([kind_tag(column.kind), u8::from(column.nullable)]);
        }
        hash.update((files as u64).to_le_bytes());
        // Reserve the complete fixed output BEFORE observing the first member.
        let mut output = String::new();
        output
            .try_reserve_exact(REVISION_BYTES)
            .map_err(|_| allocation())?;
        if output.capacity() != REVISION_BYTES {
            return Err(allocation());
        }
        Ok(Self {
            hash,
            output,
            expected_files: files,
            observed_files: 0,
        })
    }
    fn file(
        &mut self,
        entry: &manifest::ManifestEntry,
        path: &str,
        declared_size: u64,
        declared_rows: Option<u64>,
        witness: LocalSourceWitness,
        mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        checkpoint()?;
        if self.observed_files >= self.expected_files || path.len() > MAX_PATH_BYTES {
            return Err(invalid());
        }
        let identity = entry.identity();
        hash_checked_bytes(&mut self.hash, identity.partition, &mut checkpoint)?;
        self.hash.update(identity.bucket.to_le_bytes());
        self.hash.update(identity.level.to_le_bytes());
        hash_checked_bytes(
            &mut self.hash,
            identity.file_name.as_bytes(),
            &mut checkpoint,
        )?;
        self.hash
            .update((identity.extra_files.len() as u64).to_le_bytes());
        for value in identity.extra_files {
            hash_checked_bytes(&mut self.hash, value.as_bytes(), &mut checkpoint)?;
        }
        hash_optional_bytes(&mut self.hash, identity.embedded_index, &mut checkpoint)?;
        hash_optional_bytes(
            &mut self.hash,
            identity.external_path.map(str::as_bytes),
            &mut checkpoint,
        )?;
        hash_checked_bytes(&mut self.hash, path.as_bytes(), &mut checkpoint)?;
        self.hash.update(declared_size.to_le_bytes());
        match declared_rows {
            Some(rows) => {
                self.hash.update([1]);
                self.hash.update(rows.to_le_bytes());
            }
            None => self.hash.update([0]),
        }
        hash_witness(&mut self.hash, witness);
        self.observed_files += 1;
        Ok(())
    }
    fn finish(mut self) -> Result<String, AdapterFailure> {
        if self.observed_files != self.expected_files {
            return Err(invalid());
        }
        self.output.push_str(REVISION_PREFIX);
        for byte in self.hash.finalize() {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            self.output.push(HEX[usize::from(byte >> 4)] as char);
            self.output.push(HEX[usize::from(byte & 15)] as char);
        }
        if self.output.len() != REVISION_BYTES || self.output.capacity() != REVISION_BYTES {
            return Err(allocation());
        }
        Ok(self.output)
    }
}
fn kind_tag(kind: ScalarKind) -> u8 {
    match kind {
        ScalarKind::Boolean => 0,
        ScalarKind::Int => 1,
        ScalarKind::BigInt => 2,
        ScalarKind::String => 3,
    }
}
fn hash_bytes(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
fn hash_checked_bytes(
    hash: &mut Sha256,
    bytes: &[u8],
    checkpoint: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    hash.update((bytes.len() as u64).to_le_bytes());
    for chunk in bytes.chunks(64 * 1024) {
        checkpoint()?;
        hash.update(chunk);
    }
    Ok(())
}
fn hash_optional_bytes(
    hash: &mut Sha256,
    bytes: Option<&[u8]>,
    checkpoint: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    match bytes {
        Some(value) => {
            hash.update([1]);
            hash_checked_bytes(hash, value, checkpoint)?;
        }
        None => hash.update([0]),
    }
    Ok(())
}
fn hash_optional_i64(hash: &mut Sha256, value: Option<i64>) {
    match value {
        Some(value) => {
            hash.update([1]);
            hash.update(value.to_le_bytes());
        }
        None => hash.update([0]),
    }
}
fn hash_witness(hash: &mut Sha256, witness: LocalSourceWitness) {
    for value in [witness.device, witness.inode, witness.length] {
        hash.update(value.to_le_bytes());
    }
    for value in [
        witness.modified_seconds,
        witness.modified_nanoseconds,
        witness.changed_seconds,
        witness.changed_nanoseconds,
    ] {
        hash.update(value.to_le_bytes());
    }
}
fn audit_bindings<'a>(
    columns_capacity: usize,
    files_capacity: usize,
    paths: impl IntoIterator<Item = &'a String>,
    revision: &String,
) -> Result<usize, AdapterFailure> {
    if columns_capacity > MAX_COLUMNS
        || files_capacity > MAX_FILES
        || revision.capacity() != REVISION_BYTES
    {
        return Err(budget());
    }
    let mut bytes = checked_add(
        checked_add(
            checked_add(
                size_of::<RowBindings>(),
                checked_mul(columns_capacity, size_of::<ColumnBinding>())?,
            )?,
            checked_mul(files_capacity, size_of::<DataBinding>())?,
        )?,
        revision.capacity(),
    )?;
    let mut paths_count = 0;
    for path in paths {
        paths_count += 1;
        if paths_count > files_capacity || path.capacity() > MAX_PATH_BYTES {
            return Err(budget());
        }
        bytes = checked_add(bytes, path.capacity())?;
    }
    if bytes > maximum_bindings_bytes()? {
        return Err(budget());
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "append_sources_tests.rs"]
mod tests;
