//! One Open's native input bridge. No filesystem fallback or permanent Job state.
use std::fmt;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use prisena_capture::CaptureRuntime;
use prisena_delta::{DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind};
use prisena_format_worker_runtime::{
    AdapterFailure, JobExecutionContext, LocalSourceDirectory, LocalSourceEntryKind,
    LocalSourceWitness,
};
use prisena_plugin_sdk::local_table::{
    FrozenTableInput, ObservationVerification, TableInputCapture,
};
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
struct Captured {
    relative: String,
    witness: LocalSourceWitness,
    bytes: Arc<[u8]>,
}
pub(super) struct NativeInput<'a> {
    capture: TableInputCapture,
    context: &'a JobExecutionContext,
    runtime: &'a CaptureRuntime,
    root: &'a Path,
    listing_limits: DeltaListingLimits,
    observed: Vec<Observed>,
    log_directory: Option<LocalSourceWitness>,
    selected: Vec<Captured>,
}
impl<'a> NativeInput<'a> {
    pub fn new(
        capture: TableInputCapture,
        context: &'a JobExecutionContext,
        runtime: &'a CaptureRuntime,
        root: &'a Path,
        listing_limits: DeltaListingLimits,
    ) -> Self {
        Self {
            capture,
            context,
            runtime,
            root,
            listing_limits,
            observed: Vec::new(),
            log_directory: None,
            selected: Vec::new(),
        }
    }
    pub fn revision(&mut self, version: u64) -> Result<String, AdapterFailure> {
        self.checkpoint().map_err(|error| error.0)?;
        let directory = self
            .log_directory
            .ok_or_else(|| AdapterFailure::new("deltaInvalidMetadata", "log-listing"))?;
        let mut hash = Sha256::new();
        hash.update(b"prisena-delta-json-source-v1\0");
        hash.update((self.root.as_os_str().as_bytes().len() as u64).to_le_bytes());
        hash.update(self.root.as_os_str().as_bytes());
        hash.update(directory.device.to_le_bytes());
        hash.update(directory.inode.to_le_bytes());
        hash.update(version.to_le_bytes());
        self.selected
            .sort_unstable_by(|a, b| a.relative.as_bytes().cmp(b.relative.as_bytes()));
        for selected in &self.selected {
            self.runtime.check_live().map_err(super::capture_failure)?;
            self.context.authorize_read_attempt()?;
            hash.update((selected.relative.len() as u64).to_le_bytes());
            hash.update(selected.relative.as_bytes());
            hash_witness(&mut hash, selected.witness);
            hash.update((selected.bytes.len() as u64).to_le_bytes());
            for chunk in selected.bytes.chunks(64 * 1024) {
                self.runtime.check_live().map_err(super::capture_failure)?;
                self.context.authorize_read_attempt()?;
                hash.update(chunk);
            }
        }
        self.context.admit_read_completion()?;
        Ok(format!("rev·delta-json-v1·{:x}", hash.finalize()))
    }
    pub fn finish(self) -> Result<FrozenTableInput, AdapterFailure> {
        let context = self.context;
        self.capture
            .finish(&mut || context.authorize_read_attempt())
    }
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
impl DeltaInput for NativeInput<'_> {
    type Error = InputError;
    fn list_log(&mut self, limits: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, InputError> {
        if self.log_directory.is_some()
            || limits.max_entries != self.listing_limits.max_entries
            || limits.max_name_bytes != self.listing_limits.max_name_bytes
        {
            return Err(InputError(AdapterFailure::new(
                "invalidReadPolicy",
                "delta-listing",
            )));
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
            return Err(InputError(AdapterFailure::new(
                "deltaBudgetExceeded",
                "log-entries",
            )));
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(listing.entries.len())
            .map_err(|_| InputError(AdapterFailure::new("deltaBudgetExceeded", "log-listing")))?;
        self.observed
            .try_reserve_exact(listing.entries.len())
            .map_err(|_| InputError(AdapterFailure::new("deltaBudgetExceeded", "log-witnesses")))?;
        for entry in &listing.entries {
            self.runtime
                .check_live()
                .map_err(|error| InputError(super::capture_failure(error)))?;
            context.authorize_read_attempt().map_err(InputError)?;
            if entry.name.len() > limits.max_name_bytes {
                return Err(InputError(AdapterFailure::new(
                    "deltaBudgetExceeded",
                    "log-name",
                )));
            }
            entries.push(DeltaLogEntry {
                name: entry.name.clone(),
                kind: match entry.kind {
                    LocalSourceEntryKind::File => DeltaLogEntryKind::File,
                    LocalSourceEntryKind::Directory => DeltaLogEntryKind::Directory,
                },
                bytes: entry.witness.length,
            });
            self.observed.push(Observed {
                name: entry.name.clone(),
                kind: entry.kind,
                witness: entry.witness,
            });
        }
        self.log_directory = Some(listing.witness);
        context.admit_read_completion().map_err(InputError)?;
        Ok(entries)
    }
    fn capture(&mut self, relative_path: &str, max_bytes: usize) -> Result<Arc<[u8]>, InputError> {
        self.checkpoint()?;
        let path = Path::new(relative_path);
        if path.parent() != Some(Path::new("_delta_log")) {
            return Err(InputError(AdapterFailure::new(
                "sourceOutsideScope",
                "delta-input",
            )));
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| InputError(AdapterFailure::new("sourceOutsideScope", "delta-input")))?;
        let observed = self
            .observed
            .iter()
            .find(|entry| entry.name == name && entry.kind == LocalSourceEntryKind::File)
            .ok_or_else(|| InputError(AdapterFailure::new("sourceChanged", "log-member")))?;
        let witness = observed.witness;
        let context = self.context;
        let id = if name == "_last_checkpoint" {
            self.capture
                .capture_discovery_metadata(path, max_bytes as u64, &mut || {
                    context.authorize_read_attempt()
                })
        } else {
            self.capture
                .capture_metadata(path, max_bytes as u64, &mut || {
                    context.authorize_read_attempt()
                })
        }
        .map_err(InputError)?;
        let bytes = Arc::clone(self.capture.metadata_bytes(id).map_err(InputError)?);
        if name != "_last_checkpoint"
            && !self
                .selected
                .iter()
                .any(|member| member.relative == relative_path)
        {
            self.selected.try_reserve_exact(1).map_err(|_| {
                InputError(AdapterFailure::new(
                    "deltaBudgetExceeded",
                    "selected-inputs",
                ))
            })?;
            self.selected.push(Captured {
                relative: relative_path.to_owned(),
                witness,
                bytes: Arc::clone(&bytes),
            });
        }
        context.admit_read_completion().map_err(InputError)?;
        Ok(bytes)
    }
    fn checkpoint(&mut self) -> Result<(), InputError> {
        let context = self.context;
        self.capture
            .checkpoint(&mut || context.authorize_read_attempt())
            .map_err(InputError)
    }
}
