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
//! 1. `CaptureRequest` freezes the retained capture authority: Connection,
//!    Revision, Binding and trust epoch, Mount, target path, protocol and
//!    limits (items 1, 3 and 7). A request without a confirmed pin is refused.
//! 2. `CaptureTransport::prepare` admits the request locally and takes the
//!    original Binding's material once. It does no network I/O (item 3).
//! 3. `CaptureOperation::run` debits the capture's one foreground connection
//!    attempt (`CaptureAuthority::admit_connection_attempt`), connects with
//!    the confirmed pin and observes the file. Its observation is admitted
//!    (`CaptureAdmission::admit`) before any data byte is read. Every byte
//!    then goes through the `CaptureSink`, and the file is observed again
//!    (items 3, 4 and 7).
//! 4. `CaptureOperation::finish` settles the connection under cleanup
//!    tickets. Work that has not exited stays paid (item 8).
//! 5. `capture` seals a completed transfer into a `CapturedCopy`: the content
//!    and its non-secret `CaptureWitness`. The copy's `sha256:<hex>` is the
//!    Session's Revision (items 4 and 5). A stop refuses a late completion.
//!
//! WP12a0 freezes these seams for the SFTP (WP12b) and FTPS (WP12c)
//! transports. `tests_support` provides an in-memory fake transport and a
//! harness for their tests. The rest of WP12a is not implemented here yet:
//! the owner-only copy store, the process quota and free-space floor, the
//! capture runtime and write queue, the scheduler memory account and the
//! attempt seam. Until then a sink keeps its bytes in memory, only tests
//! construct one, and nothing outside tests calls this module.

// WP12a0 freezes the seam before its first non-test caller (WP12f).
#![allow(dead_code)]

mod failure;
mod sink;
mod transport;
mod witness;

#[cfg(test)]
mod fake;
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
        AdmissionRefusal, AuthorityRefusal, CaptureDetail, CaptureFailure, CaptureFailureCode,
        ObservedField, RequestRefusal, SinkRefusal,
    },
    sink::{
        CaptureAdmission, CaptureProgress, CaptureProgressReport, CaptureSink, CapturedContent,
        LengthExpectation, PENDING_CHUNK_OVERHEAD_BYTES,
    },
    transport::{
        CaptureAuthority, CaptureControl, CaptureEnd, CaptureOperation, CaptureOutcome,
        CaptureResources, CaptureSettlement, CaptureTransferred, CaptureTransport,
        ConnectionAttempts, capture,
    },
    witness::{
        CaptureCheck, CaptureChecks, CaptureCounters, CaptureObservation, CaptureWitness,
        CapturedCopy, LengthBasis, ListingComparison, ObservedFacts, ObservedKind, ObservedSize,
        ObservedUnique, SizeBasis, UniqueCheck,
    },
};

/// The in-memory fake transport and harness WP12b, WP12c and WP12f test with.
#[cfg(test)]
pub(crate) mod tests_support {
    #[allow(unused_imports)]
    pub(crate) use super::fake::{
        CountedAttempts, FakeCapture, FakeChange, FakeEvent, FakeRemote, FakeScript, FakeSize,
        FakeStop, FakeTransport, Harness, RecordedProgress, test_binding, test_clock, test_limits,
        test_request,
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
/// (`sftp://host:port` or `ftps://host:port`).
pub(crate) const MAX_CAPTURE_ENDPOINT_BYTES: usize = 512;

/// Largest FTP `unique` fact kept for comparison (the FTPS Driver's bound).
pub(crate) const MAX_CAPTURE_UNIQUE_BYTES: usize = 128;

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
    /// names a user (`sftp://host:port`, `ftps://host:port`).
    pub(crate) const fn scheme(self) -> &'static str {
        match self {
            Self::Sftp => "sftp://",
            Self::Ftps => "ftps://",
        }
    }

    /// Data connections one successful capture opens (ADR-0242 item 7): an
    /// SFTP capture reads over its one SSH channel; FTPS opens exactly one.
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
/// the D8 proposals (512 MiB per copy, a 10-minute wall, 8 MiB of paid
/// memory) arrive with the `captured_copy` section of `policy.rs` in the rest
/// of WP12a, adopted under the owner's 2026-10-31 delegation and revisable by
/// WP-P measurement. The process quota, concurrency and free-space floor are
/// the copy store's bounds, not one capture's.
///
/// Invariants (`validate`): every bound is positive; one out-of-order chunk
/// of `max_write_bytes` fits the reorder budget with its overhead; the
/// reorder budget and one write fit the paid memory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CaptureLimits {
    /// The most bytes one copy holds. An exact size above it is refused
    /// before any data byte; a stream that passes it fails (`captureTooLarge`).
    pub max_bytes: u64,
    /// The whole capture's wall, from its authority's creation (after its
    /// concurrency reservation). At the wall the kernel requests a stop.
    pub wall: Duration,
    /// The largest single sink write: one SFTP `DATA` payload or one FTPS
    /// read, and the bounded `pwrite` size.
    pub max_write_bytes: u64,
    /// Out-of-order bytes the sink may hold, charged with
    /// `PENDING_CHUNK_OVERHEAD_BYTES` per chunk. A transport issues reads only
    /// below `CaptureSink::window_end`.
    pub reorder_bytes: u64,
    /// The paid memory of one capture: the transport's in-flight window, the
    /// sink's reorder budget and its write queue together.
    pub memory_bytes: u64,
    /// The cleanup allowance after the wall: messages, bytes, task joins and
    /// grace (ADR-0242 item 8).
    pub cleanup: CleanupLimits,
}

impl CaptureLimits {
    pub(crate) fn validate(&self) -> Result<(), CaptureFailure> {
        let coherent = self.max_bytes > 0
            && !self.wall.is_zero()
            && self.max_write_bytes > 0
            && self.reorder_bytes
                >= self
                    .max_write_bytes
                    .saturating_add(PENDING_CHUNK_OVERHEAD_BYTES)
            && self.memory_bytes >= self.reorder_bytes.saturating_add(self.max_write_bytes);
        if coherent {
            Ok(())
        } else {
            Err(CaptureFailure::request(
                CaptureFailureCode::UnsupportedPath,
                RequestRefusal::Limits,
            ))
        }
    }

    /// What the transport's own in-flight window may hold within the paid
    /// memory, beside the sink's reorder budget and one queued write.
    pub(crate) fn transport_memory_bytes(&self) -> u64 {
        self.memory_bytes
            .saturating_sub(self.reorder_bytes)
            .saturating_sub(self.max_write_bytes)
    }
}

/// What the Explorer row showed when the user chose Open Copy (ADR-0242 item
/// 4; research §6.3). Only compared with the admitted observation for the
/// witness; it never admits or refuses anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListedFacts {
    pub size: Option<u64>,
    pub modified: Option<BrowserModifiedTime>,
}

/// The retained capture authority of one capture (ADR-0242 items 1, 3 and
/// 7): the original Binding (Connection, Revision, credential Binding,
/// endpoint display, trust epoch), the Mount, the target and the limits.
/// Correlation only: nothing here is a credential, pin or user name, and the
/// registry still decides whether the Binding is current.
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

    /// The same retained authority under a new capture id (Copy Again).
    pub(crate) fn renewed(&self, id: OperationId) -> Self {
        Self { id, ..self.clone() }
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

/// `scheme` + a non-empty authority with no user information, path, query,
/// fragment, whitespace or control character.
fn endpoint_display_ok(protocol: CaptureProtocol, endpoint: &str) -> bool {
    endpoint.len() <= MAX_CAPTURE_ENDPOINT_BYTES
        && endpoint
            .strip_prefix(protocol.scheme())
            .is_some_and(|authority| {
                !authority.is_empty()
                    && !authority.chars().any(|character| {
                        character.is_control()
                            || character.is_whitespace()
                            || matches!(character, '@' | '/' | '?' | '#' | '\\')
                    })
            })
}
