//! Typed, sanitized capture failures (ADR-0242 item 9; WP12 research §9).
//!
//! A failure is one closed `CaptureFailureCode` plus a `Copy` `CaptureDetail`
//! made of kernel refusals, compile-time protocol step labels, reply or status
//! codes and I/O kinds only. Server text, paths, credential bytes, pins,
//! object identities and copy locations cannot enter it, so neither its Debug
//! output nor a log line can carry them. Only the code's fixed string
//! (`CaptureFailureCode::as_str`) is meant to cross into a Job failure, under
//! the fixed subject `CAPTURE_FAILURE_SUBJECT`, so the pair stays distinct
//! from Browser and Worker failures that share a code string.

use std::io;

use crate::connection_registry::ConnectionAvailability;
#[cfg(test)]
use crate::connection_registry::ftps_access::FtpsAcquisitionError;
use crate::connection_registry::sftp_access::SftpAcquisitionError;
use crate::workspace_browser::contract::{BrowserFailure, StopReason};
use crate::workspace_browser::wire::{
    BrowserErrorCode, BrowserLimitReason, BrowserQualificationReason,
};
use prisena_format_plugin_contract::captured_copy::CapturedCopyProvenanceError;

use super::witness::CaptureCheck;

/// The Job failure subject of every capture failure (printable ASCII, at
/// most `MAX_OPERATION_FAILURE_VALUE_BYTES`).
pub(crate) const CAPTURE_FAILURE_SUBJECT: &str = "capturedCopy";

/// Declares the code enum, its `ALL` list and its strings from one list, so
/// `ALL` cannot miss a code.
macro_rules! capture_failure_codes {
    (
        $(#[$meta:meta])*
        pub(crate) enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident => $text:literal,)+
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        pub(crate) enum $name {
            $($(#[$variant_meta])* $variant,)+
        }

        impl $name {
            /// Every code, in declaration order (generated with the enum).
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The fixed Job failure code.
            pub(crate) const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }
        }
    };
}

capture_failure_codes! {
    /// Why a capture failed, as the Open Job reports it under
    /// `CAPTURE_FAILURE_SUBJECT` (ADR-0242 item 9's "new bounded failure
    /// codes"; one row of research §9 each, plus the three noted below).
    /// Every `as_str` value is camelCase printable ASCII of at most 96 bytes
    /// (`MAX_OPERATION_FAILURE_VALUE_BYTES`). Refusals that come from a
    /// profile bound (`TooLarge`, `SizeUnavailable`, `WitnessUnavailable`,
    /// `NotRegularFile`) and from capacity (`DiskSpace`, `Quota`, `Busy`)
    /// happen before any data byte is read (item 7).
    pub(crate) enum CaptureFailureCode {
        /// The vault was locked or its material missing or unusable when the
        /// capture acquired it (item 3). An already acquired capture finishes.
        CredentialUnavailable => "credentialUnavailable",
        /// No confirmed pin, first contact, an unresolved observation, or a
        /// changed host key or certificate: no copy performs first contact
        /// (item 3).
        TrustChanged => "trustChanged",
        /// The server rejected the credentials. Not a §9 row; the Browser's
        /// `unauthorized` class.
        Unauthorized => "unauthorized",
        /// The Binding's connection-attempt budget (four per minute, ADR-0240
        /// item 10, ADR-0241 item 11) is used up. Only a `ConnectionAttempts`
        /// implementation that knows the refusal is that budget (not the
        /// request rate) reports it. §9 suggests `limit` (requests); the code
        /// names the budget so it cannot be read as another limit.
        ConnectionAttemptLimit => "connectionAttemptLimit",
        /// The size is above the per-copy cap, or a stream passed it.
        TooLarge => "captureTooLarge",
        /// Neither an exact size nor a size fact is available, or SFTP
        /// reported no exact size.
        SizeUnavailable => "captureSizeUnavailable",
        /// No modified time (SFTP mtime, FTP `modify`) is available, or none
        /// a copy's provenance can state (a precision coarser than seconds or
        /// unknown, outside 0001–9999, or SFTP beyond whole 32-bit seconds).
        WitnessUnavailable => "captureWitnessUnavailable",
        /// The free-space floor would not hold after reservation, or a write
        /// hit `ENOSPC`.
        DiskSpace => "captureDiskSpace",
        /// The process quota of live copies would be exceeded.
        Quota => "captureQuota",
        /// Concurrency, the request rate or a quarantine pause leaves no room.
        Busy => "captureBusy",
        /// The name is a directory, symlink or special file.
        NotRegularFile => "captureNotRegularFile",
        /// SFTP `NO_SUCH_FILE` or FTP 550 before the transfer: missing or not
        /// accessible; the two cannot be told apart (ADR-0240 item 9).
        SourceUnavailable => "sourceUnavailable",
        /// Authenticated access to the file was denied.
        SourceAccessDenied => "sourceAccessDenied",
        /// The file changed during the capture: an observation differs, a
        /// final check found it gone, EOF came before the size, data followed
        /// it, or a stream passed its exact size.
        SourceChanged => "sourceChangedDuringCapture",
        /// The transfer ended without its authenticated end or with bytes
        /// missing: truncation, 426/451, a short stream.
        Incomplete => "captureIncomplete",
        /// The endpoint's TLS profile is not qualified for a copy (a data
        /// certificate that differs from the control certificate's pin,
        /// `PROT P` refused). §9 suggests `tlsListingNotQualified`; a copy is
        /// not a listing.
        TlsNotQualified => "captureTlsNotQualified",
        /// Malformed or incoherent protocol, a transport that broke the
        /// kernel's contract, or another internal fault. Explicit retry only.
        Protocol => "protocol",
        /// A network failure or an individual step's timeout.
        EndpointUnavailable => "endpointUnavailable",
        /// The capture's own wall was exhausted.
        Deadline => "captureDeadline",
        /// The Connection was revoked or deleted during the capture.
        Revoked => "revoked",
        /// The Connection, Revision, Binding or trust epoch is no longer the
        /// one the capture was issued for: open again from the current Root.
        ConnectionChanged => "connectionChanged",
        /// Cancelled: the Job, its Window or the application stopped it.
        Canceled => "canceled",
        /// The target path cannot be represented safely. Not a §9 row.
        UnsupportedPath => "unsupportedPath",
        /// The local copy store failed other than by space (creation,
        /// validation, a write error other than `ENOSPC`). Not a §9 row.
        StorageUnavailable => "captureStorageUnavailable",
    }
}

/// Which part of a request was refused before any work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RequestRefusal {
    /// A Connection, Revision, Binding or Mount identifier.
    Binding,
    /// The endpoint display.
    Endpoint,
    /// Trust epoch 0: no confirmed pin.
    Unpinned,
    MountPath,
    RelativePath,
    PathTooLong,
    /// Incoherent limits (an internal fault).
    Limits,
    /// The request, transport, authority, admission, sink or stop control
    /// belong to different captures (an internal fault).
    Mismatch,
}

/// Why an observation was not admitted (all before any data byte).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmissionRefusal {
    NotRegularFile,
    SizeUnknown,
    TooLarge,
    ModifiedUnknown,
    /// SFTP without an exact size: no copy over SFTP rests on a stream end.
    SizeInexact,
    /// A modified time no provenance can state (`provenance`).
    ModifiedPrecision,
}

/// Why the sink refused a write or its seal. A refusal poisons the sink.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SinkRefusal {
    /// One write above `max_write_bytes`.
    ChunkTooLarge,
    /// `offset + len` overflows.
    Overflow,
    /// Past the exact expected length.
    BeyondExpectedLength,
    /// Past the cap of a stream-end capture.
    BeyondCap,
    /// Bytes already accepted, or waiting out of order, would be written
    /// again.
    Overlap,
    /// An out-of-order write past `window_end`.
    OutsideWindow,
    /// The out-of-order chunks would exceed the reorder budget.
    ReorderFull,
    /// The seal found bytes missing.
    Incomplete,
    /// A write's future was dropped before it completed: its bytes were
    /// never accepted, so the copy cannot be complete.
    Abandoned,
}

/// The observation field that differed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ObservedField {
    Kind,
    Size,
    Modified,
    Unique,
}

/// Why the capture authority refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthorityRefusal {
    /// A second connection attempt for one capture (item 3: one connection).
    AttemptRepeated,
    /// A transfer or data connection without its connection attempt.
    AttemptMissing,
    /// A data connection beyond the protocol's (item 7: FTPS exactly one,
    /// SFTP none).
    DataConnection,
    /// The capture's wall had passed.
    Deadline,
    /// The cleanup allowance, deadline or one-ticket-at-a-time rule.
    CleanupCapacity,
    /// The process id domain is exhausted.
    Identifiers,
}

/// The sanitized detail of a failure: never server text, a path, credential
/// bytes, a pin, an object identity or a copy location.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaptureDetail {
    /// A stop request ended the capture.
    Stopped(StopReason),
    Request(RequestRefusal),
    Admission(AdmissionRefusal),
    Sink(SinkRefusal),
    /// A later observation differs from the admitted one.
    Changed(ObservedField),
    /// A check its protocol requires was not passed (item 4): not claimed by
    /// the transport, or not seen by the kernel.
    MissingCheck(CaptureCheck),
    /// The protocol's data connections were not exactly opened.
    DataConnections,
    Authority(AuthorityRefusal),
    /// A transport step by compile-time label (for example `"sftp.fstat"`)
    /// with an optional reply or status code. The label must be a literal.
    Transport {
        step: &'static str,
        code: Option<u32>,
    },
    /// A local or network I/O error kind at a step.
    Io {
        step: &'static str,
        kind: io::ErrorKind,
    },
    /// A sealed witness's provenance broke the contract's rule (an
    /// internal fault: the admission refuses what a copy cannot state).
    Provenance(CapturedCopyProvenanceError),
    /// The copy's twin is not an unnamed, read-only regular file of exactly
    /// the sealed length, so it cannot be delivered.
    TwinNotDeliverable,
}

/// One typed capture failure. `Copy`, and printable without leaking (see the
/// module documentation).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CaptureFailure {
    code: CaptureFailureCode,
    detail: CaptureDetail,
}

impl CaptureFailure {
    pub(crate) const fn new(code: CaptureFailureCode, detail: CaptureDetail) -> Self {
        Self { code, detail }
    }

    pub(crate) const fn request(code: CaptureFailureCode, reason: RequestRefusal) -> Self {
        Self::new(code, CaptureDetail::Request(reason))
    }

    /// A stop request, under the code its reason gives (item 8): cancelling
    /// the Job, closing its Window or quitting is `canceled`; revoking or
    /// deleting the Connection `revoked`; the capture wall `captureDeadline`;
    /// a Rebinding `connectionChanged`; capacity `captureBusy`.
    pub(crate) const fn stopped(reason: StopReason) -> Self {
        let code = match reason {
            StopReason::Cancelled | StopReason::OwnerReleased => CaptureFailureCode::Canceled,
            StopReason::Revoked => CaptureFailureCode::Revoked,
            StopReason::Deadline => CaptureFailureCode::Deadline,
            StopReason::Rebinding => CaptureFailureCode::ConnectionChanged,
            StopReason::Capacity => CaptureFailureCode::Busy,
        };
        Self::new(code, CaptureDetail::Stopped(reason))
    }

    /// A transport step's failure, with an optional reply or status code.
    /// A check that fails after the transfer began (for example the final
    /// `LSTAT` answering `NO_SUCH_FILE`) is `SourceChanged`, never
    /// `SourceUnavailable`.
    pub(crate) const fn transport(
        code: CaptureFailureCode,
        step: &'static str,
        reply: Option<u32>,
    ) -> Self {
        Self::new(code, CaptureDetail::Transport { step, code: reply })
    }

    /// An I/O failure at a step.
    pub(crate) const fn io(
        code: CaptureFailureCode,
        step: &'static str,
        kind: io::ErrorKind,
    ) -> Self {
        Self::new(code, CaptureDetail::Io { step, kind })
    }

    /// Maps a Browser Driver failure that a reused transport path produced.
    /// The fixed recovery classes keep their meaning:
    /// - an ambiguous FTP 550 (`UnknownCause`) stays `sourceUnavailable`;
    /// - `ContinuationInvalid` is how the application reports a Connection,
    ///   Revision, Binding or trust epoch that is no longer current, so it is
    ///   `connectionChanged`;
    /// - `Limit` on `Requests` is the request rate or the attempt budget, and
    ///   this mapping cannot tell which: it is `captureBusy`, never
    ///   `connectionAttemptLimit`.
    pub(crate) fn from_browser(failure: &BrowserFailure, step: &'static str) -> Self {
        use CaptureFailureCode as Code;
        if failure.qualification_reason == Some(BrowserQualificationReason::TlsListingNotQualified)
        {
            return Self::transport(Code::TlsNotQualified, step, None);
        }
        let code = match failure.code {
            BrowserErrorCode::CredentialUnavailable | BrowserErrorCode::Expired => {
                Code::CredentialUnavailable
            }
            BrowserErrorCode::Unauthorized => Code::Unauthorized,
            BrowserErrorCode::Revoked => Code::Revoked,
            BrowserErrorCode::PermissionDenied => Code::SourceAccessDenied,
            BrowserErrorCode::EndpointUnavailable | BrowserErrorCode::Throttled => {
                Code::EndpointUnavailable
            }
            BrowserErrorCode::OperationExpired => Code::Deadline,
            BrowserErrorCode::TrustChanged => Code::TrustChanged,
            BrowserErrorCode::Limit => match failure.limiting_axis {
                Some(BrowserLimitReason::Deadline) => Code::Deadline,
                Some(
                    BrowserLimitReason::Requests
                    | BrowserLimitReason::ResourceCapacity
                    | BrowserLimitReason::QuarantineCapacity,
                ) => Code::Busy,
                _ => Code::Protocol,
            },
            BrowserErrorCode::UnsupportedPath => Code::UnsupportedPath,
            BrowserErrorCode::NotFound | BrowserErrorCode::UnknownCause => Code::SourceUnavailable,
            BrowserErrorCode::Cancelled => Code::Canceled,
            BrowserErrorCode::ContinuationInvalid => Code::ConnectionChanged,
            BrowserErrorCode::Protocol | BrowserErrorCode::FeedGap => Code::Protocol,
        };
        Self::transport(code, step, None)
    }

    /// Maps a refused SFTP acquisition (`begin_sftp_acquisition`, `resolve`).
    pub(crate) fn from_sftp_acquisition(error: SftpAcquisitionError) -> Self {
        let code = match error {
            SftpAcquisitionError::ConfigurationChanged => CaptureFailureCode::ConnectionChanged,
            SftpAcquisitionError::TrustUnresolved => CaptureFailureCode::TrustChanged,
            SftpAcquisitionError::CredentialUnavailable(availability) => {
                credential_code(availability)
            }
            SftpAcquisitionError::ObservationCapacity => CaptureFailureCode::Busy,
        };
        Self::transport(code, "sftp.acquire", None)
    }

    /// Maps a refused FTPS acquisition (`begin_ftps_acquisition`, `resolve`).
    #[cfg(test)]
    pub(crate) fn from_ftps_acquisition(error: FtpsAcquisitionError) -> Self {
        let code = match error {
            FtpsAcquisitionError::ConfigurationChanged => CaptureFailureCode::ConnectionChanged,
            FtpsAcquisitionError::TrustUnresolved => CaptureFailureCode::TrustChanged,
            FtpsAcquisitionError::CredentialUnavailable(availability) => {
                credential_code(availability)
            }
            FtpsAcquisitionError::ObservationCapacity => CaptureFailureCode::Busy,
        };
        Self::transport(code, "ftps.acquire", None)
    }

    pub(crate) const fn code(&self) -> CaptureFailureCode {
        self.code
    }

    #[cfg(test)]
    pub(crate) const fn detail(&self) -> CaptureDetail {
        self.detail
    }

    /// Whether a stop request ended the capture.
    #[cfg(test)]
    pub(crate) const fn is_stop(&self) -> bool {
        matches!(self.detail, CaptureDetail::Stopped(_))
    }
}

/// A revoked Binding is `revoked`; any other unavailable material is
/// `credentialUnavailable`.
fn credential_code(availability: ConnectionAvailability) -> CaptureFailureCode {
    match availability {
        ConnectionAvailability::Revoked => CaptureFailureCode::Revoked,
        _ => CaptureFailureCode::CredentialUnavailable,
    }
}
