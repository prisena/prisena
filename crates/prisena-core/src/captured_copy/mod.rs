//! Host-captured copies of SFTP and FTPS files (WP12, ADR-0242).
//!
//! ADR-0242 qualifies one read profile for SFTP and FTPS, the explicit
//! captured copy (item 1): the Host transfers one regular file once,
//! sequentially, into a local copy whose lifetime is bounded by its Session.
//! Open, Preview, Page detail, Page bytes and read-only SQL then read only
//! that copy, through the Worker's existing local descriptor path.
//!
//! This module is the protocol-neutral capture kernel. It holds no protocol
//! code and changes no Browser contract: a capture is a separate Host
//! operation, never a `NamespaceWork`, and the Host moves and hashes the
//! bytes without parsing them (item 2). One capture runs as follows.
//!
//! 1. The caller (WP12f) holds the capture's concurrency reservation and one
//!    of the Binding's operation permits, then builds the `CaptureRequest`
//!    that freezes the retained capture authority (Connection, Revision,
//!    Binding and trust epoch, Mount, target, protocol, limits; items 1, 3
//!    and 7), and derives the `CaptureAuthority` and `CaptureAdmission` from
//!    it. A request without a confirmed pin is refused.
//! 2. `CaptureTransport::prepare` admits the request locally and takes the
//!    original Binding's material once. It does no network I/O (item 3).
//! 3. Unless a stop arrived meanwhile, `CaptureOperation::run` debits the
//!    capture's one foreground connection attempt, connects with the
//!    confirmed pin and observes the file. Its observation is admitted before
//!    any data byte is read; every byte then goes through the `CaptureSink`,
//!    the SFTP handle is revalidated once per interval, and the file is
//!    observed again (items 3, 4 and 7).
//! 4. `CaptureOperation::finish` settles the connection under cleanup
//!    tickets, within one grace period after the run ended. Work that has not
//!    exited, an overrun or an unfinished ticket stays paid (item 8).
//! 5. `capture` seals a completed transfer into a `CapturedCopy`: the content
//!    and its non-secret `CaptureWitness`. The copy's `sha256:<hex>` is the
//!    Session's Revision (items 4 and 5). A stop refuses a late completion.
//!
//! The wall bounds prepare and run alike. A stop takes effect locally at
//! once: no attempt or data connection is admitted and no byte accepted
//! after it.
//!
//! The process side (WP12a):
//! - `CaptureStore` keeps the copies in one directory of this user, mode
//!   0700, under the process's private `$TMPDIR` (ownership proven by uid);
//!   each `CaptureFile` is unlinked before any byte is written (item 6).
//! - `CaptureQuota` bounds concurrency (two per process, one per Binding),
//!   the live copies (2 GiB) and the volume's free space (2 GiB floor),
//!   refusing a capture with no room before its attempt and reserving each
//!   copy at admission (item 7).
//! - `CaptureKernel` runs captures on the dedicated `CaptureRuntime` (two
//!   threads, a bounded blocking pool for staging, the one-deep write queue
//!   and the seal), pays each capture's envelope into the Browser scheduler,
//!   debits its attempt through `SchedulerAttempts`, and retains quarantined
//!   work and still-running copy writes there with the capture's slot (items
//!   3, 7 and 8).
//! - `CaptureLimits::from_policy` and `QuotaLimits::from_policy` read the D8
//!   proposals of `policy::captured_copy`.
//!
//! The SFTP (WP12b) and FTPS (WP12c) transports implement the seams;
//! `tests_support` provides an in-memory fake transport and a harness for
//! their tests. Nothing outside tests calls this module yet: WP12f opens the
//! store, builds the kernel and delivers the copies, and before dropping the
//! kernel stops every capture and awaits its settlement.

// The kernel lands before its first non-test caller (WP12f removes this
// allowance); test builds still report dead code.
#![cfg_attr(not(test), allow(dead_code))]

mod delivery;
mod failure;
mod provenance;
mod quota;
mod runtime;
mod sink;
mod store;
mod transport;
mod witness;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod runtime_tests;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod tests;

use std::fmt;
use std::time::Duration;

use crate::workspace_browser::contract::{BindingRevision, CleanupLimits, OperationId};
use crate::workspace_browser::wire::BrowserModifiedTime;

// The seam WP12b, WP12c and WP12f build on; until they land only tests use it.
#[allow(unused_imports)]
pub(crate) use self::{
    failure::{
        AdmissionRefusal, AuthorityRefusal, CAPTURE_FAILURE_SUBJECT, CaptureDetail, CaptureFailure,
        CaptureFailureCode, ObservedField, RequestRefusal, SinkRefusal,
    },
    quota::{CaptureQuota, CaptureSlot, QuotaLease, QuotaLimits, QuotaUsage},
    runtime::{CaptureKernel, CaptureReport, CaptureRuntime, CaptureTask, SchedulerAttempts},
    sink::{
        CaptureAdmission, CaptureProgress, CaptureProgressReport, CaptureSink, CapturedContent,
        LengthExpectation, PENDING_CHUNK_OVERHEAD_BYTES,
    },
    store::{CaptureFile, CaptureStore, STORE_DIRECTORY_NAME, SealedCopy},
    transport::{
        CaptureAuthority, CaptureControl, CaptureEnd, CaptureOperation, CaptureOutcome,
        CaptureResources, CaptureSettlement, CaptureTransferred, CaptureTransport, CleanupFaults,
        ConnectionAttempts, capture,
    },
    witness::{
        CaptureCheck, CaptureChecks, CaptureCounters, CaptureObservation, CaptureWitness,
        CapturedCopy, LengthBasis, ListingComparison, ObservedFacts, ObservedKind, ObservedSize,
        ObservedUnique, SizeBasis, UniqueCheck,
    },
};
// WP12d's delivery seam: what `DelegatedSource::captured_copy` consumes and
// asks, and the one witness-to-provenance path.
#[allow(unused_imports)]
pub(crate) use self::{
    delivery::{
        CaptureAuthorityOracle, CaptureAuthorityState, CapturedCopyDelivery,
        CapturedCopyDeliveryFence,
    },
    provenance::{
        CHECK_SOURCES, contract_checks, contract_protocol, provenance_of_sealed,
        representable_before_transfer,
    },
};

/// The in-memory fake transport and harness WP12b, WP12c and WP12f test with.
#[cfg(test)]
pub(crate) mod tests_support {
    #[allow(unused_imports)]
    pub(crate) use super::fake::{
        CountedAttempts, FakeCapture, FakeChange, FakeEvent, FakeRemote, FakeScript, FakeSize,
        FakeStop, FakeTransport, Harness, ManualClock, RecordedProgress, test_binding, test_clock,
        test_limits, test_request,
    };
}

// The structural bounds below are D8 proposals, adopted under the owner's
// 2026-10-31 delegation (ADR-0242); WP-P measurement may revise them.

/// Largest raw server path a capture names: the Mount path, the path relative
/// to it and their join. It equals the SFTP and FTPS Drivers' locator bound.
pub(crate) const MAX_CAPTURE_PATH_BYTES: usize = 4096;

/// Largest Connection, Revision, Binding or Mount identifier a request keeps.
pub(crate) const MAX_CAPTURE_ID_BYTES: usize = 256;

/// Largest endpoint display a request and its witness keep
/// (`sftp://host:port` or `ftps://host:port`): the contract's bound, so a
/// request's display is always one a delivered copy can state.
pub(crate) const MAX_CAPTURE_ENDPOINT_BYTES: usize =
    prisena_format_plugin_contract::captured_copy::MAX_CAPTURED_COPY_ENDPOINT_DISPLAY_BYTES;

/// The two protocols with a qualified captured-copy profile (ADR-0242 item 1:
/// `sftp-captured-copy-v1` and `ftps-captured-copy-v1`). No other source has
/// a capture path; live remote range reading is not qualified for either.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum CaptureProtocol {
    Sftp,
    Ftps,
}

impl CaptureProtocol {
    /// The scheme of the original Binding's endpoint display, which never
    /// names a user (`sftp://host:port`, `ftps://host:port`): the contract's.
    pub(crate) const fn scheme(self) -> &'static str {
        provenance::contract_protocol(self).scheme()
    }

    /// Data connections one capture may open, and a successful one opens
    /// (ADR-0242 item 7): SFTP reads over its one SSH channel; FTPS opens
    /// exactly one, admitted through `CaptureAuthority::admit_data_connection`.
    pub(crate) const fn data_connections(self) -> u32 {
        match self {
            Self::Sftp => 0,
            Self::Ftps => 1,
        }
    }
}

/// The one regular file a capture reads (ADR-0242 item 1): the Mount's
/// absolute server path and the file's path relative to it, as raw bytes that
/// are never reconstructed from display text.
///
/// Invariants, checked before anything is allocated:
/// - the Mount path starts with `/` and is `/` or a sequence of `/`-separated
///   components, none empty, `.` or `..`;
/// - the relative path is one or more such components, without a leading `/`;
/// - neither holds NUL, and their join (`locator`) is at most
///   `MAX_CAPTURE_PATH_BYTES`.
///
/// This gives no containment claim: SFTP `OPEN` follows symlinks and FTP has
/// only string paths, as for browsing (ADR-0242 research §6.4). Transports
/// refuse further bytes their protocol cannot carry (FTP: CR and LF).
#[derive(Clone, Eq, PartialEq, Hash)]
pub(crate) struct CaptureTarget {
    mount_path: Vec<u8>,
    relative_path: Vec<u8>,
    locator: Vec<u8>,
}

impl CaptureTarget {
    pub(crate) fn new(mount_path: &[u8], relative_path: &[u8]) -> Result<Self, CaptureFailure> {
        let refused = |reason| CaptureFailure::request(CaptureFailureCode::UnsupportedPath, reason);
        let mount_ok = mount_path.first() == Some(&b'/')
            && (mount_path == b"/" || components_ok(&mount_path[1..]));
        if !mount_ok || mount_path.len() > MAX_CAPTURE_PATH_BYTES {
            return Err(refused(RequestRefusal::MountPath));
        }
        if relative_path.first() == Some(&b'/')
            || relative_path.len() > MAX_CAPTURE_PATH_BYTES
            || !components_ok(relative_path)
        {
            return Err(refused(RequestRefusal::RelativePath));
        }
        let separator = usize::from(mount_path != b"/");
        let length = mount_path
            .len()
            .checked_add(separator)
            .and_then(|length| length.checked_add(relative_path.len()))
            .filter(|length| *length <= MAX_CAPTURE_PATH_BYTES)
            .ok_or_else(|| refused(RequestRefusal::PathTooLong))?;
        let mut locator = Vec::with_capacity(length);
        locator.extend_from_slice(mount_path);
        if separator == 1 {
            locator.push(b'/');
        }
        locator.extend_from_slice(relative_path);
        Ok(Self {
            mount_path: mount_path.to_vec(),
            relative_path: relative_path.to_vec(),
            locator,
        })
    }

    pub(crate) fn mount_path(&self) -> &[u8] {
        &self.mount_path
    }

    pub(crate) fn relative_path(&self) -> &[u8] {
        &self.relative_path
    }

    /// The complete absolute server path the transport names.
    pub(crate) fn locator(&self) -> &[u8] {
        &self.locator
    }
}

impl fmt::Debug for CaptureTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Remote server paths are user-visible data, not secrets; escape them
        // so no raw byte reaches a log line.
        write!(formatter, "CaptureTarget({})", self.locator.escape_ascii())
    }
}

/// One or more `/`-separated components, none empty, `.` or `..`, no NUL.
fn components_ok(path: &[u8]) -> bool {
    !path.is_empty()
        && !path.contains(&0)
        && path
            .split(|byte| *byte == b'/')
            .all(|component| !matches!(component, b"" | b"." | b".."))
}

/// Per-capture bounds (ADR-0242 item 7). There are deliberately no defaults:
/// `from_policy` reads the D8 proposals of `policy::captured_copy` (512 MiB
/// per copy, a 10-minute wall, 8 MiB of paid memory, an `FSTAT` every
/// 64 MiB), adopted under the owner's 2026-10-31 delegation and revisable by
/// WP-P measurement. The process quota, concurrency and free-space floor are
/// `QuotaLimits`, not one capture's. Per-step and inactivity timeouts (the
/// existing 60 s transport limit included) stay each transport's own
/// structural limits.
///
/// Invariants (`validate`):
/// - every bound is positive, and `connect` fits the wall;
/// - one out-of-order chunk of `max_write_bytes` fits the reorder budget
///   with its overhead;
/// - the paid memory leaves the transport at least one write's worth beside
///   the reorder budget and one queued write;
/// - `revalidation_bytes` exceeds `reorder_bytes + max_write_bytes`, the most
///   one write can advance the contiguous end, so a transport that
///   revalidates right after each boundary always lands in its window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CaptureLimits {
    /// The most bytes one copy holds. An exact size above it is refused
    /// before any data byte; a stream that passes it fails (`captureTooLarge`).
    pub max_bytes: u64,
    /// The whole capture's wall, from its authority's creation (after the
    /// caller's concurrency reservation). It bounds `prepare` and `run`; at
    /// the wall the kernel requests a stop.
    pub wall: Duration,
    /// The bound on the capture's one connection: DNS, TCP, the TLS or SSH
    /// handshake and authentication. Transports clamp it to their own
    /// structural bound.
    pub connect: Duration,
    /// Network input the connection may read while it is established
    /// (version exchange, key exchange, certificates, authentication).
    /// Transports clamp it to their own structural bound.
    pub handshake_input_bytes: u64,
    /// The largest single sink write: one SFTP `DATA` payload or one FTPS
    /// read, and the bounded `pwrite` size.
    pub max_write_bytes: u64,
    /// Out-of-order bytes the sink may hold, charged with
    /// `PENDING_CHUNK_OVERHEAD_BYTES` per chunk. A transport issues data
    /// requests only below `CaptureSink::window_end`.
    pub reorder_bytes: u64,
    /// The paid memory of one capture: the transport's in-flight window, the
    /// sink's reorder budget and its write queue together.
    pub memory_bytes: u64,
    /// The SFTP revalidation interval: after each multiple of it inside the
    /// file the handle's `FSTAT` must be revalidated (ADR-0242 item 4: every
    /// 64 MiB). FTPS ignores it.
    pub revalidation_bytes: u64,
    /// The cleanup allowance: messages, bytes, task joins, and the grace that
    /// follows the end of the run (ADR-0242 item 8).
    pub cleanup: CleanupLimits,
}

impl CaptureLimits {
    /// The D8 proposals of `policy::captured_copy` (adopted under the
    /// owner's 2026-10-31 delegation; WP-P measurement may revise them).
    pub(crate) fn from_policy() -> Self {
        use crate::workspace_browser::policy::captured_copy as policy;
        Self {
            max_bytes: policy::MAX_COPY_BYTES,
            wall: policy::WALL,
            connect: policy::CONNECT,
            handshake_input_bytes: policy::HANDSHAKE_INPUT_BYTES,
            max_write_bytes: policy::MAX_WRITE_BYTES,
            reorder_bytes: policy::REORDER_BYTES,
            memory_bytes: policy::MEMORY_BYTES,
            revalidation_bytes: policy::REVALIDATION_BYTES,
            cleanup: CleanupLimits {
                calls: policy::CLEANUP_CALLS,
                bytes: policy::CLEANUP_BYTES,
                tasks: policy::CLEANUP_TASKS,
                grace: policy::CLEANUP_GRACE,
            },
        }
    }

    pub(crate) fn validate(&self) -> Result<(), CaptureFailure> {
        let coherent = self.max_bytes > 0
            && !self.wall.is_zero()
            && !self.connect.is_zero()
            && self.connect <= self.wall
            && self.handshake_input_bytes > 0
            && self.max_write_bytes > 0
            && self.reorder_bytes
                >= self
                    .max_write_bytes
                    .saturating_add(PENDING_CHUNK_OVERHEAD_BYTES)
            && self.memory_bytes >= self.reorder_bytes.saturating_add(self.max_write_bytes)
            && self.transport_memory_bytes() >= self.max_write_bytes
            && self.revalidation_bytes > self.reorder_bytes.saturating_add(self.max_write_bytes);
        if coherent {
            Ok(())
        } else {
            // An incoherent policy is an internal fault, not the user's path.
            Err(CaptureFailure::request(
                CaptureFailureCode::Protocol,
                RequestRefusal::Limits,
            ))
        }
    }

    /// What the transport's own in-flight window may hold within the paid
    /// memory, beside the sink's reorder budget and one queued write. Valid
    /// limits leave at least `max_write_bytes`.
    pub(crate) fn transport_memory_bytes(&self) -> u64 {
        self.memory_bytes
            .saturating_sub(self.reorder_bytes)
            .saturating_sub(self.max_write_bytes)
    }
}

/// What the Explorer row showed when the user chose Open Copy (ADR-0242 item
/// 4; research §6.3). Only compared with the admitted observation for the
/// witness; it never admits or refuses anything. Without either fact it
/// counts as not listed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListedFacts {
    pub size: Option<u64>,
    pub modified: Option<BrowserModifiedTime>,
}

/// The retained capture authority of one capture (ADR-0242 items 1, 3 and
/// 7): the original Binding (Connection, Revision, credential Binding,
/// endpoint display, trust epoch), the Mount, the target and the limits.
/// Correlation only: nothing here is a credential, pin or user name, and the
/// registry still decides whether the Binding is current. The authority and
/// admission of a capture are derived from its request, so the limits the
/// user agreed to are the ones enforced.
///
/// Invariants (`new`):
/// - identifiers are non-empty, at most `MAX_CAPTURE_ID_BYTES` and free of
///   control characters;
/// - the endpoint display starts with the protocol's scheme, names a host
///   and port only (no user, path, query or fragment) and is bounded;
/// - the trust epoch is a confirmed one (`>= 1`): a copy never performs
///   first contact (`trustChanged`);
/// - the target and limits are valid.
///
/// Copy Again (`renewed`) keeps the authority under a new capture id; the
/// registry refuses it once the authority is no longer current.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CaptureRequest {
    id: OperationId,
    protocol: CaptureProtocol,
    binding: BindingRevision,
    mount_id: String,
    target: CaptureTarget,
    listed: Option<ListedFacts>,
    limits: CaptureLimits,
}

impl CaptureRequest {
    pub(crate) fn new(
        id: OperationId,
        protocol: CaptureProtocol,
        binding: BindingRevision,
        mount_id: String,
        target: CaptureTarget,
        listed: Option<ListedFacts>,
        limits: CaptureLimits,
    ) -> Result<Self, CaptureFailure> {
        let ids_ok = [
            binding.connection.as_str(),
            binding.revision.as_str(),
            binding.binding.as_str(),
            mount_id.as_str(),
        ]
        .into_iter()
        .all(bounded_identifier);
        if !ids_ok {
            return Err(CaptureFailure::request(
                CaptureFailureCode::ConnectionChanged,
                RequestRefusal::Binding,
            ));
        }
        if !endpoint_display_ok(protocol, &binding.endpoint) {
            return Err(CaptureFailure::request(
                CaptureFailureCode::ConnectionChanged,
                RequestRefusal::Endpoint,
            ));
        }
        if binding.trust_epoch == 0 {
            return Err(CaptureFailure::request(
                CaptureFailureCode::TrustChanged,
                RequestRefusal::Unpinned,
            ));
        }
        limits.validate()?;
        Ok(Self {
            id,
            protocol,
            binding,
            mount_id,
            target,
            listed,
            limits,
        })
    }

    /// The same retained authority under a new capture id (Copy Again). The
    /// old Explorer row's facts do not carry over: `listed` is what the new
    /// gesture saw, if anything.
    pub(crate) fn renewed(&self, id: OperationId, listed: Option<ListedFacts>) -> Self {
        Self {
            id,
            listed,
            ..self.clone()
        }
    }

    pub(crate) fn id(&self) -> OperationId {
        self.id
    }

    pub(crate) fn protocol(&self) -> CaptureProtocol {
        self.protocol
    }

    pub(crate) fn binding(&self) -> &BindingRevision {
        &self.binding
    }

    pub(crate) fn mount_id(&self) -> &str {
        &self.mount_id
    }

    pub(crate) fn target(&self) -> &CaptureTarget {
        &self.target
    }

    pub(crate) fn listed(&self) -> Option<&ListedFacts> {
        self.listed.as_ref()
    }

    pub(crate) fn limits(&self) -> &CaptureLimits {
        &self.limits
    }
}

fn bounded_identifier(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_CAPTURE_ID_BYTES && !value.chars().any(char::is_control)
}

/// The contract's one endpoint display rule (`valid_endpoint_display`):
/// `scheme` + a non-empty host and port with no user information, path,
/// query, fragment, backslash, whitespace or control character.
fn endpoint_display_ok(protocol: CaptureProtocol, endpoint: &str) -> bool {
    prisena_format_plugin_contract::captured_copy::valid_endpoint_display(
        provenance::contract_protocol(protocol),
        endpoint,
    )
}
