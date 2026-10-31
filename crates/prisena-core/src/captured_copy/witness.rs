//! What a capture observed, which protocol checks it passed, and the sealed
//! witness (ADR-0242 items 4 and 5).
//!
//! The witness is observational evidence about the source and a strong
//! identity of the copy only. It never claims that the server file was
//! unchanged during the transfer, still equals the copy, or that any source
//! snapshot exists (item 5).

use std::fmt;

use crate::workspace_browser::wire::BrowserModifiedTime;

use super::failure::{
    AdmissionRefusal, AuthorityRefusal, CaptureDetail, CaptureFailure, CaptureFailureCode,
    ObservedField,
};
use super::sink::{CapturedContent, LengthExpectation};
use super::transport::{CaptureAuthority, CaptureTransferred, unix_ms};
use super::{CaptureProtocol, CaptureRequest, CaptureTarget, MAX_CAPTURE_UNIQUE_BYTES};

/// What the server reported the name or handle to be (ADR-0242 item 4).
/// Only `RegularFile` is admitted; anything else is refused before `OPEN` or
/// `RETR` (`captureNotRegularFile`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum ObservedKind {
    RegularFile,
    Directory,
    Symlink,
    /// A device, socket, FIFO or other non-regular type.
    Other,
    /// No type reported.
    Unknown,
}

/// How exact a reported size is (ADR-0242 items 4 and 7).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum SizeBasis {
    /// The exact transfer length: SFTP attributes, FTP `SIZE` under `TYPE I`.
    Exact,
    /// FTP's MLST `size` fact without `SIZE`: approximate (RFC 3659 §7.5.7),
    /// used only to check the cap; the length basis becomes the stream end.
    Approximate,
}

/// A reported size with its basis (ADR-0242 item 4). Compared in full: a
/// change of either the bytes or the basis is a change.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) struct ObservedSize {
    pub bytes: u64,
    pub basis: SizeBasis,
}

/// An FTP `unique` fact (ADR-0242 item 4): compared only within one control
/// connection (RFC 3659 §7.5.2), never published, logged or shown. It is an
/// object identity, so only its equality is observable. Invariant: 1 to
/// `MAX_CAPTURE_UNIQUE_BYTES` bytes, measured before it is copied.
#[derive(Clone, Eq, PartialEq, Hash)]
pub(crate) struct ObservedUnique(Vec<u8>);

impl ObservedUnique {
    pub(crate) fn new(value: &[u8]) -> Option<Self> {
        (!value.is_empty() && value.len() <= MAX_CAPTURE_UNIQUE_BYTES).then(|| Self(value.to_vec()))
    }
}

impl fmt::Debug for ObservedUnique {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ObservedUnique([REDACTED])")
    }
}

/// One observation of the target (ADR-0242 item 4): an SFTP `LSTAT`/`FSTAT`
/// or an FTPS `MLST` (plus `SIZE`). The transport fills it from what the
/// server said; the kernel admits it before any data byte and compares the
/// final observation with it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CaptureObservation {
    pub kind: ObservedKind,
    pub size: Option<ObservedSize>,
    /// Modified time with the precision the protocol gives (SFTP v3:
    /// seconds; FTPS: the `modify` fact's).
    pub modified: Option<BrowserModifiedTime>,
    /// FTP `unique`, when the server offers it.
    pub unique: Option<ObservedUnique>,
}

impl CaptureObservation {
    /// The protocol-neutral profile check, before any data byte (item 7):
    /// a regular file, a size, a size within `max_bytes`, a modified time,
    /// in that order. Returns the sink's length expectation.
    pub(crate) fn admissible(&self, max_bytes: u64) -> Result<LengthExpectation, CaptureFailure> {
        let refuse =
            |code, reason| Err(CaptureFailure::new(code, CaptureDetail::Admission(reason)));
        if self.kind != ObservedKind::RegularFile {
            return refuse(
                CaptureFailureCode::NotRegularFile,
                AdmissionRefusal::NotRegularFile,
            );
        }
        let Some(size) = self.size else {
            return refuse(
                CaptureFailureCode::SizeUnavailable,
                AdmissionRefusal::SizeUnknown,
            );
        };
        if size.bytes > max_bytes {
            return refuse(CaptureFailureCode::TooLarge, AdmissionRefusal::TooLarge);
        }
        if self.modified.is_none() {
            return refuse(
                CaptureFailureCode::WitnessUnavailable,
                AdmissionRefusal::ModifiedUnknown,
            );
        }
        Ok(match size.basis {
            SizeBasis::Exact => LengthExpectation::Exact(size.bytes),
            SizeBasis::Approximate => LengthExpectation::StreamEnd {
                advertised: Some(size.bytes),
            },
        })
    }

    /// The first field in which `later` differs from this observation: kind,
    /// size (bytes and basis), modified time (with precision), and `unique`
    /// when this observation had one (item 4: "including `unique` when it was
    /// present before").
    pub(crate) fn first_difference(&self, later: &Self) -> Option<ObservedField> {
        if self.kind != later.kind {
            Some(ObservedField::Kind)
        } else if self.size != later.size {
            Some(ObservedField::Size)
        } else if self.modified != later.modified {
            Some(ObservedField::Modified)
        } else if self.unique.is_some() && self.unique != later.unique {
            Some(ObservedField::Unique)
        } else {
            None
        }
    }

    /// The publishable part: everything but the `unique` value.
    pub(crate) fn facts(&self) -> ObservedFacts {
        ObservedFacts {
            kind: self.kind,
            size: self.size,
            modified: self.modified.clone(),
        }
    }
}

/// An observation without its object identity, as the witness records it
/// (ADR-0242 items 4 and 5).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedFacts {
    pub kind: ObservedKind,
    pub size: Option<ObservedSize>,
    pub modified: Option<BrowserModifiedTime>,
}

/// One protocol check of ADR-0242 item 4 that a transport claims to have
/// passed. `CaptureChecks::required` names each protocol's set; a transfer
/// claiming less is never sealed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum CaptureCheck {
    /// SFTP `LSTAT` / FTPS `MLST` before any data: a regular file with a size
    /// and a modified time.
    NameBefore,
    /// SFTP `OPEN(READ)` then `FSTAT`: the handle reports the name's size and
    /// mtime.
    HandleBefore,
    /// FTPS `TYPE I` answered 200 before `MLST` and `SIZE`.
    BinaryType,
    /// FTPS: the one EPSV data connection resumed the control session and
    /// presented the pinned certificate.
    PinnedDataChannel,
    /// SFTP: `READ` at `size` returned `SSH_FX_EOF`.
    EndOfFileAtSize,
    /// FTPS: TLS `close_notify`, then EOF, then 226 or 250.
    AuthenticatedStreamEnd,
    /// SFTP: the final `FSTAT` matched.
    HandleAfter,
    /// SFTP: `CLOSE` returned `OK`.
    HandleClosed,
    /// SFTP final `LSTAT` / FTPS final `MLST` (and `SIZE`) matched.
    NameAfter,
}

impl CaptureCheck {
    pub(crate) const ALL: [Self; 9] = [
        Self::NameBefore,
        Self::HandleBefore,
        Self::BinaryType,
        Self::PinnedDataChannel,
        Self::EndOfFileAtSize,
        Self::AuthenticatedStreamEnd,
        Self::HandleAfter,
        Self::HandleClosed,
        Self::NameAfter,
    ];

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of passed checks (ADR-0242 item 4). A sealed witness holds at least
/// its protocol's `required` set.
#[derive(Clone, Copy, Default, Eq, PartialEq, Hash)]
pub(crate) struct CaptureChecks(u16);

impl CaptureChecks {
    /// The checks ADR-0242 item 4 requires of a successful capture.
    pub(crate) fn required(protocol: CaptureProtocol) -> Self {
        let checks: &[CaptureCheck] = match protocol {
            CaptureProtocol::Sftp => &[
                CaptureCheck::NameBefore,
                CaptureCheck::HandleBefore,
                CaptureCheck::EndOfFileAtSize,
                CaptureCheck::HandleAfter,
                CaptureCheck::HandleClosed,
                CaptureCheck::NameAfter,
            ],
            CaptureProtocol::Ftps => &[
                CaptureCheck::BinaryType,
                CaptureCheck::NameBefore,
                CaptureCheck::PinnedDataChannel,
                CaptureCheck::AuthenticatedStreamEnd,
                CaptureCheck::NameAfter,
            ],
        };
        checks
            .iter()
            .fold(Self::default(), |set, check| set.with(*check))
    }

    pub(crate) fn with(self, check: CaptureCheck) -> Self {
        Self(self.0 | check.bit())
    }

    pub(crate) fn insert(&mut self, check: CaptureCheck) {
        self.0 |= check.bit();
    }

    pub(crate) fn contains(self, check: CaptureCheck) -> bool {
        self.0 & check.bit() != 0
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = CaptureCheck> {
        CaptureCheck::ALL
            .into_iter()
            .filter(move |check| self.contains(*check))
    }

    /// The first check of `required` this set lacks.
    pub(crate) fn first_missing(self, required: Self) -> Option<CaptureCheck> {
        required.iter().find(|check| !self.contains(*check))
    }
}

impl fmt::Debug for CaptureChecks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.iter()).finish()
    }
}

/// Counters a transport reports (ADR-0242 item 4's "counters").
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub(crate) struct CaptureCounters {
    /// Protocol requests or commands sent for the transfer.
    pub requests: u64,
    /// SFTP short `READ` replies whose remainder was requested again.
    pub short_reads: u64,
    /// SFTP `FSTAT`s during the transfer (one every 64 MiB).
    pub revalidations: u64,
    /// Data connections opened: exactly `CaptureProtocol::data_connections`.
    pub data_connections: u32,
}

/// What the copy's length rests on (ADR-0242 item 4).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum LengthBasis {
    /// An exact size observed before and after: SFTP attributes, FTP `SIZE`.
    Exact,
    /// FTPS without `SIZE`: the authenticated end of the stream.
    StreamEnd,
}

/// Whether an FTP `unique` fact took part in the before/after comparison
/// (ADR-0242 item 4). The value itself is never recorded.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum UniqueCheck {
    NotOffered,
    Matched,
}

/// Whether the Explorer row's size and modified time equal the admitted
/// observation's (research §6.3).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum ListingComparison {
    NotListed,
    Matched,
    Differed,
}

/// The non-secret, bounded record of one capture (ADR-0242 items 4 and 5):
/// protocol and endpoint display, the remote target, the admitted and final
/// observations with their time precision, the byte count with its length
/// basis and content SHA-256, capture times, checks and counters.
///
/// Invariants (only `seal` constructs one):
/// - exactly one connection attempt was debited;
/// - every check of the protocol's required set was claimed, and the
///   protocol's data connections were exactly opened;
/// - the final observation equals the admitted one in kind, size, modified
///   time and (when offered before) `unique`;
/// - `length` and `sha256` are those of every byte the sink accepted, in
///   offset order, and `length` equals the exact size when there is one.
///
/// It names no credential, user, pin, `unique` value, copy path or
/// descriptor. It is observational about the source: same-size rewrites
/// within one modified-time unit, or under non-POSIX handle semantics, are
/// not detected (item 5).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CaptureWitness {
    protocol: CaptureProtocol,
    endpoint: String,
    target: CaptureTarget,
    before: ObservedFacts,
    after: ObservedFacts,
    unique: UniqueCheck,
    length: u64,
    basis: LengthBasis,
    sha256: [u8; 32],
    started_at_unix_ms: u64,
    finished_at_unix_ms: u64,
    checks: CaptureChecks,
    counters: CaptureCounters,
    listing: ListingComparison,
}

impl CaptureWitness {
    pub(crate) fn protocol(&self) -> CaptureProtocol {
        self.protocol
    }

    /// The endpoint display (`sftp://host:port`), without a user name.
    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(crate) fn target(&self) -> &CaptureTarget {
        &self.target
    }

    pub(crate) fn before(&self) -> &ObservedFacts {
        &self.before
    }

    pub(crate) fn after(&self) -> &ObservedFacts {
        &self.after
    }

    pub(crate) fn unique(&self) -> UniqueCheck {
        self.unique
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    pub(crate) fn basis(&self) -> LengthBasis {
        self.basis
    }

    pub(crate) fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }

    /// The copy's Revision, `sha256:<hex>` (item 5).
    pub(crate) fn revision(&self) -> String {
        format!("sha256:{}", hex::encode(self.sha256))
    }

    /// UTC display times only; they never order evidence or decide authority.
    pub(crate) fn started_at_unix_ms(&self) -> u64 {
        self.started_at_unix_ms
    }

    pub(crate) fn finished_at_unix_ms(&self) -> u64 {
        self.finished_at_unix_ms
    }

    pub(crate) fn checks(&self) -> CaptureChecks {
        self.checks
    }

    pub(crate) fn counters(&self) -> CaptureCounters {
        self.counters
    }

    pub(crate) fn listing(&self) -> ListingComparison {
        self.listing
    }
}

/// A sealed capture (ADR-0242 items 4 and 5): the copy and its witness,
/// formed only by `seal`, so the witness's length and SHA-256 are the
/// content's.
#[derive(Debug)]
pub(crate) struct CapturedCopy {
    pub content: CapturedContent,
    pub witness: CaptureWitness,
}

/// Seals a completed transfer (items 4 and 5). Refuses a transfer without
/// its connection attempt, a missing required check, a wrong number of data
/// connections, a final observation that differs from the admitted one, or
/// an incomplete sink. A refusal drops the sink, which frees the copy.
pub(super) async fn seal(
    request: &CaptureRequest,
    transferred: CaptureTransferred,
    authority: &CaptureAuthority,
    started_at_unix_ms: u64,
) -> Result<CapturedCopy, CaptureFailure> {
    let CaptureTransferred {
        sink,
        after,
        checks,
        counters,
    } = transferred;
    let protocol = request.protocol();
    if !authority.attempt_debited() {
        return Err(CaptureFailure::new(
            CaptureFailureCode::Protocol,
            CaptureDetail::Authority(AuthorityRefusal::AttemptMissing),
        ));
    }
    if let Some(missing) = checks.first_missing(CaptureChecks::required(protocol)) {
        return Err(CaptureFailure::new(
            CaptureFailureCode::Protocol,
            CaptureDetail::MissingCheck(missing),
        ));
    }
    if counters.data_connections != protocol.data_connections() {
        return Err(CaptureFailure::new(
            CaptureFailureCode::Protocol,
            CaptureDetail::DataConnections,
        ));
    }
    let before = sink.admitted().clone();
    if let Some(field) = before.first_difference(&after) {
        return Err(CaptureFailure::new(
            CaptureFailureCode::SourceChanged,
            CaptureDetail::Changed(field),
        ));
    }
    let content = sink.seal().await?;
    let listing = match request.listed() {
        None => ListingComparison::NotListed,
        Some(listed) => {
            let size_matches = listed
                .size
                .is_none_or(|size| before.size.is_some_and(|seen| seen.bytes == size));
            let modified_matches = listed
                .modified
                .as_ref()
                .is_none_or(|modified| before.modified.as_ref() == Some(modified));
            if size_matches && modified_matches {
                ListingComparison::Matched
            } else {
                ListingComparison::Differed
            }
        }
    };
    let witness = CaptureWitness {
        protocol,
        endpoint: request.binding().endpoint.clone(),
        target: request.target().clone(),
        before: before.facts(),
        after: after.facts(),
        unique: if before.unique.is_some() {
            UniqueCheck::Matched
        } else {
            UniqueCheck::NotOffered
        },
        length: content.length(),
        basis: content.basis(),
        sha256: content.sha256(),
        started_at_unix_ms,
        finished_at_unix_ms: unix_ms(),
        checks,
        counters,
        listing,
    };
    Ok(CapturedCopy { content, witness })
}
