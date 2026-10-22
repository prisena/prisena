//! One Open's native input bridge. No filesystem fallback or permanent Job state.
use std::fmt;
use std::mem::size_of;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use prisena_capture::{CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_delta::{
    DeltaCheckpointEncoding, DeltaCheckpointFormat, DeltaCheckpointInput, DeltaCheckpointInstance,
    DeltaCheckpointMember, DeltaCheckpointMemberRequest, DeltaCheckpointMemberRole, DeltaInput,
    DeltaInspection, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind, DeltaOpenBudget,
};
use prisena_format_worker_runtime::{
    AdapterFailure, JobExecutionContext, LocalSourceDirectory, LocalSourceEntryKind,
    LocalSourceWitness,
};
use prisena_plugin_sdk::local_table::{ObservationVerification, TableInputCapture, TableMemberId};
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub(super) struct InputError(pub AdapterFailure);
impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.0.code, self.0.subject)
    }
}
struct Observed {
    name: String,
    kind: LocalSourceEntryKind,
    witness: LocalSourceWitness,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SelectedRole {
    Json,
    Checkpoint {
        role: DeltaCheckpointMemberRole,
        part: Option<u32>,
        encoding: DeltaCheckpointEncoding,
    },
}
struct Captured {
    id: TableMemberId,
    relative: String,
    witness: LocalSourceWitness,
    role: SelectedRole,
    bytes: Arc<[u8]>,
}
pub(super) struct NativeInput<'a> {
    capture: TableInputCapture,
    context: &'a JobExecutionContext,
    runtime: &'a CaptureRuntime,
    root: &'a Path,
    listing_limits: DeltaListingLimits,
    max_members: usize,
    max_path_bytes: usize,
    observed: Vec<Observed>,
    log_directory: Option<LocalSourceWitness>,
    selected: Vec<Captured>,
    working_limit: u64,
    _working: CaptureReservation,
}
fn input_failure(code: &str, subject: &str) -> InputError {
    InputError(AdapterFailure::new(code, subject))
}
fn allocation() -> InputError {
    input_failure("deltaBudgetExceeded", "native-input-storage")
}
fn copied(value: &str) -> Result<String, InputError> {
    let mut copy = String::new();
    copy.try_reserve_exact(value.len())
        .map_err(|_| allocation())?;
    copy.push_str(value);
    Ok(copy)
}

impl<'a> NativeInput<'a> {
    /// Native bookkeeping and the returned listing can coexist with the leaf's
    /// ledger. Charge their complete bounded shape before any allocation. This
    /// drains before Document encoding uses the existing transient allowance.
    pub fn working_allowance(budget: &DeltaOpenBudget) -> Result<u64, AdapterFailure> {
        let listed_slot = budget
            .max_name_bytes
            .checked_mul(2)
            .and_then(|names| names.checked_add(size_of::<Observed>() + size_of::<DeltaLogEntry>()))
            .ok_or_else(|| allocation().0)?;
        let selected_slot = budget
            .max_path_bytes
            .checked_add(size_of::<Captured>())
            .ok_or_else(|| allocation().0)?;
        let bytes = budget
            .max_log_entries
            .checked_mul(listed_slot)
            .and_then(|listed| {
                budget
                    .max_metadata_members
                    .checked_mul(selected_slot)
                    .and_then(|selected| listed.checked_add(selected))
            })
            .and_then(|bytes| bytes.checked_add(size_of::<Self>() + 512))
            .ok_or_else(|| allocation().0)?;
        Ok(bytes as u64)
    }
    pub fn new(
        capture: TableInputCapture,
        context: &'a JobExecutionContext,
        runtime: &'a CaptureRuntime,
        root: &'a Path,
        budget: &DeltaOpenBudget,
    ) -> Result<Self, AdapterFailure> {
        let working_limit = Self::working_allowance(budget)?;
        let working = runtime
            .reserve(ResourceDelta::default().working_bytes(working_limit))
            .map_err(super::capture_failure)?;
        let mut observed = Vec::new();
        observed
            .try_reserve_exact(budget.max_log_entries)
            .map_err(|_| allocation().0)?;
        let mut selected = Vec::new();
        selected
            .try_reserve_exact(budget.max_metadata_members)
            .map_err(|_| allocation().0)?;
        let input = Self {
            capture,
            context,
            runtime,
            root,
            listing_limits: DeltaListingLimits {
                max_entries: budget.max_log_entries,
                max_name_bytes: budget.max_name_bytes,
            },
            max_members: budget.max_metadata_members,
            max_path_bytes: budget.max_path_bytes,
            observed,
            log_directory: None,
            selected,
            working_limit,
            _working: working,
        };
        input.check_storage(0).map_err(|error| error.0)?;
        Ok(input)
    }
    fn check_storage(&self, temporary: usize) -> Result<(), InputError> {
        let bytes = size_of::<Self>()
            + self.observed.capacity() * size_of::<Observed>()
            + self.selected.capacity() * size_of::<Captured>()
            + self
                .observed
                .iter()
                .map(|entry| entry.name.capacity())
                .sum::<usize>()
            + self
                .selected
                .iter()
                .map(|member| member.relative.capacity())
                .sum::<usize>()
            + temporary;
        if bytes as u64 > self.working_limit {
            Err(allocation())
        } else {
            Ok(())
        }
    }
    /// Only the SDK capture survives recipe hashing. Native Vec/path scratch
    /// and its guard drain before encoding. The returned capture still fences
    /// every discovery/required input after encoding and before publication.
    pub fn into_capture(
        mut self,
        inspection: &DeltaInspection,
    ) -> Result<(String, TableInputCapture), AdapterFailure> {
        let revision = self.revision(inspection)?;
        Ok((revision, self.capture))
    }
    fn revision(&mut self, inspection: &DeltaInspection) -> Result<String, AdapterFailure> {
        self.checkpoint().map_err(|error| error.0)?;
        let directory = self
            .log_directory
            .ok_or_else(|| AdapterFailure::new("deltaInvalidMetadata", "log-listing"))?;
        let mut hash = Sha256::new();
        hash.update(b"prisena-delta-replay-source-v1\0");
        hash_text(&mut hash, self.root.as_os_str().as_bytes());
        // Directory timestamps remain discovery observations; they do not
        // invalidate fixed V when future commits or hints appear.
        hash.update(directory.device.to_le_bytes());
        hash.update(directory.inode.to_le_bytes());
        hash.update(inspection.version.to_le_bytes());
        let mut expected = inspection.captured_logs.len();
        match &inspection.recipe.base {
            None => hash.update([0]),
            Some(base) => {
                hash.update([1]);
                hash.update(base.version.to_le_bytes());
                match &base.instance {
                    DeltaCheckpointInstance::Classic => hash.update([0]),
                    DeltaCheckpointInstance::Multipart { parts } => {
                        hash.update([1]);
                        hash.update(parts.to_le_bytes());
                    }
                    DeltaCheckpointInstance::Uuid { filename } => {
                        hash.update([2]);
                        hash_text(&mut hash, filename.as_bytes());
                    }
                }
                hash.update([match base.format {
                    DeltaCheckpointFormat::V1 => 0,
                    DeltaCheckpointFormat::V2Json => 1,
                    DeltaCheckpointFormat::V2Parquet => 2,
                }]);
                for members in [&base.members, &base.sidecars] {
                    hash.update((members.len() as u64).to_le_bytes());
                    expected += members.len();
                    for member in members {
                        self.hash_checkpoint(&mut hash, member)?;
                    }
                }
            }
        }
        match &inspection.recipe.tail {
            None => hash.update([0]),
            Some(tail) => {
                hash.update([1]);
                hash.update(tail.first_version.to_le_bytes());
                hash.update(tail.last_version.to_le_bytes());
            }
        }
        hash.update((inspection.captured_logs.len() as u64).to_le_bytes());
        for log in &inspection.captured_logs {
            hash.update(log.version.to_le_bytes());
            self.hash_selected(
                &mut hash,
                &log.relative_path,
                SelectedRole::Json,
                &log.bytes,
            )?;
        }
        if expected != self.selected.len() {
            return Err(AdapterFailure::new(
                "deltaInvalidMetadata",
                "selected-recipe",
            ));
        }
        self.context.admit_read_completion()?;
        Ok(format!("rev·delta-replay-v1·{:x}", hash.finalize()))
    }
    fn hash_checkpoint(
        &self,
        hash: &mut Sha256,
        member: &DeltaCheckpointMember,
    ) -> Result<(), AdapterFailure> {
        hash.update([match member.role {
            DeltaCheckpointMemberRole::Root => 0,
            DeltaCheckpointMemberRole::Part => 1,
            DeltaCheckpointMemberRole::Sidecar => 2,
        }]);
        match member.part {
            None => hash.update([0]),
            Some(part) => {
                hash.update([1]);
                hash.update(part.to_le_bytes());
            }
        }
        hash.update([match member.encoding {
            DeltaCheckpointEncoding::Json => 0,
            DeltaCheckpointEncoding::Parquet => 1,
        }]);
        hash.update(member.declared_size.to_le_bytes());
        self.hash_selected(
            hash,
            &member.relative_path,
            SelectedRole::Checkpoint {
                role: member.role,
                part: member.part,
                encoding: member.encoding,
            },
            &member.bytes,
        )
    }
    fn hash_selected(
        &self,
        hash: &mut Sha256,
        relative: &str,
        role: SelectedRole,
        bytes: &Arc<[u8]>,
    ) -> Result<(), AdapterFailure> {
        self.runtime.check_live().map_err(super::capture_failure)?;
        self.context.authorize_read_attempt()?;
        let selected = self
            .selected
            .iter()
            .find(|member| member.relative == relative)
            .filter(|member| member.role == role && Arc::ptr_eq(&member.bytes, bytes))
            .ok_or_else(|| AdapterFailure::new("deltaInvalidMetadata", "selected-recipe"))?;
        if self.capture.member_witness(selected.id)? != selected.witness {
            return Err(AdapterFailure::new("sourceChanged", "selected-member"));
        }
        hash_text(hash, selected.relative.as_bytes());
        hash_witness(hash, selected.witness);
        hash.update((bytes.len() as u64).to_le_bytes());
        for chunk in bytes.chunks(64 * 1024) {
            self.runtime.check_live().map_err(super::capture_failure)?;
            self.context.authorize_read_attempt()?;
            hash.update(chunk);
        }
        Ok(())
    }
    fn observed_file(&self, path: &Path) -> Result<LocalSourceWitness, InputError> {
        if path.parent() != Some(Path::new("_delta_log")) {
            return Err(input_failure("sourceOutsideScope", "delta-input"));
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| input_failure("sourceOutsideScope", "delta-input"))?;
        self.observed
            .iter()
            .find(|entry| entry.name == name && entry.kind == LocalSourceEntryKind::File)
            .map(|entry| entry.witness)
            .ok_or_else(|| input_failure("sourceChanged", "log-member"))
    }
    fn capture_selected(
        &mut self,
        relative: &str,
        max_bytes: usize,
        declared_size: u64,
        expected: Option<LocalSourceWitness>,
        role: SelectedRole,
    ) -> Result<Arc<[u8]>, InputError> {
        self.checkpoint()?;
        let context = self.context;
        let path = Path::new(relative);
        let id = self
            .capture
            .observe_member(path, &mut || context.authorize_read_attempt())
            .map_err(InputError)?;
        let witness = self.capture.member_witness(id).map_err(InputError)?;
        if witness.length != declared_size || expected.is_some_and(|expected| expected != witness) {
            return Err(input_failure("sourceChanged", "metadata-member"));
        }
        let captured = self
            .capture
            .capture_metadata(path, max_bytes as u64, &mut || {
                context.authorize_read_attempt()
            })
            .map_err(InputError)?;
        if captured != id {
            return Err(input_failure("sourceChanged", "metadata-member"));
        }
        let bytes = Arc::clone(self.capture.metadata_bytes(id).map_err(InputError)?);
        if let Some(member) = self
            .selected
            .iter()
            .find(|member| member.relative == relative)
        {
            if member.role != role || member.id != id {
                return Err(input_failure(
                    "deltaInvalidMetadata",
                    "metadata-member-role",
                ));
            }
        } else {
            if self.selected.len() == self.max_members {
                return Err(allocation());
            }
            let relative = copied(relative)?;
            self.check_storage(relative.capacity())?;
            self.selected.push(Captured {
                id,
                relative,
                witness,
                role,
                bytes: Arc::clone(&bytes),
            });
        }
        context.admit_read_completion().map_err(InputError)?;
        Ok(bytes)
    }
}
fn hash_text(hash: &mut Sha256, text: &[u8]) {
    hash.update((text.len() as u64).to_le_bytes());
    hash.update(text);
}
fn hash_witness(hash: &mut Sha256, witness: LocalSourceWitness) {
    for field in [witness.device, witness.inode, witness.length] {
        hash.update(field.to_le_bytes());
    }
    for field in [
        witness.modified_seconds,
        witness.modified_nanoseconds,
        witness.changed_seconds,
        witness.changed_nanoseconds,
    ] {
        hash.update(field.to_le_bytes());
    }
}
fn normal_path(relative: &str, max_bytes: usize) -> bool {
    !relative.is_empty()
        && relative.len() <= max_bytes
        && relative.split('/').count() <= 32
        && relative
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && part.len() <= 255)
        && !relative
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\\' | ':' | '?' | '#' | '%'))
}
fn json_name(name: &str) -> bool {
    name.len() == 25
        && name.ends_with(".json")
        && name.as_bytes()[..20].iter().all(u8::is_ascii_digit)
        && name[..20]
            .parse::<u64>()
            .is_ok_and(|version| version <= i64::MAX as u64)
}
fn checkpoint_request_valid(request: &DeltaCheckpointMemberRequest, max_path_bytes: usize) -> bool {
    if !normal_path(&request.relative_path, max_path_bytes) {
        return false;
    }
    if request.role == DeltaCheckpointMemberRole::Sidecar {
        return request.relative_path.starts_with("_delta_log/_sidecars/")
            && request.part.is_none()
            && request.encoding == DeltaCheckpointEncoding::Parquet;
    }
    let path = Path::new(&request.relative_path);
    if path.parent() != Some(Path::new("_delta_log")) {
        return false;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(suffix) = name
        .get(20..)
        .and_then(|suffix| suffix.strip_prefix(".checkpoint."))
    else {
        return false;
    };
    if !name.as_bytes()[..20].iter().all(u8::is_ascii_digit) {
        return false;
    }
    match request.role {
        DeltaCheckpointMemberRole::Root => {
            request.part.is_none()
                && match request.encoding {
                    DeltaCheckpointEncoding::Json => {
                        suffix.ends_with(".json") && suffix.split('.').count() == 2
                    }
                    DeltaCheckpointEncoding::Parquet => {
                        suffix == "parquet"
                            || suffix.ends_with(".parquet") && suffix.split('.').count() == 2
                    }
                }
        }
        DeltaCheckpointMemberRole::Part => {
            let mut fields = suffix.split('.');
            let part = fields
                .next()
                .filter(|part| part.len() == 10)
                .and_then(|part| part.parse::<u32>().ok());
            let total = fields
                .next()
                .filter(|total| total.len() == 10)
                .and_then(|total| total.parse::<u32>().ok());
            request.encoding == DeltaCheckpointEncoding::Parquet
                && request
                    .part
                    .is_some_and(|ordinal| ordinal > 0 && Some(ordinal) == part)
                && total.is_some_and(|total| part.is_some_and(|part| part <= total))
                && fields.next() == Some("parquet")
                && fields.next().is_none()
        }
        DeltaCheckpointMemberRole::Sidecar => false,
    }
}
impl DeltaInput for NativeInput<'_> {
    type Error = InputError;
    fn list_log(&mut self, limits: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, InputError> {
        if self.log_directory.is_some()
            || limits.max_entries != self.listing_limits.max_entries
            || limits.max_name_bytes != self.listing_limits.max_name_bytes
        {
            return Err(input_failure("invalidReadPolicy", "delta-listing"));
        }
        let context = self.context;
        let listing = self
            .capture
            .list(
                LocalSourceDirectory::Descendant(Path::new("_delta_log")),
                ObservationVerification::Discovery,
                &mut || context.authorize_read_attempt(),
            )
            .map_err(InputError)?;
        if listing.entries.len() > limits.max_entries {
            return Err(input_failure("deltaBudgetExceeded", "log-entries"));
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(listing.entries.len())
            .map_err(|_| allocation())?;
        let mut temporary = entries.capacity() * size_of::<DeltaLogEntry>();
        for entry in &listing.entries {
            self.runtime
                .check_live()
                .map_err(|error| InputError(super::capture_failure(error)))?;
            context.authorize_read_attempt().map_err(InputError)?;
            if entry.name.len() > limits.max_name_bytes {
                return Err(input_failure("deltaBudgetExceeded", "log-name"));
            }
            let name = copied(&entry.name)?;
            temporary += name.capacity();
            entries.push(DeltaLogEntry {
                name,
                kind: match entry.kind {
                    LocalSourceEntryKind::File => DeltaLogEntryKind::File,
                    LocalSourceEntryKind::Directory => DeltaLogEntryKind::Directory,
                },
                bytes: entry.witness.length,
            });
            self.observed.push(Observed {
                name: copied(&entry.name)?,
                kind: entry.kind,
                witness: entry.witness,
            });
        }
        self.log_directory = Some(listing.witness);
        self.check_storage(temporary)?;
        context.admit_read_completion().map_err(InputError)?;
        Ok(entries)
    }
    fn capture(&mut self, relative_path: &str, max_bytes: usize) -> Result<Arc<[u8]>, InputError> {
        self.checkpoint()?;
        if !normal_path(relative_path, self.max_path_bytes) {
            return Err(input_failure("sourceOutsideScope", "delta-json-input"));
        }
        let path = Path::new(relative_path);
        let expected = self.observed_file(path)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| input_failure("sourceOutsideScope", "delta-input"))?;
        if name == "_last_checkpoint" {
            let context = self.context;
            let id = self
                .capture
                .capture_discovery_metadata(path, max_bytes as u64, &mut || {
                    context.authorize_read_attempt()
                })
                .map_err(InputError)?;
            if self.capture.member_witness(id).map_err(InputError)? != expected {
                return Err(input_failure("sourceChanged", "checkpoint-hint"));
            }
            let bytes = Arc::clone(self.capture.metadata_bytes(id).map_err(InputError)?);
            context.admit_read_completion().map_err(InputError)?;
            return Ok(bytes);
        }
        if !json_name(name) {
            return Err(input_failure("sourceOutsideScope", "delta-json-input"));
        }
        self.capture_selected(
            relative_path,
            max_bytes,
            expected.length,
            Some(expected),
            SelectedRole::Json,
        )
    }
    fn checkpoint(&mut self) -> Result<(), InputError> {
        let context = self.context;
        self.capture
            .checkpoint(&mut || context.authorize_read_attempt())
            .map_err(InputError)
    }
}
impl DeltaCheckpointInput for NativeInput<'_> {
    fn capture_checkpoint_member(
        &mut self,
        request: &DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, InputError> {
        self.checkpoint()?;
        if !checkpoint_request_valid(request, self.max_path_bytes) {
            return Err(input_failure("sourceOutsideScope", "checkpoint-member"));
        }
        let expected = match request.role {
            DeltaCheckpointMemberRole::Root | DeltaCheckpointMemberRole::Part => {
                Some(self.observed_file(Path::new(&request.relative_path))?)
            }
            DeltaCheckpointMemberRole::Sidecar => None,
        };
        self.capture_selected(
            &request.relative_path,
            request.max_bytes,
            request.declared_size,
            expected,
            SelectedRole::Checkpoint {
                role: request.role,
                part: request.part,
                encoding: request.encoding,
            },
        )
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
