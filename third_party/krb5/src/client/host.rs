//! Single-use, Host-only, externally driven keytab AS/TGS acquisition candidate.
//!
//! The caller owns actual numeric KDC sockets, pending IO, absolute deadline,
//! cancellation and stop/join. This library starts no socket, resolver, task,
//! thread, process, profile or cache operation on this entry path. Async Pending
//! is supported: the Host must await `run`, never use the old blocking facade.
//! Reservation callbacks are prepayment seams, not a complete allocator proof.

mod wire;

use super::{Credentials, KdcClient, Principal};
use crate::acceptor::{EncType, Keytab, ServiceKey};
use crate::checked::{CheckedError, CheckedServiceCredential, CheckedTime, ServiceCredentialParts};
use crate::net::Net;
use core::fmt;
use std::future::{Future, ready};
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

/// Maximum exact service members; no TGT is returned as a member.
pub const MAX_SERVICES: usize = 65;
/// Maximum calls into HostIo including AS preauthentication/compatibility.
pub const MAX_EXCHANGES: usize = 73;
/// Selected internal requested-layout reservation, before any owned copies.
/// The controlled AS/TGS phase census bounds one serial acquisition workspace
/// below this quote; independent retained service and collection payments remain
/// additional obligations inside the caller's unchanged 16 MiB Kerberos owner.
/// Caller-owned reply payloads, IO/control metadata and raw keytab/config aliases
/// retain their own original payments. This is not allocator usable size or RSS.
pub const WORKING_RESERVATION_BYTES: usize = 10 * 1024 * 1024;
const MAX_RUN_LAYOUT_BYTES: usize = 8 * 1024;
const MAX_PAYMENT_LAYOUT_BYTES: usize = 1024;
const MAX_REPLY_LAYOUT_BYTES: usize = 4 * 1024;

// These source equations use the selected 64-bit Rust 1.98.1 container layouts.
// Refuse a different concrete layout at compilation instead of reusing its quote.
const _: () = {
    assert!(core::mem::size_of::<usize>() == 8);
    assert!(core::mem::size_of::<String>() == 24);
    assert!(core::mem::size_of::<Vec<u8>>() == 24);
    assert!(core::mem::size_of::<Principal>() <= 128);
    assert!(core::mem::size_of::<Credentials>() <= 512);
    assert!(core::mem::size_of::<ServiceKey>() <= 128);
    assert!(core::mem::size_of::<Keytab>() <= 64);
    assert!(core::mem::size_of::<KdcClient>() <= 4096);
    assert!(core::mem::size_of::<super::SaltInfo>() <= 64);
    assert!(core::mem::size_of::<super::KdcRep>() <= 1024);
    assert!(core::mem::size_of::<super::KrbError>() <= 128);
};

fn check_run_layout<T: Future>(_: &T) {
    const {
        assert!(core::mem::size_of::<T>() <= MAX_RUN_LAYOUT_BYTES);
        assert!(core::mem::align_of::<T>() <= 16);
    }
}
const SERVICE_COPY_OVERHEAD: usize = 16 * 1024;
const MAX_TOTAL_LOGICAL_BYTES: u64 = 16 * 1024 * 1024;
const FORBIDDEN_FLAGS: u32 = 0x7f80_0000;

/// Fixed public failures; no upstream error strings or peer bytes are displayed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum HostFailure {
    /// The explicit finite request is invalid or contains a TGT service.
    Policy = 1,
    /// Cancellation was observed by the Host control or transport.
    Canceled = 2,
    /// The original absolute deadline expired.
    Deadline = 3,
    /// Caller time was invalid or moved backwards.
    Clock = 4,
    /// Original budget or prepayment was refused.
    Budget = 5,
    /// The caller-owned actual IO failed.
    Transport = 6,
    /// A complete bounded protocol/identity/algorithm check failed.
    Protocol = 7,
    /// The single-use acquisition was already started.
    AlreadyStarted = 8,
}
impl fmt::Display for HostFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Policy => "host acquisition policy",
            Self::Canceled => "host acquisition canceled",
            Self::Deadline => "host acquisition deadline",
            Self::Clock => "host acquisition clock",
            Self::Budget => "host acquisition budget",
            Self::Transport => "host acquisition transport",
            Self::Protocol => "host acquisition protocol",
            Self::AlreadyStarted => "host acquisition already started",
        })
    }
}
impl std::error::Error for HostFailure {}
/// Result with a fixed public classification.
pub type HostResult<T> = core::result::Result<T, HostFailure>;

/// Fixed selected-source checkpoint of the first recorded failure. It contains
/// no peer value, principal, key, token, error string or request/reply bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FailureCheckpoint {
    /// Original cancellation, wall clock or monotonic deadline control.
    Control = 1,
    /// Complete selected request-size combination before encoding.
    RequestDimensions = 2,
    /// Complete locally encoded request schema before dispatch.
    RequestPreflight = 3,
    /// Original exchange-count/logical-byte allowance before dispatch.
    ExchangeAllowance = 4,
    /// Caller-owned external exchange returned a failure.
    ExternalIo = 5,
    /// Complete returned outer KDC message before owned decoding.
    OuterReplyPreflight = 6,
    /// Returned reply payment/copy or original logical-byte allowance.
    ReplyOwnership = 7,
    /// Authenticated decrypted inner KDC message before materialization.
    DecryptedReplyPreflight = 8,
    /// AS library processing outside a more specific recorded checkpoint.
    AsProcessing = 9,
    /// Returned private TGT identity, algorithm, flags and validity admission.
    ReturnedTgt = 10,
    /// Returned service collection backing payment or allocation.
    CollectionOwnership = 11,
    /// TGS library processing outside a more specific recorded checkpoint.
    TgsProcessing = 12,
    /// Returned exact service identity, algorithm, flags and validity admission.
    ReturnedService = 13,
    /// Returned exact service independent prepayment.
    ServiceOwnership = 14,
    /// Checked immutable service import.
    CheckedImport = 15,
    /// Final complete-set validity before publication.
    FinalAdmission = 16,
    /// Single-use run or otherwise unclassified owner boundary.
    Owner = 17,
}
/// Selected protocol phase, with no service identity or peer value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KdcPhase {
    /// Private initial TGT acquisition.
    As,
    /// One exact same-realm service acquisition.
    Tgs,
}
/// Immutable classification of the first recorded acquisition failure only.
/// The optional checked category is another fixed enum, never peer data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FailureDiagnostic {
    /// Existing compatible public failure class.
    pub failure: HostFailure,
    /// Selected source checkpoint, not proof of a remote cause.
    pub checkpoint: FailureCheckpoint,
    /// Selected AS/TGS phase when the first failure was recorded.
    pub phase: KdcPhase,
    /// Fixed checked-schema category, if the checkpoint produced one.
    pub checked: Option<CheckedError>,
}

/// The native Host's already admitted unique client key. No file is opened here.
/// Keytab complete-input, canonical client and Binding admission stay with Host.
pub struct ClientKey<'a> {
    /// Exact structured client; ordinary type1 and explicit ASCII realm.
    pub principal: &'a Principal,
    /// Actual selected key type; must be20.
    pub enctype: i32,
    /// Actual selected key bytes; must be32 bytes.
    pub bytes: &'a [u8],
    /// Actual nonzero effective key version; no fixture-specific value is used.
    pub kvno: u32,
}
/// Immutable native request; no environment/default profile or cache is consulted.
pub struct AcquisitionRequest<'a> {
    /// Already admitted unique long-term key.
    pub client_key: ClientKey<'a>,
    /// Finite exact NN/DN services, all in the client's realm, without duplicates.
    pub services: &'a [Principal],
    /// Original operation's monotonic absolute deadline; never extended here.
    pub deadline: Instant,
    /// Original maximum HostIo dispatches, including transport/cancel failures.
    pub max_exchanges: usize,
    /// Original logical request+reply byte allowance, distinct from socket bytes.
    pub max_logical_bytes: u64,
    /// Requested nonrenewable lifetime,1..86400 whole seconds; issuer may shorten.
    pub lifetime: Duration,
}
/// Fixed preflighted logical request and immutable limits for one actual exchange.
#[derive(Clone, Copy, Debug)]
pub struct ExchangeAllowance {
    /// One-based actual exchange ordinal in this acquisition.
    pub ordinal: usize,
    /// The exact original operation deadline.
    pub deadline: Instant,
    /// Maximum complete logical reply before the Host allocates its body buffer.
    pub max_reply_bytes: usize,
}

/// Actual caller-owned external transport and cancellation/clock control.
///
/// The implementation must bind its numeric KDC endpoint allowlist independently;
/// the library supplies no endpoint/path/profile choice. `exchange` must bound
/// connect, length-prefix and body IO by `deadline` and cancellation, validate the
/// four-byte length before its own buffer allocation, own all actual work and
/// return any outcome only after the request's transport work has quiesced.
/// A dropped future is not proof of stop/join: Host must retain this acquisition
/// owner/payment, close/shutdown and join actual IO before retiring it. No hidden
/// detached blocking task, fresh deadline, DNS/default lookup or retry is allowed.
pub trait HostIo: Sync {
    /// An already funded caller-owned response, borrowed for complete preflight
    /// before a library-owned response copy. It must contain exactly one body,
    /// excluding the four-byte TCP length, and no dynamic error description.
    type Reply: AsRef<[u8]> + Send;
    /// Check original cancellation/revocation and return the trusted wall clock.
    fn checkpoint(&self) -> HostResult<CheckedTime>;
    /// Perform one actual externally owned exchange; Pending is supported.
    fn exchange<'a>(
        &'a self,
        request: &'a [u8],
        allowance: ExchangeAllowance,
    ) -> impl Future<Output = HostResult<Self::Reply>> + Send + 'a;
}
/// Prepayment kinds; these are local library obligations, not total Job accounts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllocationKind {
    /// One controlled workspace payment held until actual acquisition retirement.
    Working,
    /// Returned collection backing allocation, retained with that collection.
    ServiceCollection,
    /// Ticket/key/principal copies, retained through the actual credential Drop.
    ServiceCredential,
}
/// Caller-owned real payment source. A fake successful callback qualifies nothing.
pub trait HostFunding: Sync {
    /// Owning payment; Drop follows the actual dependent value release.
    type Permit: Send;
    /// Refuse rather than exceed the original operation/aggregate headroom.
    fn reserve(&self, kind: AllocationKind, bytes: usize) -> HostResult<Self::Permit>;
}

/// Actual logical counts only; not kernel packets, socket bytes, RSS or erasure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcquisitionProgress {
    /// Actual calls into HostIo, including calls that fail without network IO.
    pub exchanges: usize,
    /// Logical encoded request bytes charged before dispatch.
    pub request_bytes: u64,
    /// Complete returned logical reply bytes charged before preflight/copy.
    pub reply_bytes: u64,
}
/// Safe actual returned-credential dimensions, without tickets, keys or names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CredentialFacts {
    /// Actual visible Ticket encryption type, independently preflighted.
    pub ticket_enctype: i32,
    /// Actual complete returned Ticket byte length.
    pub ticket_bytes: usize,
    /// Actual returned session-key type, checked before any selected use.
    pub session_key_enctype: i32,
    /// Actual returned session-key byte length.
    pub session_key_bytes: usize,
    /// Actual issuer end time; not local deadline or renewal.
    pub endtime: i64,
}
fn credential_facts(credential: &Credentials) -> CredentialFacts {
    CredentialFacts {
        ticket_enctype: credential.ticket_enctype,
        ticket_bytes: credential.ticket.len(),
        session_key_enctype: credential.session_key.enctype(),
        session_key_bytes: credential.session_key.bytes().len(),
        endtime: credential.endtime,
    }
}
struct FundedService<P> {
    credential: CheckedServiceCredential,
    facts: CredentialFacts,
    _payment: P,
}
/// Exact service-only output; credentials are immutable and no TGT escapes.
pub struct ServiceSet<P> {
    members: Vec<FundedService<P>>,
    progress: AcquisitionProgress,
    tgt_facts: CredentialFacts,
    _collection_payment: P,
}
impl<P> ServiceSet<P> {
    /// Number of exact requested members; partial sets are never returned.
    pub fn len(&self) -> usize {
        self.members.len()
    }
    /// Whether the exact set is empty; successful requests cannot be empty.
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }
    /// Checked member in the original finite service order.
    pub fn get(&self, ordinal: usize) -> Option<&CheckedServiceCredential> {
        self.members.get(ordinal).map(|member| &member.credential)
    }
    /// Safe dimensions of the private TGT; no TGT credential is returned.
    pub fn tgt_facts(&self) -> CredentialFacts {
        self.tgt_facts
    }
    /// Safe actual dimensions of the corresponding exact service member.
    pub fn service_facts(&self, ordinal: usize) -> Option<CredentialFacts> {
        self.members.get(ordinal).map(|member| member.facts)
    }
    /// Snapshot of actual logical counts at successful final admission.
    pub fn progress(&self) -> AcquisitionProgress {
        self.progress
    }
}
struct PrivateCredential(Credentials);
impl Drop for PrivateCredential {
    fn drop(&mut self) {
        self.0.ticket.zeroize();
    }
}

struct HostNet<'a, I: HostIo> {
    io: &'a I,
    client: &'a Principal,
    services: &'a [Principal],
    tgt: Principal,
    deadline: Instant,
    max_exchanges: usize,
    max_logical_bytes: u64,
    stage: AtomicUsize,
    attempts: AtomicUsize,
    sent: AtomicU64,
    received: AtomicU64,
    last_time: AtomicU64,
    lifetime_seconds: i64,
    first_failure: AtomicU64,
}
impl<I: HostIo> HostNet<'_, I> {
    fn record(&self, failure: HostFailure) -> HostFailure {
        self.record_at(failure, FailureCheckpoint::Control, None)
    }
    fn record_at(
        &self,
        failure: HostFailure,
        checkpoint: FailureCheckpoint,
        checked: Option<CheckedError>,
    ) -> HostFailure {
        let detail = match checked {
            None => 0,
            Some(CheckedError::Bounds) => 1,
            Some(CheckedError::Encoding) => 2,
            Some(CheckedError::Identity) => 3,
            Some(CheckedError::Service) => 4,
            Some(CheckedError::Algorithm) => 5,
            Some(CheckedError::Flags) => 6,
            Some(CheckedError::Validity) => 7,
        };
        let packed = u64::from(failure as u8)
            | (u64::from(checkpoint as u8) << 8)
            | (detail << 16)
            | (u64::from(self.stage.load(Ordering::Acquire) != 0) << 24);
        // One atomic publication keeps the class/checkpoint/category coherent
        // even if a caller's control callbacks run on different threads.
        let _ = self
            .first_failure
            .compare_exchange(0, packed, Ordering::AcqRel, Ordering::Acquire);
        self.failure().unwrap_or(failure)
    }
    fn diagnostic(&self) -> Option<FailureDiagnostic> {
        let packed = self.first_failure.load(Ordering::Acquire);
        let failure = match packed & 255 {
            0 => return None,
            1 => HostFailure::Policy,
            2 => HostFailure::Canceled,
            3 => HostFailure::Deadline,
            4 => HostFailure::Clock,
            5 => HostFailure::Budget,
            6 => HostFailure::Transport,
            7 => HostFailure::Protocol,
            _ => HostFailure::AlreadyStarted,
        };
        let checkpoint = match (packed >> 8) & 255 {
            1 => FailureCheckpoint::Control,
            2 => FailureCheckpoint::RequestDimensions,
            3 => FailureCheckpoint::RequestPreflight,
            4 => FailureCheckpoint::ExchangeAllowance,
            5 => FailureCheckpoint::ExternalIo,
            6 => FailureCheckpoint::OuterReplyPreflight,
            7 => FailureCheckpoint::ReplyOwnership,
            8 => FailureCheckpoint::DecryptedReplyPreflight,
            9 => FailureCheckpoint::AsProcessing,
            10 => FailureCheckpoint::ReturnedTgt,
            11 => FailureCheckpoint::CollectionOwnership,
            12 => FailureCheckpoint::TgsProcessing,
            13 => FailureCheckpoint::ReturnedService,
            14 => FailureCheckpoint::ServiceOwnership,
            15 => FailureCheckpoint::CheckedImport,
            16 => FailureCheckpoint::FinalAdmission,
            _ => FailureCheckpoint::Owner,
        };
        let checked = match (packed >> 16) & 255 {
            1 => Some(CheckedError::Bounds),
            2 => Some(CheckedError::Encoding),
            3 => Some(CheckedError::Identity),
            4 => Some(CheckedError::Service),
            5 => Some(CheckedError::Algorithm),
            6 => Some(CheckedError::Flags),
            7 => Some(CheckedError::Validity),
            _ => None,
        };
        Some(FailureDiagnostic {
            failure,
            checkpoint,
            phase: if (packed >> 24) & 1 == 0 {
                KdcPhase::As
            } else {
                KdcPhase::Tgs
            },
            checked,
        })
    }
    fn failure(&self) -> Option<HostFailure> {
        self.diagnostic().map(|diagnostic| diagnostic.failure)
    }
    fn check(&self) -> HostResult<CheckedTime> {
        if let Some(failure) = self.failure() {
            return Err(failure);
        }
        if Instant::now() >= self.deadline {
            return Err(self.record(HostFailure::Deadline));
        }
        let now = self
            .io
            .checkpoint()
            .map_err(|failure| self.record(failure))?;
        if now
            .seconds()
            .checked_add(self.lifetime_seconds)
            .is_none_or(|end| end > 253_402_300_799)
        {
            return Err(self.record(HostFailure::Clock));
        }
        let tick = u64::try_from(now.seconds())
            .ok()
            .and_then(|seconds| seconds.checked_mul(1_000_000))
            .and_then(|value| value.checked_add(u64::from(now.microseconds())))
            .ok_or_else(|| self.record(HostFailure::Clock))?;
        let result = self
            .last_time
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (tick >= old).then_some(tick)
            });
        if result.is_err() {
            return Err(self.record(HostFailure::Clock));
        }
        if Instant::now() >= self.deadline {
            return Err(self.record(HostFailure::Deadline));
        }
        Ok(now)
    }
    fn expected_service(&self) -> HostResult<&Principal> {
        let stage = self.stage.load(Ordering::Acquire);
        if stage == 0 {
            return Ok(&self.tgt);
        }
        self.services
            .get(stage - 1)
            .ok_or_else(|| self.record(HostFailure::Policy))
    }
    fn charge(
        &self,
        counter: &AtomicU64,
        bytes: usize,
        checkpoint: FailureCheckpoint,
    ) -> HostResult<()> {
        let bytes = u64::try_from(bytes)
            .map_err(|_| self.record_at(HostFailure::Budget, checkpoint, None))?;
        counter
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(bytes)
            })
            .map_err(|_| self.record_at(HostFailure::Budget, checkpoint, None))?;
        let total = self
            .sent
            .load(Ordering::Acquire)
            .checked_add(self.received.load(Ordering::Acquire))
            .ok_or_else(|| self.record_at(HostFailure::Budget, checkpoint, None))?;
        if total > self.max_logical_bytes {
            return Err(self.record_at(HostFailure::Budget, checkpoint, None));
        }
        Ok(())
    }
    fn public_error(&self, failure: HostFailure) -> super::ClientError {
        self.record(failure);
        super::ClientError::Protocol("checked Host acquisition refused".into())
    }
    fn public_error_at(
        &self,
        failure: HostFailure,
        checkpoint: FailureCheckpoint,
        checked: Option<CheckedError>,
    ) -> super::ClientError {
        self.record_at(failure, checkpoint, checked);
        super::ClientError::Protocol("checked Host acquisition refused".into())
    }
    fn progress(&self) -> AcquisitionProgress {
        AcquisitionProgress {
            exchanges: self.attempts.load(Ordering::Acquire),
            request_bytes: self.sent.load(Ordering::Acquire),
            reply_bytes: self.received.load(Ordering::Acquire),
        }
    }
}
impl<I: HostIo> Net for HostNet<'_, I> {
    type Udp = ();
    type Tcp = ();
    async fn checked_direct(&self, request: &[u8]) -> super::Result<Option<Vec<u8>>> {
        self.check().map_err(|failure| self.public_error(failure))?;
        let expected = self
            .expected_service()
            .map_err(|failure| self.public_error(failure))?;
        let is_as = self.stage.load(Ordering::Acquire) == 0;
        wire::request(request, self.client, expected, &self.tgt, is_as).map_err(|error| {
            self.public_error_at(
                HostFailure::Protocol,
                FailureCheckpoint::RequestPreflight,
                Some(error),
            )
        })?;
        if self.attempts.load(Ordering::Acquire) >= self.max_exchanges {
            return Err(self.public_error_at(
                HostFailure::Budget,
                FailureCheckpoint::ExchangeAllowance,
                None,
            ));
        }
        self.charge(
            &self.sent,
            request.len(),
            FailureCheckpoint::ExchangeAllowance,
        )
        .map_err(|failure| {
            self.public_error_at(failure, FailureCheckpoint::ExchangeAllowance, None)
        })?;
        let used = self
            .sent
            .load(Ordering::Acquire)
            .checked_add(self.received.load(Ordering::Acquire))
            .ok_or_else(|| self.public_error(HostFailure::Budget))?;
        let remaining = self
            .max_logical_bytes
            .checked_sub(used)
            .ok_or_else(|| self.public_error(HostFailure::Budget))?;
        let max_reply_bytes = usize::try_from(remaining.min(wire::MAX_MESSAGE as u64))
            .map_err(|_| self.public_error(HostFailure::Budget))?;
        if max_reply_bytes == 0 {
            return Err(self.public_error_at(
                HostFailure::Budget,
                FailureCheckpoint::ExchangeAllowance,
                None,
            ));
        }
        self.check().map_err(|failure| self.public_error(failure))?;
        // Only an actual dispatch into the caller-owned IO increments this.
        let ordinal = self.attempts.fetch_add(1, Ordering::AcqRel) + 1;
        let reply = self
            .io
            .exchange(
                request,
                ExchangeAllowance {
                    ordinal,
                    deadline: self.deadline,
                    max_reply_bytes,
                },
            )
            .await
            .map_err(|failure| {
                self.public_error_at(failure, FailureCheckpoint::ExternalIo, None)
            })?;
        // The caller owns and pays this reply. No library response allocation
        // precedes complete bounded borrowed schema/identity/algorithm checks.
        self.check().map_err(|failure| self.public_error(failure))?;
        let body = reply.as_ref();
        self.charge(
            &self.received,
            body.len(),
            FailureCheckpoint::ReplyOwnership,
        )
        .map_err(|failure| {
            self.public_error_at(failure, FailureCheckpoint::ReplyOwnership, None)
        })?;
        if body.len() > max_reply_bytes {
            return Err(self.public_error_at(
                HostFailure::Budget,
                FailureCheckpoint::ReplyOwnership,
                None,
            ));
        }
        wire::reply(body, self.client, expected, is_as).map_err(|error| {
            self.public_error_at(
                HostFailure::Protocol,
                FailureCheckpoint::OuterReplyPreflight,
                Some(error),
            )
        })?;
        self.check().map_err(|failure| self.public_error(failure))?;
        let mut owned = Vec::new();
        owned.try_reserve_exact(body.len()).map_err(|_| {
            self.public_error_at(HostFailure::Budget, FailureCheckpoint::ReplyOwnership, None)
        })?;
        owned.extend_from_slice(body);
        Ok(Some(owned))
    }
    fn checked_as_dimensions(
        &self,
        client: &Principal,
        server: &Principal,
        preauth: &[(i32, Vec<u8>)],
        info_pa: bool,
    ) -> super::Result<()> {
        self.check().map_err(|failure| self.public_error(failure))?;
        crate::checked::encoded_size::as_request(client, server, preauth, info_pa).map_err(
            |error| {
                self.public_error_at(
                    HostFailure::Protocol,
                    FailureCheckpoint::RequestDimensions,
                    Some(error),
                )
            },
        )?;
        Ok(())
    }
    fn checked_tgs_dimensions(&self, tgt: &Credentials, server: &Principal) -> super::Result<()> {
        self.check().map_err(|failure| self.public_error(failure))?;
        crate::checked::encoded_size::tgs_request(tgt, server).map_err(|error| {
            self.public_error_at(
                HostFailure::Protocol,
                FailureCheckpoint::RequestDimensions,
                Some(error),
            )
        })?;
        Ok(())
    }
    fn client_time(&self) -> super::Result<(i64, u32)> {
        self.check()
            .map(|now| (now.seconds(), now.microseconds()))
            .map_err(|failure| self.public_error(failure))
    }
    fn checked_plain_reply(&self, reply: &[u8]) -> super::Result<()> {
        self.check().map_err(|failure| self.public_error(failure))?;
        let expected = self
            .expected_service()
            .map_err(|failure| self.public_error(failure))?;
        wire::plain(reply, expected, self.stage.load(Ordering::Acquire) == 0).map_err(|error| {
            self.public_error_at(
                HostFailure::Protocol,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(error),
            )
        })?;
        self.check().map_err(|failure| self.public_error(failure))?;
        Ok(())
    }
    fn resolve(&self, _: &str) -> impl Future<Output = io::Result<Vec<SocketAddr>>> + Send {
        ready(Err(io::Error::other("checked Host no resolver")))
    }
    fn udp(&self, _: SocketAddr) -> impl Future<Output = io::Result<()>> + Send {
        ready(Err(io::Error::other("checked Host no UDP")))
    }
    fn send(&self, _: &(), _: &[u8]) -> impl Future<Output = io::Result<()>> + Send {
        ready(Err(io::Error::other("checked Host no UDP")))
    }
    fn recv(
        &self,
        _: &(),
        _: &mut [u8],
        _: Duration,
    ) -> impl Future<Output = io::Result<usize>> + Send {
        ready(Err(io::Error::other("checked Host no UDP")))
    }
    fn udp_local(&self, _: &()) -> io::Result<SocketAddr> {
        Err(io::Error::other("checked Host no UDP"))
    }
    fn connect(&self, _: SocketAddr, _: Duration) -> impl Future<Output = io::Result<()>> + Send {
        ready(Err(io::Error::other("checked Host no TCP")))
    }
    fn write_all(
        &self,
        _: &mut (),
        _: &[u8],
        _: Duration,
    ) -> impl Future<Output = io::Result<()>> + Send {
        ready(Err(io::Error::other("checked Host no TCP")))
    }
    fn read_exact(
        &self,
        _: &mut (),
        _: &mut [u8],
        _: Duration,
    ) -> impl Future<Output = io::Result<()>> + Send {
        ready(Err(io::Error::other("checked Host no TCP")))
    }
    fn tcp_local(&self, _: &()) -> io::Result<SocketAddr> {
        Err(io::Error::other("checked Host no TCP"))
    }
}

/// Single-use acquisition owner. It retains work payment even if `run` is
/// dropped. Host must stop/join actual transport before dropping this owner.
/// This type neither proves nor supplies such an external stop/join receipt.
pub struct HostAcquisition<'a, I: HostIo, F: HostFunding> {
    net: HostNet<'a, I>,
    request: AcquisitionRequest<'a>,
    funding: &'a F,
    started: bool,
    _working_payment: F::Permit,
}
impl<'a, I: HostIo, F: HostFunding> HostAcquisition<'a, I, F> {
    /// Validate borrowed authority/dimensions, then reserve before owned copies.
    pub fn new(request: AcquisitionRequest<'a>, io: &'a I, funding: &'a F) -> HostResult<Self> {
        const {
            assert!(core::mem::size_of::<F::Permit>() <= MAX_PAYMENT_LAYOUT_BYTES);
            assert!(core::mem::size_of::<I::Reply>() <= MAX_REPLY_LAYOUT_BYTES);
            assert!(core::mem::align_of::<F::Permit>() <= 16);
            assert!(core::mem::align_of::<I::Reply>() <= 16);
            assert!(core::mem::size_of::<FundedService<F::Permit>>() <= 2048);
            assert!(core::mem::size_of::<Self>() <= 4096);
        }
        let client = request.client_key.principal;
        crate::checked::principal_shape(client).map_err(|_| HostFailure::Policy)?;
        if client.name_type != 1
            || client
                .components
                .first()
                .is_none_or(|c| c == "krbtgt" || c == "WELLKNOWN")
            || request.client_key.enctype != 20
            || request.client_key.bytes.len() != 32
            || request.client_key.kvno == 0
            || request.services.is_empty()
            || request.services.len() > MAX_SERVICES
            || request.max_exchanges == 0
            || request.max_exchanges > MAX_EXCHANGES
            || request.max_logical_bytes == 0
            || request.max_logical_bytes > MAX_TOTAL_LOGICAL_BYTES
            || request.lifetime.subsec_nanos() != 0
            || !(1..=86400).contains(&request.lifetime.as_secs())
        {
            return Err(HostFailure::Policy);
        }
        for (index, service) in request.services.iter().enumerate() {
            crate::checked::principal_shape(service).map_err(|_| HostFailure::Policy)?;
            if !(1..=3).contains(&service.name_type)
                || service.realm != client.realm
                || service
                    .components
                    .first()
                    .is_none_or(|c| c == "krbtgt" || c == "WELLKNOWN")
                || request.services[..index]
                    .iter()
                    .any(|old| old.realm == service.realm && old.components == service.components)
            {
                return Err(HostFailure::Policy);
            }
        }
        if Instant::now() >= request.deadline {
            return Err(HostFailure::Deadline);
        }
        io.checkpoint()?;
        let working = funding.reserve(AllocationKind::Working, WORKING_RESERVATION_BYTES)?;
        // This exact expected TGT principal is the first owned allocation.
        let tgt = Principal::krbtgt(&client.realm);
        let net = HostNet {
            io,
            client,
            services: request.services,
            tgt,
            deadline: request.deadline,
            max_exchanges: request.max_exchanges,
            max_logical_bytes: request.max_logical_bytes,
            stage: AtomicUsize::new(0),
            attempts: AtomicUsize::new(0),
            sent: AtomicU64::new(0),
            received: AtomicU64::new(0),
            last_time: AtomicU64::new(0),
            lifetime_seconds: i64::try_from(request.lifetime.as_secs())
                .map_err(|_| HostFailure::Policy)?,
            first_failure: AtomicU64::new(0),
        };
        net.check()?;
        Ok(Self {
            net,
            request,
            funding,
            started: false,
            _working_payment: working,
        })
    }
    /// Current actual logical progress; failures do not reset or refund it.
    pub fn progress(&self) -> AcquisitionProgress {
        self.net.progress()
    }
    /// Inspect the first recorded run failure without exposing upstream strings.
    /// Constructor errors have no owner and therefore no diagnostic getter.
    pub fn failure_diagnostic(&self) -> Option<FailureDiagnostic> {
        self.net.diagnostic()
    }
    /// Await actual externally driven AS/TGS. This entry never calls `block_on`,
    /// spawns work or returns a partial set. It can be called only once.
    pub fn run(&mut self) -> impl Future<Output = HostResult<ServiceSet<F::Permit>>> {
        let future = async move {
            if self.started {
                self.net
                    .record_at(HostFailure::AlreadyStarted, FailureCheckpoint::Owner, None);
                return Err(HostFailure::AlreadyStarted);
            }
            self.started = true;
            let result = self.run_inner().await;
            result.map_err(|failure| self.net.record_at(failure, FailureCheckpoint::Owner, None))
        };
        check_run_layout(&future);
        future
    }
    async fn run_inner(&mut self) -> HostResult<ServiceSet<F::Permit>> {
        self.net.check()?;
        let client = self.request.client_key.principal;
        let key = ServiceKey::new(
            client.name(),
            client.realm.clone(),
            self.request.client_key.kvno,
            EncType::AES256CtsHmacSha384192,
            self.request.client_key.bytes.to_vec(),
        );
        let keytab = Keytab::from_keys(vec![key]);
        // No config/default/profile/cache API, network address or resolver is
        // constructed. checked_direct intercepts every selected exchange.
        let kdc = KdcClient::new(client.realm.clone(), core::iter::empty::<String>())
            .with_enctypes(&[20])
            .with_udp(false)
            .with_spake_groups(&[])
            .with_forwardable(false)
            .with_proxiable(false)
            .with_start_time(None)
            .with_renew_lifetime(None)
            .with_lifetime(self.request.lifetime);
        let tgt = PrivateCredential(
            kdc.login_with_keytab_on(&self.net, client, &keytab)
                .await
                .map_err(|_| {
                    self.net
                        .record_at(HostFailure::Protocol, FailureCheckpoint::AsProcessing, None)
                })?,
        );
        self.net.check()?;
        admit_returned(&tgt.0, client, &self.net.tgt, self.net.check()?).map_err(|failure| {
            self.net
                .record_at(failure, FailureCheckpoint::ReturnedTgt, None)
        })?;
        drop(keytab);
        let count = self.request.services.len();
        let backing = count
            .checked_mul(core::mem::size_of::<FundedService<F::Permit>>())
            .ok_or(HostFailure::Budget)?;
        let collection_payment = self
            .funding
            .reserve(AllocationKind::ServiceCollection, backing)
            .map_err(|failure| {
                self.net
                    .record_at(failure, FailureCheckpoint::CollectionOwnership, None)
            })?;
        let mut members = Vec::new();
        members.try_reserve_exact(count).map_err(|_| {
            self.net.record_at(
                HostFailure::Budget,
                FailureCheckpoint::CollectionOwnership,
                None,
            )
        })?;
        for (index, service) in self.request.services.iter().enumerate() {
            let now = self.net.check()?;
            admit_returned(&tgt.0, client, &self.net.tgt, now).map_err(|failure| {
                self.net
                    .record_at(failure, FailureCheckpoint::ReturnedTgt, None)
            })?;
            self.net.stage.store(index + 1, Ordering::Release);
            // Direct same-realm TGS, no canonicalize/referral/cache helper.
            let issued =
                PrivateCredential(kdc.tgs(&self.net, &tgt.0, service, 0).await.map_err(|_| {
                    self.net.record_at(
                        HostFailure::Protocol,
                        FailureCheckpoint::TgsProcessing,
                        None,
                    )
                })?);
            let now = self.net.check()?;
            admit_returned(&issued.0, client, service, now).map_err(|failure| {
                self.net
                    .record_at(failure, FailureCheckpoint::ReturnedService, None)
            })?;
            let bytes = issued
                .0
                .ticket
                .len()
                .checked_add(32)
                .and_then(|bytes| bytes.checked_add(SERVICE_COPY_OVERHEAD))
                .ok_or(HostFailure::Budget)?;
            let payment = self
                .funding
                .reserve(AllocationKind::ServiceCredential, bytes)
                .map_err(|failure| {
                    self.net
                        .record_at(failure, FailureCheckpoint::ServiceOwnership, None)
                })?;
            self.net.check()?;
            let credential = CheckedServiceCredential::import(
                ServiceCredentialParts {
                    client: &issued.0.client,
                    service: &issued.0.server,
                    ticket: &issued.0.ticket,
                    ticket_enctype: issued.0.ticket_enctype,
                    session_key_enctype: issued.0.session_key.enctype(),
                    session_key: issued.0.session_key.bytes(),
                    flags: issued.0.flags,
                    authtime: issued.0.authtime,
                    starttime: issued.0.starttime,
                    endtime: issued.0.endtime,
                    renew_till: issued.0.renew_till,
                },
                client,
                service,
                now,
            )
            .map_err(|error| {
                self.net.record_at(
                    HostFailure::Protocol,
                    FailureCheckpoint::CheckedImport,
                    Some(error),
                )
            })?;
            members.push(FundedService {
                credential,
                facts: credential_facts(&issued.0),
                _payment: payment,
            });
        }
        let tgt_facts = credential_facts(&tgt.0);
        drop(tgt);
        // Crypto/parser work can consume time; never publish a late set.
        let final_time = self.net.check()?;
        for member in &members {
            member.credential.validate_at(final_time).map_err(|error| {
                self.net.record_at(
                    HostFailure::Protocol,
                    FailureCheckpoint::FinalAdmission,
                    Some(error),
                )
            })?;
        }
        Ok(ServiceSet {
            members,
            progress: self.net.progress(),
            tgt_facts,
            _collection_payment: collection_payment,
        })
    }
}
fn admit_returned(
    credential: &Credentials,
    client: &Principal,
    service: &Principal,
    now: CheckedTime,
) -> HostResult<()> {
    if credential.client.realm != client.realm
        || credential.client.components != client.components
        || credential.server.realm != service.realm
        || credential.server.components != service.components
        || credential.ticket_enctype != 20
        || credential.session_key.enctype() != 20
        || credential.session_key.bytes().len() != 32
        || credential.flags & FORBIDDEN_FLAGS != 0
        || credential.renew_till.is_some()
    {
        return Err(HostFailure::Protocol);
    }
    crate::checked::preflight_ticket(&credential.ticket, service)
        .map_err(|_| HostFailure::Protocol)?;
    let start = credential.starttime.unwrap_or(credential.authtime);
    if credential.authtime < 0
        || start < credential.authtime
        || start > now.seconds()
        || credential.endtime <= start
        || credential.endtime <= now.seconds()
    {
        return Err(HostFailure::Protocol);
    }
    Ok(())
}
