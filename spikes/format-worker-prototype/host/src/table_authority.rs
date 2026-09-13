//! Descriptor-relative authority for one local Paimon table directory.
//!
//! The canonical path is retained only as private lifetime evidence. Every
//! object observation starts from the retained directory descriptor, rejects
//! symlink components, and returns only relative keys plus opaque identities.

use std::collections::BTreeMap;
use std::ffi::{CString, OsStr};
use std::fmt::{Debug, Display, Formatter};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

static NEXT_AUTHORITY_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AuthorityLimits {
    pub max_key_bytes: usize,
    pub max_component_bytes: usize,
    pub max_objects: usize,
    pub max_range_bytes: u64,
    pub max_read_calls: u64,
    pub max_read_bytes: u64,
}

impl Default for AuthorityLimits {
    fn default() -> Self {
        Self {
            max_key_bytes: 4 * 1024,
            max_component_bytes: 255,
            max_objects: 100_000,
            max_range_bytes: 1024 * 1024,
            max_read_calls: 1_000_000,
            max_read_bytes: 32 * 1024 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BindingRole {
    /// Mutable evidence needed to select the immutable revision. It is checked
    /// at freeze, then retired from all post-publication reads and validation.
    SelectionOnly,
    /// Immutable evidence that every later Query must revalidate.
    QueryRequired,
}

impl BindingRole {
    fn digest_tag(self) -> u8 {
        match self {
            Self::SelectionOnly => 0,
            Self::QueryRequired => 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ObjectId {
    authority: u64,
    sequence: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ObservationId {
    authority: u64,
    sequence: u64,
}

impl ObservationId {
    pub(crate) fn token(self) -> String {
        format!("obs_{:016x}{:016x}", self.authority, self.sequence)
    }
}

impl Display for ObservationId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.token())
    }
}

impl Debug for ObservationId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("ObservationId")
            .field(&self.token())
            .finish()
    }
}

impl ObjectId {
    pub(crate) fn from_token(token: &str) -> Result<Self, AuthorityError> {
        let Some(hex) = token.strip_prefix("obj_") else {
            return Err(AuthorityError::InvalidObjectId);
        };
        if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(AuthorityError::InvalidObjectId);
        }
        let authority =
            u64::from_str_radix(&hex[..16], 16).map_err(|_| AuthorityError::InvalidObjectId)?;
        let sequence =
            u64::from_str_radix(&hex[16..], 16).map_err(|_| AuthorityError::InvalidObjectId)?;
        if authority == 0 || sequence == 0 {
            return Err(AuthorityError::InvalidObjectId);
        }
        Ok(Self {
            authority,
            sequence,
        })
    }

    pub(crate) fn token(self) -> String {
        format!("obj_{:016x}{:016x}", self.authority, self.sequence)
    }
}

impl Display for ObjectId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.token())
    }
}

impl Debug for ObjectId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("ObjectId")
            .field(&self.token())
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ObjectRevision {
    pub device: u64,
    pub inode: u64,
    pub bytes: u64,
    pub modified_seconds: i64,
    pub modified_nanos: i64,
    pub changed_seconds: i64,
    pub changed_nanos: i64,
}

impl ObjectRevision {
    fn from_metadata(metadata: &Metadata) -> Result<Self, AuthorityError> {
        if !metadata.file_type().is_file() {
            return Err(AuthorityError::NonRegularObject);
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            bytes: metadata.len(),
            modified_seconds: metadata.mtime(),
            modified_nanos: metadata.mtime_nsec(),
            changed_seconds: metadata.ctime(),
            changed_nanos: metadata.ctime_nsec(),
        })
    }

    fn write_digest(self, digest: &mut Sha256) {
        for field in [
            self.device,
            self.inode,
            self.bytes,
            self.modified_seconds as u64,
            self.modified_nanos as u64,
            self.changed_seconds as u64,
            self.changed_nanos as u64,
        ] {
            digest.update(field.to_be_bytes());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ObjectBinding {
    Present {
        object_id: ObjectId,
        revision: ObjectRevision,
        role: BindingRole,
    },
    Missing {
        observation_id: ObservationId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClosurePositive {
    pub key: String,
    pub object_id: ObjectId,
    pub revision: ObjectRevision,
    pub role: BindingRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClosureNegative {
    pub key: String,
    pub observation_id: ObservationId,
    pub missing_parent: String,
    pub missing_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AuthorityAudit {
    pub bind_attempts: u64,
    pub filesystem_probes: u64,
    pub range_reads: u64,
    pub range_bytes: u64,
    pub range_requested_bytes: u64,
    pub range_failed_reads: u64,
    pub range_short_reads: u64,
    pub descriptor_acquisitions: u64,
    pub freeze_validations: u64,
    pub query_validations: u64,
    pub denied_closed_bindings: u64,
    pub denied_foreign_ids: u64,
    pub denied_unknown_ids: u64,
    pub denied_selection_reads: u64,
    pub denied_revision_drifts: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClosureReport {
    pub authority_id: String,
    pub positives: Vec<ClosurePositive>,
    pub negatives: Vec<ClosureNegative>,
    pub audit: AuthorityAudit,
    /// SHA-256 over the length-delimited, sorted positive and negative records.
    pub digest: String,
}

#[derive(Debug)]
pub(crate) enum AuthorityError {
    InvalidLimits(&'static str),
    InvalidKey {
        reason: &'static str,
    },
    InvalidObjectId,
    AuthorityIdExhausted,
    ObjectCapacityExceeded,
    ObjectIdExhausted,
    BindingClosed,
    FreezeAlreadyCompleted,
    FreezeRequired,
    ForeignObjectId,
    UnknownObjectId,
    SelectionOnlyObject,
    NonRegularObject,
    ObservationChanged {
        key: String,
    },
    BindingRoleChanged {
        key: String,
    },
    RevisionChanged {
        key: String,
    },
    NegativeAppeared {
        key: String,
    },
    EmptyRange,
    RangeTooLarge,
    RangeOverflow,
    RangeOutsideObject,
    ReadBudgetExceeded,
    LockPoisoned,
    Io {
        operation: &'static str,
        key: Option<String>,
        source: io::Error,
    },
}

impl Display for AuthorityError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLimits(reason) => write!(formatter, "invalid authority limits: {reason}"),
            Self::InvalidKey { reason } => {
                write!(formatter, "invalid relative object key: {reason}")
            }
            Self::InvalidObjectId => formatter.write_str("invalid opaque object ID"),
            Self::AuthorityIdExhausted => formatter.write_str("authority identity space exhausted"),
            Self::ObjectCapacityExceeded => formatter.write_str("authority object limit exceeded"),
            Self::ObjectIdExhausted => formatter.write_str("object identity space exhausted"),
            Self::BindingClosed => formatter.write_str("authority binding is closed"),
            Self::FreezeAlreadyCompleted => formatter.write_str("authority is already frozen"),
            Self::FreezeRequired => formatter.write_str("authority must be frozen first"),
            Self::ForeignObjectId => formatter.write_str("object ID belongs to another authority"),
            Self::UnknownObjectId => formatter.write_str("object ID is unknown or stale"),
            Self::SelectionOnlyObject => {
                formatter.write_str("selection-only object is unavailable after freeze")
            }
            Self::NonRegularObject => formatter.write_str("object is not a regular file"),
            Self::ObservationChanged { key } => {
                write!(formatter, "object observation changed during Open: {key}")
            }
            Self::BindingRoleChanged { key } => {
                write!(formatter, "object binding role changed during Open: {key}")
            }
            Self::RevisionChanged { key } => write!(formatter, "object revision changed: {key}"),
            Self::NegativeAppeared { key } => {
                write!(formatter, "previously absent object appeared: {key}")
            }
            Self::EmptyRange => formatter.write_str("object range must be non-empty"),
            Self::RangeTooLarge => formatter.write_str("object range exceeds the per-read limit"),
            Self::RangeOverflow => formatter.write_str("object range arithmetic overflowed"),
            Self::RangeOutsideObject => formatter.write_str("object range is outside the revision"),
            Self::ReadBudgetExceeded => formatter.write_str("authority read budget exceeded"),
            Self::LockPoisoned => formatter.write_str("authority state lock is poisoned"),
            Self::Io {
                operation,
                key,
                source,
            } => match key {
                Some(key) => write!(formatter, "{operation} failed for {key}: {source}"),
                None => write!(formatter, "{operation} failed: {source}"),
            },
        }
    }
}

impl std::error::Error for AuthorityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
enum BoundRecord {
    Present {
        object_id: ObjectId,
        revision: ObjectRevision,
        role: BindingRole,
    },
    Missing {
        observation_id: ObservationId,
        missing_parent: String,
        missing_name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Binding,
    Frozen,
}

#[derive(Debug)]
struct AuthorityState {
    phase: Phase,
    next_sequence: u64,
    records: BTreeMap<String, BoundRecord>,
    id_to_key: BTreeMap<u64, String>,
    audit: AuthorityAudit,
    #[cfg(test)]
    hooks: TestHooks,
}

#[cfg(test)]
type BeforeFreezeHook = std::sync::Arc<dyn Fn() + Send + Sync>;
#[cfg(test)]
type DirectoryOpenHook = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

#[cfg(test)]
#[derive(Clone, Default)]
struct TestHooks {
    before_freeze: Option<BeforeFreezeHook>,
    after_directory_open: Option<DirectoryOpenHook>,
}

#[cfg(test)]
impl Debug for TestHooks {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TestHooks(..)")
    }
}

/// Authority for one canonical local table directory.
///
/// The module's `Mutex` is also its drain seam: every descriptor traversal and
/// read owns the lock until completion, so `freeze` waits for earlier calls,
/// validates the complete observed set, then closes binding atomically.
pub(crate) struct TableAuthority {
    authority_id: u64,
    limits: AuthorityLimits,
    _canonical_root: PathBuf,
    root_descriptor: File,
    state: Mutex<AuthorityState>,
}

impl Debug for TableAuthority {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let mut debug = formatter.debug_struct("TableAuthority");
        debug.field("authority_id", &format_args!("{:016x}", self.authority_id));
        match self.state.lock() {
            Ok(state) => {
                debug
                    .field("phase", &state.phase)
                    .field("bound_objects", &state.records.len());
            }
            Err(_) => {
                debug.field("state", &"poisoned");
            }
        }
        debug.finish_non_exhaustive()
    }
}

impl TableAuthority {
    pub(crate) fn open(root: &Path, limits: AuthorityLimits) -> Result<Self, AuthorityError> {
        validate_limits(limits)?;
        let canonical_root = root.canonicalize().map_err(|source| AuthorityError::Io {
            operation: "canonicalize table authority",
            key: None,
            source,
        })?;
        let root_descriptor = open_absolute_directory_no_follow(&canonical_root)?;
        let metadata = root_descriptor
            .metadata()
            .map_err(|source| AuthorityError::Io {
                operation: "inspect table authority descriptor",
                key: None,
                source,
            })?;
        if !metadata.file_type().is_dir() {
            return Err(AuthorityError::Io {
                operation: "open table authority directory",
                key: None,
                source: io::Error::new(io::ErrorKind::NotADirectory, "not a directory"),
            });
        }
        let authority_id = NEXT_AUTHORITY_ID.fetch_add(1, Ordering::Relaxed);
        if authority_id == 0 {
            return Err(AuthorityError::AuthorityIdExhausted);
        }
        Ok(Self {
            authority_id,
            limits,
            _canonical_root: canonical_root,
            root_descriptor,
            state: Mutex::new(AuthorityState {
                phase: Phase::Binding,
                next_sequence: 1,
                records: BTreeMap::new(),
                id_to_key: BTreeMap::new(),
                audit: AuthorityAudit::default(),
                #[cfg(test)]
                hooks: TestHooks::default(),
            }),
        })
    }

    /// Observe one key during Open. A successful positive observation receives
    /// an authority-scoped opaque ID. Missing is the only non-error absence.
    pub(crate) fn bind_key(
        &self,
        key: &str,
        role: BindingRole,
    ) -> Result<ObjectBinding, AuthorityError> {
        let key = ValidatedKey::new(key, self.limits)?;
        let mut state = self.lock_state()?;
        if state.phase != Phase::Binding {
            state.audit.denied_closed_bindings =
                state.audit.denied_closed_bindings.saturating_add(1);
            return Err(AuthorityError::BindingClosed);
        }
        state.audit.bind_attempts = state.audit.bind_attempts.saturating_add(1);
        let existing = state.records.get(key.as_str()).cloned();
        if existing.is_none() && state.records.len() >= self.limits.max_objects {
            return Err(AuthorityError::ObjectCapacityExceeded);
        }
        state.audit.filesystem_probes = state.audit.filesystem_probes.saturating_add(1);
        let observed = self.open_key(&key, &state)?;
        match (existing, observed) {
            (
                Some(BoundRecord::Present {
                    object_id,
                    revision: expected,
                    role: expected_role,
                }),
                OpenKey::Present { revision, .. },
            ) => {
                if expected_role != role {
                    return Err(AuthorityError::BindingRoleChanged {
                        key: key.into_string(),
                    });
                }
                if expected != revision {
                    state.audit.denied_revision_drifts =
                        state.audit.denied_revision_drifts.saturating_add(1);
                    return Err(AuthorityError::RevisionChanged {
                        key: key.into_string(),
                    });
                }
                Ok(ObjectBinding::Present {
                    object_id,
                    revision,
                    role,
                })
            }
            (Some(BoundRecord::Missing { observation_id, .. }), OpenKey::Missing { .. }) => {
                Ok(ObjectBinding::Missing { observation_id })
            }
            (Some(_), _) => Err(AuthorityError::ObservationChanged {
                key: key.into_string(),
            }),
            (None, OpenKey::Present { revision, .. }) => {
                let sequence = state.next_sequence;
                state.next_sequence = state
                    .next_sequence
                    .checked_add(1)
                    .ok_or(AuthorityError::ObjectIdExhausted)?;
                let object_id = ObjectId {
                    authority: self.authority_id,
                    sequence,
                };
                let key_string = key.into_string();
                state.records.insert(
                    key_string.clone(),
                    BoundRecord::Present {
                        object_id,
                        revision,
                        role,
                    },
                );
                state.id_to_key.insert(sequence, key_string);
                Ok(ObjectBinding::Present {
                    object_id,
                    revision,
                    role,
                })
            }
            (
                None,
                OpenKey::Missing {
                    missing_parent,
                    missing_name,
                },
            ) => {
                let sequence = state.next_sequence;
                state.next_sequence = state
                    .next_sequence
                    .checked_add(1)
                    .ok_or(AuthorityError::ObjectIdExhausted)?;
                let observation_id = ObservationId {
                    authority: self.authority_id,
                    sequence,
                };
                state.records.insert(
                    key.as_str().to_owned(),
                    BoundRecord::Missing {
                        observation_id,
                        missing_parent,
                        missing_name,
                    },
                );
                Ok(ObjectBinding::Missing { observation_id })
            }
        }
    }

    /// Read a bounded positioned range from the object currently named by ID.
    /// The exact descriptor revision is checked both before and after the read.
    pub(crate) fn read_range(
        &self,
        object_id: ObjectId,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, AuthorityError> {
        self.read_range_with_io(object_id, offset, length, |file, buffer, position| {
            file.read_at(buffer, position)
        })
    }

    fn read_range_with_io(
        &self,
        object_id: ObjectId,
        offset: u64,
        length: u64,
        mut read_at: impl FnMut(&File, &mut [u8], u64) -> io::Result<usize>,
    ) -> Result<Vec<u8>, AuthorityError> {
        if length == 0 {
            return Err(AuthorityError::EmptyRange);
        }
        if length > self.limits.max_range_bytes {
            return Err(AuthorityError::RangeTooLarge);
        }
        let end = offset
            .checked_add(length)
            .ok_or(AuthorityError::RangeOverflow)?;
        let length_usize = usize::try_from(length).map_err(|_| AuthorityError::RangeTooLarge)?;
        let mut state = self.lock_state()?;
        let (key, expected) = self.resolve_read_object(&mut state, object_id)?;
        if end > expected.bytes {
            return Err(AuthorityError::RangeOutsideObject);
        }
        if state.audit.range_reads >= self.limits.max_read_calls
            || state
                .audit
                .range_bytes
                .checked_add(length)
                .is_none_or(|bytes| bytes > self.limits.max_read_bytes)
        {
            return Err(AuthorityError::ReadBudgetExceeded);
        }
        // The state mutex owns the complete reservation. Every admitted call
        // permanently consumes its attempt; only actually read source bytes
        // persist after settlement, releasing the undelivered remainder.
        state.audit.range_reads = state.audit.range_reads.saturating_add(1);
        state.audit.range_requested_bytes =
            state.audit.range_requested_bytes.saturating_add(length);
        let mut delivered = 0usize;
        let mut short = false;
        let result = (|| {
            state.audit.filesystem_probes = state.audit.filesystem_probes.saturating_add(1);
            let file = self.reopen_positive(&key, expected, &state)?;
            let mut bytes = vec![0; length_usize];
            let io_result = (|| {
                while delivered < bytes.len() {
                    let remaining = bytes.len() - delivered;
                    let observed =
                        read_at(&file, &mut bytes[delivered..], offset + delivered as u64);
                    if matches!(&observed, Ok(count) if *count < remaining) {
                        short = true;
                    }
                    match observed {
                        Ok(0) => {
                            short = true;
                            return Err(AuthorityError::Io {
                                operation: "read object range",
                                key: Some(key.clone()),
                                source: io::Error::from(io::ErrorKind::UnexpectedEof),
                            });
                        }
                        Ok(count) if count <= bytes.len() - delivered => delivered += count,
                        Ok(_) => {
                            return Err(AuthorityError::Io {
                                operation: "read object range",
                                key: Some(key.clone()),
                                source: io::Error::other("reader exceeded supplied buffer"),
                            });
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(source) => {
                            return Err(AuthorityError::Io {
                                operation: "read object range",
                                key: Some(key.clone()),
                                source,
                            });
                        }
                    }
                }
                Ok(())
            })();
            // A source-change classification takes precedence over a short
            // read/EIO. Always inspect the descriptor after attempted I/O.
            if revision_for_key(&file, &key)? != expected {
                return Err(AuthorityError::RevisionChanged { key: key.clone() });
            }
            io_result?;
            Ok(bytes)
        })();
        state.audit.range_bytes = state.audit.range_bytes.saturating_add(delivered as u64);
        if result.is_err() {
            state.audit.range_failed_reads = state.audit.range_failed_reads.saturating_add(1);
        }
        if short {
            state.audit.range_short_reads = state.audit.range_short_reads.saturating_add(1);
        }
        if matches!(&result, Err(AuthorityError::RevisionChanged { .. })) {
            state.audit.denied_revision_drifts =
                state.audit.denied_revision_drifts.saturating_add(1);
        }
        result
    }

    /// Reopen and validate one object as a read-only descriptor suitable for
    /// transfer with SCM_RIGHTS during Open. All descriptor grants retire at
    /// freeze; QueryRequired reads must use the accounted range broker.
    pub(crate) fn acquire_fd(&self, object_id: ObjectId) -> Result<File, AuthorityError> {
        let mut state = self.lock_state()?;
        if state.phase != Phase::Binding {
            state.audit.denied_closed_bindings =
                state.audit.denied_closed_bindings.saturating_add(1);
            return Err(AuthorityError::BindingClosed);
        }
        let (key, expected) = self.resolve_read_object(&mut state, object_id)?;
        state.audit.filesystem_probes = state.audit.filesystem_probes.saturating_add(1);
        let file = match self.reopen_positive(&key, expected, &state) {
            Ok(file) => file,
            Err(error @ AuthorityError::RevisionChanged { .. }) => {
                state.audit.denied_revision_drifts =
                    state.audit.denied_revision_drifts.saturating_add(1);
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        state.audit.descriptor_acquisitions = state.audit.descriptor_acquisitions.saturating_add(1);
        Ok(file)
    }

    /// Revalidate the complete Open observation set and close binding. The
    /// returned positive and negative vectors are sorted by relative key.
    pub(crate) fn freeze(&self) -> Result<ClosureReport, AuthorityError> {
        let mut state = self.lock_state()?;
        if state.phase == Phase::Frozen {
            return Err(AuthorityError::FreezeAlreadyCompleted);
        }
        #[cfg(test)]
        if let Some(hook) = state.hooks.before_freeze.take() {
            hook();
        }

        let records = state.records.clone();
        for (key, record) in &records {
            state.audit.filesystem_probes = state.audit.filesystem_probes.saturating_add(1);
            match record {
                BoundRecord::Present { revision, .. } => {
                    if let Err(error) = self.reopen_positive(key, *revision, &state) {
                        state.audit.denied_revision_drifts =
                            state.audit.denied_revision_drifts.saturating_add(1);
                        return Err(match error {
                            AuthorityError::RevisionChanged { .. } => error,
                            _ => AuthorityError::RevisionChanged { key: key.clone() },
                        });
                    }
                }
                BoundRecord::Missing {
                    missing_parent,
                    missing_name,
                    ..
                } => {
                    if !self.absence_still_holds(key, missing_parent, missing_name, &state)? {
                        return Err(AuthorityError::NegativeAppeared { key: key.clone() });
                    }
                }
            }
        }
        state.audit.freeze_validations = state.audit.freeze_validations.saturating_add(1);
        state.phase = Phase::Frozen;
        Ok(self.closure_report(&state))
    }

    /// Validate only immutable, Query-required positives. Selection evidence
    /// and every negative observation intentionally remain Open-time evidence.
    pub(crate) fn validate_query(&self) -> Result<(), AuthorityError> {
        let mut state = self.lock_state()?;
        if state.phase != Phase::Frozen {
            return Err(AuthorityError::FreezeRequired);
        }
        let required = state
            .records
            .iter()
            .filter_map(|(key, record)| match record {
                BoundRecord::Present {
                    revision,
                    role: BindingRole::QueryRequired,
                    ..
                } => Some((key.clone(), *revision)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for (key, revision) in required {
            state.audit.filesystem_probes = state.audit.filesystem_probes.saturating_add(1);
            if let Err(error) = self.reopen_positive(&key, revision, &state) {
                state.audit.denied_revision_drifts =
                    state.audit.denied_revision_drifts.saturating_add(1);
                return Err(match error {
                    AuthorityError::RevisionChanged { .. } => error,
                    _ => AuthorityError::RevisionChanged { key },
                });
            }
        }
        state.audit.query_validations = state.audit.query_validations.saturating_add(1);
        Ok(())
    }

    pub(crate) fn audit(&self) -> Result<AuthorityAudit, AuthorityError> {
        Ok(self.lock_state()?.audit.clone())
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, AuthorityState>, AuthorityError> {
        self.state.lock().map_err(|_| AuthorityError::LockPoisoned)
    }

    fn resolve_read_object(
        &self,
        state: &mut AuthorityState,
        object_id: ObjectId,
    ) -> Result<(String, ObjectRevision), AuthorityError> {
        if object_id.authority != self.authority_id {
            state.audit.denied_foreign_ids = state.audit.denied_foreign_ids.saturating_add(1);
            return Err(AuthorityError::ForeignObjectId);
        }
        let Some(key) = state.id_to_key.get(&object_id.sequence).cloned() else {
            state.audit.denied_unknown_ids = state.audit.denied_unknown_ids.saturating_add(1);
            return Err(AuthorityError::UnknownObjectId);
        };
        let Some(BoundRecord::Present { revision, role, .. }) = state.records.get(&key) else {
            state.audit.denied_unknown_ids = state.audit.denied_unknown_ids.saturating_add(1);
            return Err(AuthorityError::UnknownObjectId);
        };
        if state.phase == Phase::Frozen && *role == BindingRole::SelectionOnly {
            state.audit.denied_selection_reads =
                state.audit.denied_selection_reads.saturating_add(1);
            return Err(AuthorityError::SelectionOnlyObject);
        }
        Ok((key, *revision))
    }

    fn reopen_positive(
        &self,
        key: &str,
        expected: ObjectRevision,
        state: &AuthorityState,
    ) -> Result<File, AuthorityError> {
        let validated = ValidatedKey::new(key, self.limits)?;
        let OpenKey::Present { file, revision } = self.open_key(&validated, state)? else {
            return Err(AuthorityError::RevisionChanged {
                key: key.to_owned(),
            });
        };
        if revision != expected {
            return Err(AuthorityError::RevisionChanged {
                key: key.to_owned(),
            });
        }
        Ok(file)
    }

    fn open_key(
        &self,
        key: &ValidatedKey,
        _state: &AuthorityState,
    ) -> Result<OpenKey, AuthorityError> {
        let mut directory =
            self.root_descriptor
                .try_clone()
                .map_err(|source| AuthorityError::Io {
                    operation: "clone table authority descriptor",
                    key: Some(key.as_str().to_owned()),
                    source,
                })?;
        let mut traversed = Vec::new();
        for (index, component) in key.components.iter().enumerate() {
            let final_component = index + 1 == key.components.len();
            let flags = if final_component {
                libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC
            } else {
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC
            };
            let opened = match openat_file(&directory, component, flags) {
                Ok(opened) => opened,
                Err(source) if source.raw_os_error() == Some(libc::ENOENT) => {
                    return Ok(OpenKey::Missing {
                        missing_parent: traversed.join("/"),
                        missing_name: component.clone(),
                    });
                }
                Err(source) => {
                    return Err(AuthorityError::Io {
                        operation: "open descriptor-relative object",
                        key: Some(key.as_str().to_owned()),
                        source,
                    });
                }
            };
            if final_component {
                let revision = revision_for_key(&opened, key.as_str())?;
                return Ok(OpenKey::Present {
                    file: opened,
                    revision,
                });
            }
            let metadata = opened.metadata().map_err(|source| AuthorityError::Io {
                operation: "inspect descriptor-relative ancestor",
                key: Some(key.as_str().to_owned()),
                source,
            })?;
            if !metadata.file_type().is_dir() {
                return Err(AuthorityError::Io {
                    operation: "open descriptor-relative ancestor",
                    key: Some(key.as_str().to_owned()),
                    source: io::Error::new(io::ErrorKind::NotADirectory, "not a directory"),
                });
            }
            traversed.push(component.clone());
            directory = opened;
            #[cfg(test)]
            if let Some(hook) = &_state.hooks.after_directory_open {
                hook(&traversed.join("/"));
            }
        }
        unreachable!("validated keys always contain at least one component")
    }

    fn absence_still_holds(
        &self,
        key: &str,
        parent: &str,
        name: &str,
        _state: &AuthorityState,
    ) -> Result<bool, AuthorityError> {
        let mut directory =
            self.root_descriptor
                .try_clone()
                .map_err(|source| AuthorityError::Io {
                    operation: "clone table authority descriptor",
                    key: Some(key.to_owned()),
                    source,
                })?;
        #[cfg(test)]
        let mut traversed = Vec::new();
        if !parent.is_empty() {
            let parent_key = ValidatedKey::new(parent, self.limits)?;
            for component in parent_key.components {
                match openat_file(
                    &directory,
                    &component,
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                ) {
                    Ok(opened) => {
                        #[cfg(test)]
                        traversed.push(component);
                        directory = opened;
                        #[cfg(test)]
                        if let Some(hook) = &_state.hooks.after_directory_open {
                            hook(&traversed.join("/"));
                        }
                    }
                    Err(source) if source.raw_os_error() == Some(libc::ENOENT) => return Ok(true),
                    Err(source) => {
                        return Err(AuthorityError::Io {
                            operation: "revalidate absent object parent",
                            key: Some(key.to_owned()),
                            source,
                        });
                    }
                }
            }
        }
        let name = CString::new(name.as_bytes()).expect("validated component has no NUL");
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        let result = unsafe {
            libc::fstatat(
                directory.as_raw_fd(),
                name.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if result == 0 {
            return Ok(false);
        }
        let source = io::Error::last_os_error();
        if source.raw_os_error() == Some(libc::ENOENT) {
            Ok(true)
        } else {
            Err(AuthorityError::Io {
                operation: "revalidate absent object",
                key: Some(key.to_owned()),
                source,
            })
        }
    }

    fn closure_report(&self, state: &AuthorityState) -> ClosureReport {
        let mut positives = Vec::new();
        let mut negatives = Vec::new();
        for (key, record) in &state.records {
            match record {
                BoundRecord::Present {
                    object_id,
                    revision,
                    role,
                } => positives.push(ClosurePositive {
                    key: key.clone(),
                    object_id: *object_id,
                    revision: *revision,
                    role: *role,
                }),
                BoundRecord::Missing {
                    observation_id,
                    missing_parent,
                    missing_name,
                } => negatives.push(ClosureNegative {
                    key: key.clone(),
                    observation_id: *observation_id,
                    missing_parent: missing_parent.clone(),
                    missing_name: missing_name.clone(),
                }),
            }
        }
        let digest = closure_digest(&positives, &negatives);
        ClosureReport {
            authority_id: format!("auth_{:016x}", self.authority_id),
            positives,
            negatives,
            audit: state.audit.clone(),
            digest,
        }
    }

    #[cfg(test)]
    fn set_before_freeze_hook(&self, hook: BeforeFreezeHook) {
        self.state.lock().unwrap().hooks.before_freeze = Some(hook);
    }

    #[cfg(test)]
    fn set_after_directory_open_hook(&self, hook: DirectoryOpenHook) {
        self.state.lock().unwrap().hooks.after_directory_open = Some(hook);
    }
}

enum OpenKey {
    Present {
        file: File,
        revision: ObjectRevision,
    },
    Missing {
        missing_parent: String,
        missing_name: String,
    },
}

struct ValidatedKey {
    original: String,
    components: Vec<String>,
}

impl ValidatedKey {
    fn new(key: &str, limits: AuthorityLimits) -> Result<Self, AuthorityError> {
        if key.is_empty() {
            return Err(AuthorityError::InvalidKey {
                reason: "empty key",
            });
        }
        if key.len() > limits.max_key_bytes {
            return Err(AuthorityError::InvalidKey {
                reason: "key exceeds byte limit",
            });
        }
        if key.starts_with('/') {
            return Err(AuthorityError::InvalidKey {
                reason: "absolute key",
            });
        }
        if key.contains('\\') {
            return Err(AuthorityError::InvalidKey {
                reason: "backslash is forbidden",
            });
        }
        if key.chars().any(char::is_control) {
            return Err(AuthorityError::InvalidKey {
                reason: "control character is forbidden",
            });
        }
        let components = key
            .split('/')
            .map(|component| {
                if component.is_empty() {
                    return Err(AuthorityError::InvalidKey {
                        reason: "empty component",
                    });
                }
                if component == "." || component == ".." {
                    return Err(AuthorityError::InvalidKey {
                        reason: "dot component",
                    });
                }
                if component.len() > limits.max_component_bytes {
                    return Err(AuthorityError::InvalidKey {
                        reason: "component exceeds byte limit",
                    });
                }
                Ok(component.to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            original: key.to_owned(),
            components,
        })
    }

    fn as_str(&self) -> &str {
        &self.original
    }

    fn into_string(self) -> String {
        self.original
    }
}

fn validate_limits(limits: AuthorityLimits) -> Result<(), AuthorityError> {
    if limits.max_key_bytes == 0 {
        return Err(AuthorityError::InvalidLimits("zero key byte limit"));
    }
    if limits.max_component_bytes == 0 || limits.max_component_bytes > limits.max_key_bytes {
        return Err(AuthorityError::InvalidLimits(
            "component limit must fit within key limit",
        ));
    }
    if limits.max_objects == 0 {
        return Err(AuthorityError::InvalidLimits("zero object limit"));
    }
    if limits.max_range_bytes == 0 || limits.max_range_bytes > limits.max_read_bytes {
        return Err(AuthorityError::InvalidLimits(
            "range limit must fit within total read limit",
        ));
    }
    if limits.max_read_calls == 0 {
        return Err(AuthorityError::InvalidLimits("zero read call limit"));
    }
    Ok(())
}

fn revision_for_key(file: &File, key: &str) -> Result<ObjectRevision, AuthorityError> {
    let metadata = file.metadata().map_err(|source| AuthorityError::Io {
        operation: "inspect object descriptor",
        key: Some(key.to_owned()),
        source,
    })?;
    ObjectRevision::from_metadata(&metadata)
}

fn openat_file(directory: &File, name: &str, flags: libc::c_int) -> io::Result<File> {
    let name = CString::new(name.as_bytes()).expect("validated component has no NUL");
    let descriptor = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags, 0) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

fn open_absolute_directory_no_follow(path: &Path) -> Result<File, AuthorityError> {
    if !path.is_absolute() {
        return Err(AuthorityError::Io {
            operation: "open canonical table authority",
            key: None,
            source: io::Error::new(io::ErrorKind::InvalidInput, "path is not absolute"),
        });
    }
    let root_name = CString::new("/").expect("literal has no NUL");
    let descriptor = unsafe {
        libc::open(
            root_name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if descriptor < 0 {
        return Err(AuthorityError::Io {
            operation: "open filesystem root",
            key: None,
            source: io::Error::last_os_error(),
        });
    }
    let mut directory = unsafe { File::from_raw_fd(descriptor) };
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                directory = openat_os_file(
                    &directory,
                    name,
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
                .map_err(|source| AuthorityError::Io {
                    operation: "open canonical table authority component",
                    key: None,
                    source,
                })?;
            }
            _ => {
                return Err(AuthorityError::Io {
                    operation: "open canonical table authority",
                    key: None,
                    source: io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "canonical path contains a non-normal component",
                    ),
                });
            }
        }
    }
    Ok(directory)
}

fn openat_os_file(directory: &File, name: &OsStr, flags: libc::c_int) -> io::Result<File> {
    let name = CString::new(name.as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let descriptor = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags, 0) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

fn closure_digest(positives: &[ClosurePositive], negatives: &[ClosureNegative]) -> String {
    let mut digest = Sha256::new();
    digest.update(b"prisena-paimon-local-closure-v1\0");
    for positive in positives {
        digest.update(b"P");
        digest_string(&mut digest, &positive.key);
        digest.update([positive.role.digest_tag()]);
        positive.revision.write_digest(&mut digest);
    }
    for negative in negatives {
        digest.update(b"N");
        digest_string(&mut digest, &negative.key);
        digest_string(&mut digest, &negative.missing_parent);
        digest_string(&mut digest, &negative.missing_name);
    }
    format!("sha256:{:x}", digest.finalize())
}

fn digest_string(digest: &mut Sha256, value: &str) {
    digest.update((value.len() as u64).to_be_bytes());
    digest.update(value.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "prisena-table-authority-{label}-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn authority(root: &TestDirectory) -> TableAuthority {
        TableAuthority::open(root.path(), AuthorityLimits::default()).unwrap()
    }

    fn present_id(binding: ObjectBinding) -> ObjectId {
        let ObjectBinding::Present { object_id, .. } = binding else {
            panic!("expected a present binding");
        };
        object_id
    }

    #[test]
    fn relative_keys_reject_absolute_traversal_empty_backslash_control_and_bounds() {
        let root = TestDirectory::new("keys");
        let authority = authority(&root);
        for key in [
            "",
            "/snapshot/1",
            ".",
            "..",
            "snapshot/./1",
            "snapshot/../1",
            "snapshot//1",
            "snapshot/1/",
            "snapshot\\1",
            "snapshot/\n1",
            "snapshot/\u{0085}1",
        ] {
            assert!(matches!(
                authority.bind_key(key, BindingRole::QueryRequired),
                Err(AuthorityError::InvalidKey { .. })
            ));
        }
        let tiny = AuthorityLimits {
            max_key_bytes: 4,
            max_component_bytes: 3,
            ..AuthorityLimits::default()
        };
        let bounded = TableAuthority::open(root.path(), tiny).unwrap();
        assert!(
            bounded
                .bind_key("long", BindingRole::QueryRequired)
                .is_err()
        );
        assert!(
            bounded
                .bind_key("abc/d", BindingRole::QueryRequired)
                .is_err()
        );
    }

    #[test]
    fn intermediate_and_final_symlinks_are_errors() {
        let root = TestDirectory::new("symlinks");
        let outside = TestDirectory::new("outside");
        fs::write(outside.path().join("object"), b"outside").unwrap();
        symlink(outside.path(), root.path().join("linked-directory")).unwrap();
        symlink(
            outside.path().join("object"),
            root.path().join("linked-object"),
        )
        .unwrap();
        let authority = authority(&root);
        assert!(matches!(
            authority.bind_key("linked-directory/object", BindingRole::QueryRequired),
            Err(AuthorityError::Io { .. })
        ));
        assert!(matches!(
            authority.bind_key("linked-object", BindingRole::QueryRequired),
            Err(AuthorityError::Io { .. })
        ));
    }

    #[test]
    fn opened_ancestor_descriptor_contains_a_directory_swap() {
        let root = TestDirectory::new("directory-swap");
        let outside = TestDirectory::new("directory-swap-outside");
        fs::create_dir(root.path().join("victim")).unwrap();
        fs::write(root.path().join("victim/object"), b"contained").unwrap();
        fs::write(outside.path().join("object"), b"outside!!").unwrap();
        let authority = authority(&root);
        let armed = Arc::new(AtomicBool::new(false));
        let swapped = Arc::new(AtomicBool::new(false));
        let hook_root = root.path().to_path_buf();
        let hook_outside = outside.path().to_path_buf();
        let hook_armed = Arc::clone(&armed);
        let hook_swapped = Arc::clone(&swapped);
        authority.set_after_directory_open_hook(Arc::new(move |relative| {
            if relative == "victim"
                && hook_armed.load(Ordering::SeqCst)
                && !hook_swapped.swap(true, Ordering::SeqCst)
            {
                fs::rename(hook_root.join("victim"), hook_root.join("victim-parked")).unwrap();
                symlink(&hook_outside, hook_root.join("victim")).unwrap();
            }
        }));
        let object_id = present_id(
            authority
                .bind_key("victim/object", BindingRole::QueryRequired)
                .unwrap(),
        );
        armed.store(true, Ordering::SeqCst);
        assert_eq!(authority.read_range(object_id, 0, 9).unwrap(), b"contained");
        assert!(swapped.load(Ordering::SeqCst));
    }

    #[test]
    fn fifo_and_directory_are_not_regular_objects() {
        let root = TestDirectory::new("nonregular");
        fs::create_dir(root.path().join("directory")).unwrap();
        let fifo = root.path().join("fifo");
        let fifo_name = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo_name.as_ptr(), 0o600) }, 0);
        let authority = authority(&root);
        assert!(matches!(
            authority.bind_key("directory", BindingRole::QueryRequired),
            Err(AuthorityError::NonRegularObject)
        ));
        assert!(matches!(
            authority.bind_key("fifo", BindingRole::QueryRequired),
            Err(AuthorityError::NonRegularObject)
        ));
    }

    #[test]
    fn freeze_rejects_positive_replacement() {
        let root = TestDirectory::new("positive-replacement");
        fs::write(root.path().join("manifest"), b"first").unwrap();
        let authority = authority(&root);
        authority
            .bind_key("manifest", BindingRole::QueryRequired)
            .unwrap();
        let hook_root = root.path().to_path_buf();
        authority.set_before_freeze_hook(Arc::new(move || {
            fs::rename(hook_root.join("manifest"), hook_root.join("manifest-old")).unwrap();
            fs::write(hook_root.join("manifest"), b"second").unwrap();
        }));
        assert!(matches!(
            authority.freeze(),
            Err(AuthorityError::RevisionChanged { .. })
        ));
    }

    #[test]
    fn freeze_rejects_a_negative_that_appears() {
        let root = TestDirectory::new("negative-appearance");
        let authority = authority(&root);
        assert!(matches!(
            authority
                .bind_key("snapshot/optional", BindingRole::QueryRequired)
                .unwrap(),
            ObjectBinding::Missing { .. }
        ));
        let hook_root = root.path().to_path_buf();
        authority.set_before_freeze_hook(Arc::new(move || {
            fs::create_dir(hook_root.join("snapshot")).unwrap();
        }));
        assert!(matches!(
            authority.freeze(),
            Err(AuthorityError::NegativeAppeared { .. })
        ));
    }

    #[test]
    fn post_freeze_negative_and_n_plus_one_appearances_are_not_adopted() {
        let root = TestDirectory::new("frozen-negative");
        fs::write(root.path().join("data"), b"fixed").unwrap();
        let authority = authority(&root);
        authority
            .bind_key("data", BindingRole::QueryRequired)
            .unwrap();
        assert!(matches!(
            authority
                .bind_key("optional", BindingRole::QueryRequired)
                .unwrap(),
            ObjectBinding::Missing { .. }
        ));
        authority.freeze().unwrap();
        fs::write(root.path().join("optional"), b"late").unwrap();
        fs::write(root.path().join("n-plus-one"), b"late").unwrap();
        let probes = authority.audit().unwrap().filesystem_probes;
        authority.validate_query().unwrap();
        assert!(matches!(
            authority.bind_key("n-plus-one", BindingRole::QueryRequired),
            Err(AuthorityError::BindingClosed)
        ));
        assert_eq!(
            authority.audit().unwrap().filesystem_probes,
            probes + 1,
            "only Query-required data was probed; the frozen bind did no I/O"
        );
    }

    #[test]
    fn object_ids_reject_other_authorities_unknown_sequences_and_stale_revisions() {
        let first_root = TestDirectory::new("first-id");
        let second_root = TestDirectory::new("second-id");
        fs::write(first_root.path().join("object"), b"first").unwrap();
        fs::write(second_root.path().join("object"), b"second").unwrap();
        let first = authority(&first_root);
        let second = authority(&second_root);
        let first_id = present_id(
            first
                .bind_key("object", BindingRole::QueryRequired)
                .unwrap(),
        );
        second
            .bind_key("object", BindingRole::QueryRequired)
            .unwrap();
        assert!(matches!(
            second.read_range(first_id, 0, 1),
            Err(AuthorityError::ForeignObjectId)
        ));
        let unknown = ObjectId {
            authority: first.authority_id,
            sequence: 999,
        };
        assert!(matches!(
            first.read_range(unknown, 0, 1),
            Err(AuthorityError::UnknownObjectId)
        ));
        fs::rename(
            first_root.path().join("object"),
            first_root.path().join("object-old"),
        )
        .unwrap();
        fs::write(first_root.path().join("object"), b"newer").unwrap();
        assert!(matches!(
            first.read_range(first_id, 0, 1),
            Err(AuthorityError::RevisionChanged { .. })
        ));
    }

    #[test]
    fn range_arithmetic_overflow_is_rejected_before_io() {
        let root = TestDirectory::new("range-overflow");
        fs::write(root.path().join("object"), b"fixed").unwrap();
        let authority = authority(&root);
        let object_id = present_id(
            authority
                .bind_key("object", BindingRole::QueryRequired)
                .unwrap(),
        );
        let probes = authority.audit().unwrap().filesystem_probes;
        assert!(matches!(
            authority.read_range(object_id, u64::MAX, 2),
            Err(AuthorityError::RangeOverflow)
        ));
        assert_eq!(authority.audit().unwrap().filesystem_probes, probes);
    }
    #[test]
    fn failed_short_and_drift_reads_settle_once_and_consume_attempt_cap() {
        for scenario in ["eio", "short-drift", "post-drift"] {
            let root = TestDirectory::new(scenario);
            let path = root.path().join("object");
            fs::write(&path, b"12345678").unwrap();
            let limits = AuthorityLimits {
                max_read_calls: 1,
                ..AuthorityLimits::default()
            };
            let authority = TableAuthority::open(root.path(), limits).unwrap();
            let id = present_id(
                authority
                    .bind_key("object", BindingRole::QueryRequired)
                    .unwrap(),
            );
            let mut calls = 0;
            let result = authority.read_range_with_io(id, 0, 8, |file, buffer, offset| {
                calls += 1;
                if scenario == "eio" && calls == 2 {
                    return Err(io::Error::other("injected EIO"));
                }
                let size = if calls == 1 && scenario != "post-drift" {
                    2
                } else {
                    buffer.len()
                };
                let read = file.read_at(&mut buffer[..size], offset)?;
                if calls == 1 && scenario != "eio" {
                    fs::OpenOptions::new()
                        .write(true)
                        .open(&path)?
                        .set_len(if scenario == "short-drift" { 2 } else { 9 })?;
                }
                Ok(read)
            });
            assert!(result.is_err(), "{scenario}");
            let audit = authority.audit().unwrap();
            assert_eq!(audit.range_reads, 1);
            assert_eq!(audit.range_requested_bytes, 8);
            assert_eq!(
                audit.range_bytes,
                if scenario == "post-drift" { 8 } else { 2 }
            );
            assert_eq!(audit.range_failed_reads, 1);
            assert_eq!(audit.range_short_reads, u64::from(scenario != "post-drift"));
            if scenario != "eio" {
                assert!(matches!(
                    result,
                    Err(AuthorityError::RevisionChanged { .. })
                ));
                assert_eq!(audit.denied_revision_drifts, 1);
            }
            assert!(matches!(
                authority.read_range(id, 0, 1),
                Err(AuthorityError::ReadBudgetExceeded)
            ));
            assert_eq!(authority.audit().unwrap(), audit);
        }
    }
    #[test]
    fn partial_syscalls_can_complete_and_unreceived_reservation_is_released() {
        let root = TestDirectory::new("partial-settlement");
        fs::write(root.path().join("object"), b"12345678").unwrap();
        let limits = AuthorityLimits {
            max_read_calls: 2,
            max_read_bytes: 10,
            max_range_bytes: 8,
            ..AuthorityLimits::default()
        };
        let authority = TableAuthority::open(root.path(), limits).unwrap();
        let id = present_id(
            authority
                .bind_key("object", BindingRole::QueryRequired)
                .unwrap(),
        );
        let mut calls = 0;
        assert!(
            authority
                .read_range_with_io(id, 0, 8, |file, buffer, offset| {
                    calls += 1;
                    if calls == 2 {
                        Err(io::Error::other("injected"))
                    } else {
                        file.read_at(&mut buffer[..2], offset)
                    }
                })
                .is_err()
        );
        let bytes = authority
            .read_range_with_io(id, 0, 8, |file, buffer, offset| {
                let length = buffer.len().min(2);
                file.read_at(&mut buffer[..length], offset)
            })
            .unwrap();
        assert_eq!(bytes, b"12345678");
        let audit = authority.audit().unwrap();
        assert_eq!(
            (
                audit.range_reads,
                audit.range_requested_bytes,
                audit.range_bytes,
                audit.range_failed_reads,
                audit.range_short_reads
            ),
            (2, 16, 10, 1, 2)
        );
    }

    #[test]
    fn acquired_descriptor_is_read_only_and_revision_bound() {
        let root = TestDirectory::new("read-only-descriptor");
        fs::write(root.path().join("object"), b"fixed").unwrap();
        let authority = authority(&root);
        let object_id = present_id(
            authority
                .bind_key("object", BindingRole::QueryRequired)
                .unwrap(),
        );
        let descriptor = authority.acquire_fd(object_id).unwrap();
        let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(flags & libc::O_ACCMODE, libc::O_RDONLY);
        assert_eq!(descriptor.metadata().unwrap().len(), 5);
    }
    #[test]
    fn freeze_retires_query_required_descriptor_grants_but_keeps_range_reads() {
        let root = TestDirectory::new("retired-fd");
        fs::write(root.path().join("object"), b"read-only").unwrap();
        let authority = authority(&root);
        let id = present_id(
            authority
                .bind_key("object", BindingRole::QueryRequired)
                .unwrap(),
        );
        drop(authority.acquire_fd(id).unwrap());
        authority.freeze().unwrap();
        let before = authority.audit().unwrap();
        assert!(matches!(
            authority.acquire_fd(id),
            Err(AuthorityError::BindingClosed)
        ));
        let after = authority.audit().unwrap();
        assert_eq!(
            after.descriptor_acquisitions,
            before.descriptor_acquisitions
        );
        assert_eq!(after.filesystem_probes, before.filesystem_probes);
        assert_eq!(
            after.denied_closed_bindings,
            before.denied_closed_bindings + 1
        );
        assert_eq!(authority.read_range(id, 0, 4).unwrap(), b"read");
    }

    #[test]
    fn freeze_revalidates_selection_only_latest() {
        let root = TestDirectory::new("selection-freeze");
        fs::create_dir(root.path().join("snapshot")).unwrap();
        fs::write(root.path().join("snapshot/LATEST"), b"1").unwrap();
        let authority = authority(&root);
        authority
            .bind_key("snapshot/LATEST", BindingRole::SelectionOnly)
            .unwrap();
        let hook_root = root.path().to_path_buf();
        authority.set_before_freeze_hook(Arc::new(move || {
            fs::rename(
                hook_root.join("snapshot/LATEST"),
                hook_root.join("snapshot/LATEST-old"),
            )
            .unwrap();
            fs::write(hook_root.join("snapshot/LATEST"), b"2").unwrap();
        }));
        assert!(matches!(
            authority.freeze(),
            Err(AuthorityError::RevisionChanged { .. })
        ));
    }

    #[test]
    fn selection_only_latest_is_checked_at_freeze_then_excluded_from_query() {
        let root = TestDirectory::new("selection-only");
        fs::create_dir(root.path().join("snapshot")).unwrap();
        fs::write(root.path().join("snapshot/LATEST"), b"1").unwrap();
        fs::write(root.path().join("snapshot/snapshot-1"), b"immutable").unwrap();
        let authority = authority(&root);
        let latest_id = present_id(
            authority
                .bind_key("snapshot/LATEST", BindingRole::SelectionOnly)
                .unwrap(),
        );
        let required_id = present_id(
            authority
                .bind_key("snapshot/snapshot-1", BindingRole::QueryRequired)
                .unwrap(),
        );
        authority.freeze().unwrap();
        fs::write(root.path().join("snapshot/LATEST"), b"2").unwrap();
        authority.validate_query().unwrap();
        assert!(matches!(
            authority.read_range(latest_id, 0, 1),
            Err(AuthorityError::SelectionOnlyObject)
        ));
        fs::rename(
            root.path().join("snapshot/snapshot-1"),
            root.path().join("snapshot/snapshot-1-old"),
        )
        .unwrap();
        fs::write(root.path().join("snapshot/snapshot-1"), b"changed").unwrap();
        assert!(matches!(
            authority.validate_query(),
            Err(AuthorityError::RevisionChanged { .. })
        ));
        assert!(matches!(
            authority.read_range(required_id, 0, 1),
            Err(AuthorityError::RevisionChanged { .. })
        ));
    }

    #[test]
    fn debug_and_closure_projections_never_contain_the_absolute_root() {
        let root = TestDirectory::new("secret-root-spelling");
        fs::write(root.path().join("object"), b"fixed").unwrap();
        let authority = authority(&root);
        let binding = authority
            .bind_key("object", BindingRole::QueryRequired)
            .unwrap();
        let ObjectBinding::Present { object_id, .. } = binding else {
            unreachable!();
        };
        let parsed = ObjectId::from_token(&object_id.token()).unwrap();
        assert_eq!(parsed, object_id);
        let authority_debug = format!("{authority:?}");
        let report = authority.freeze().unwrap();
        let report_debug = format!("{report:?}");
        let root_spelling = root.path().to_string_lossy();
        assert!(!authority_debug.contains(root_spelling.as_ref()));
        assert!(!report_debug.contains(root_spelling.as_ref()));
        assert!(report.digest.starts_with("sha256:"));
        assert_eq!(report.digest.len(), "sha256:".len() + 64);
    }

    #[test]
    fn closure_order_and_digest_are_stable_across_binding_order_and_authority_id() {
        let root = TestDirectory::new("stable-closure");
        fs::write(root.path().join("alpha"), b"a").unwrap();
        fs::write(root.path().join("zeta"), b"z").unwrap();
        let first = authority(&root);
        first.bind_key("zeta", BindingRole::QueryRequired).unwrap();
        first
            .bind_key("missing-zeta", BindingRole::QueryRequired)
            .unwrap();
        first.bind_key("alpha", BindingRole::SelectionOnly).unwrap();
        first
            .bind_key("missing-alpha", BindingRole::QueryRequired)
            .unwrap();
        let first_report = first.freeze().unwrap();

        let second = authority(&root);
        second
            .bind_key("missing-alpha", BindingRole::QueryRequired)
            .unwrap();
        second
            .bind_key("alpha", BindingRole::SelectionOnly)
            .unwrap();
        second
            .bind_key("missing-zeta", BindingRole::QueryRequired)
            .unwrap();
        second.bind_key("zeta", BindingRole::QueryRequired).unwrap();
        let second_report = second.freeze().unwrap();

        assert_eq!(
            first_report
                .positives
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
        assert_eq!(
            first_report
                .negatives
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["missing-alpha", "missing-zeta"]
        );
        assert_ne!(first_report.authority_id, second_report.authority_id);
        assert_eq!(first_report.digest, second_report.digest);
    }

    #[test]
    fn empty_closure_digest_has_the_known_domain_separated_value() {
        // Independently checked with hashlib over a NUL byte, not the two
        // printable characters backslash and zero.
        assert_eq!(
            closure_digest(&[], &[]),
            "sha256:db75e6df1b3723774268a03d09dd5ebb16828dbc13da479898fa6fe0713d050d"
        );
    }
}
