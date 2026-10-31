//! Typed, sanitized capture failures (ADR-0242 item 9; WP12 research §9).
//!
//! A failure is one closed `CaptureFailureCode` plus a `Copy` `CaptureDetail`
//! made of kernel refusals, compile-time protocol step labels, reply or status
//! codes and I/O kinds only. Server text, paths, credential bytes, pins,
//! object identities and copy locations cannot enter it, so neither its Debug
//! output nor a log line can carry them. Only the code's fixed string
//! (`CaptureFailureCode::as_str`) is meant to cross into a Job failure.

use std::io;

use crate::workspace_browser::contract::{BrowserFailure, StopReason};
use crate::workspace_browser::wire::{
    BrowserErrorCode, BrowserLimitReason, BrowserQualificationReason,
};

use super::witness::CaptureCheck;

/// Why a capture failed, as the Open Job reports it (ADR-0242 item 9's "new
/// bounded failure codes"; one row of research §9 each, plus the three noted
/// below). Every `as_str` value is camelCase printable ASCII of at most 96
/// bytes (`MAX_OPERATION_FAILURE_VALUE_BYTES`). Refusals that come from a
/// profile bound (`TooLarge`, `SizeUnavailable`, `WitnessUnavailable`,
/// `NotRegularFile`) and from capacity (`DiskSpace`, `Quota`, `Busy`) happen
/// before any data byte is read (item 7).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum CaptureFailureCode {
    /// The vault was locked or its material missing or unusable when the
    /// capture acquired it (item 3). An already acquired capture finishes.
    CredentialUnavailable,
    /// No confirmed pin, first contact, or a changed host key or certificate:
    /// no copy performs first contact (item 3).
    TrustChanged,
    /// The server rejected the credentials. Not a §9 row; the Browser's
    /// `unauthorized` class.
    Unauthorized,
    /// The Binding's connection-attempt budget (four per minute, ADR-0240
    /// item 10, ADR-0241 item 11) is used up. §9 suggests `limit`
    /// (requests); the code names the budget so it cannot be read as another
    /// limit.
    ConnectionAttemptLimit,
    /// The size is above the per-copy cap, or a stream passed it.
    TooLarge,
    /// Neither an exact size nor a size fact is available.
    SizeUnavailable,
    /// No modified time (SFTP mtime, FTP `modify`) is available.
    WitnessUnavailable,
    /// The free-space floor would not hold after reservation, or a write hit
    /// `ENOSPC`.
    DiskSpace,
    /// The process quota of live copies would be exceeded.
    Quota,
    /// Concurrency (process or Binding) or a quarantine pause leaves no room.
    Busy,
    /// The name is a directory, symlink or special file.
    NotRegularFile,
    /// SFTP `NO_SUCH_FILE` or FTP 550: missing or not accessible; the two
    /// cannot be told apart (ADR-0240 item 9).
    SourceUnavailable,
    /// Authenticated access to the file was denied.
    SourceAccessDenied,
    /// The file changed during the capture: a later observation differs, EOF
    /// came before the size, data followed it, or a stream passed its exact
    /// size.
    SourceChanged,
    /// The transfer ended without its authenticated end or with bytes
    /// missing: truncation, 426/451, a short stream.
    Incomplete,
    /// The endpoint's TLS profile is not qualified (a data certificate that
    /// differs from the control certificate's pin, `PROT P` refused).
    TlsNotQualified,
    /// Malformed or incoherent protocol, or a transport that broke the
    /// kernel's contract. Explicit retry only.
    Protocol,
    /// A network failure or an individual step's timeout.
    EndpointUnavailable,
    /// The capture's own wall was exhausted.
    Deadline,
    /// The Connection was revoked or deleted during the capture.
    Revoked,
    /// The Connection, Revision, Binding or trust epoch is no longer the one
    /// the capture was issued for: open again from the current Root.
    ConnectionChanged,
    /// Cancelled: the Job, its Window or the application stopped it.
    Canceled,
    /// The target or request cannot be represented safely. Not a §9 row.
    UnsupportedPath,
    /// The local copy store failed other than by space (creation, validation,
    /// a write error other than `ENOSPC`). Not a §9 row.
    StorageUnavailable,
}

impl CaptureFailureCode {
    pub(crate) const ALL: [Self; 24] = [
        Self::CredentialUnavailable,
        Self::TrustChanged,
        Self::Unauthorized,
        Self::ConnectionAttemptLimit,
        Self::TooLarge,
        Self::SizeUnavailable,
        Self::WitnessUnavailable,
        Self::DiskSpace,
        Self::Quota,
        Self::Busy,
        Self::NotRegularFile,
        Self::SourceUnavailable,
        Self::SourceAccessDenied,
        Self::SourceChanged,
        Self::Incomplete,
        Self::TlsNotQualified,
        Self::Protocol,
        Self::EndpointUnavailable,
        Self::Deadline,
        Self::Revoked,
        Self::ConnectionChanged,
        Self::Canceled,
        Self::UnsupportedPath,
        Self::StorageUnavailable,
    ];

    /// The fixed Job failure code.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::CredentialUnavailable => "credentialUnavailable",
            Self::TrustChanged => "trustChanged",
            Self::Unauthorized => "unauthorized",
            Self::ConnectionAttemptLimit => "connectionAttemptLimit",
            Self::TooLarge => "captureTooLarge",
            Self::SizeUnavailable => "captureSizeUnavailable",
            Self::WitnessUnavailable => "captureWitnessUnavailable",
            Self::DiskSpace => "captureDiskSpace",
            Self::Quota => "captureQuota",
            Self::Busy => "captureBusy",
            Self::NotRegularFile => "captureNotRegularFile",
            Self::SourceUnavailable => "sourceUnavailable",
            Self::SourceAccessDenied => "sourceAccessDenied",
            Self::SourceChanged => "sourceChangedDuringCapture",
            Self::Incomplete => "captureIncomplete",
            Self::TlsNotQualified => "tlsListingNotQualified",
            Self::Protocol => "protocol",
            Self::EndpointUnavailable => "endpointUnavailable",
            Self::Deadline => "captureDeadline",
            Self::Revoked => "revoked",
            Self::ConnectionChanged => "connectionChanged",
            Self::Canceled => "canceled",
            Self::UnsupportedPath => "unsupportedPath",
            Self::StorageUnavailable => "captureStorageUnavailable",
        }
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
    Limits,
    /// The request, transport and authority name different protocols or
    /// captures.
    Mismatch,
}

/// Why an observation was not admitted (all before any data byte).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmissionRefusal {
    NotRegularFile,
    SizeUnknown,
    TooLarge,
    ModifiedUnknown,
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
    /// A transfer was sealed without its connection attempt.
    AttemptMissing,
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
    None,
    /// A stop request ended the capture.
    Stopped(StopReason),
    Request(RequestRefusal),
    Admission(AdmissionRefusal),
    Sink(SinkRefusal),
    /// The after-observation differs from the admitted one.
    Changed(ObservedField),
    /// The transport did not claim a check its protocol requires (item 4).
    MissingCheck(CaptureCheck),
    /// The transport opened other than its protocol's data connections.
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

    /// Maps a Browser Driver failure that a reused transport path produced:
    /// the fixed recovery classes keep their meaning, and an ambiguous FTP
    /// 550 (`UnknownCause`) stays `sourceUnavailable`.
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
                Some(BrowserLimitReason::Requests) => Code::ConnectionAttemptLimit,
                Some(BrowserLimitReason::Deadline) => Code::Deadline,
                Some(
                    BrowserLimitReason::ResourceCapacity | BrowserLimitReason::QuarantineCapacity,
                ) => Code::Busy,
                _ => Code::Protocol,
            },
            BrowserErrorCode::UnsupportedPath => Code::UnsupportedPath,
            BrowserErrorCode::NotFound | BrowserErrorCode::UnknownCause => Code::SourceUnavailable,
            BrowserErrorCode::Cancelled => Code::Canceled,
            BrowserErrorCode::Protocol
            | BrowserErrorCode::ContinuationInvalid
            | BrowserErrorCode::FeedGap => Code::Protocol,
        };
        Self::transport(code, step, None)
    }

    pub(crate) const fn code(&self) -> CaptureFailureCode {
        self.code
    }

    pub(crate) const fn detail(&self) -> CaptureDetail {
        self.detail
    }

    /// Whether a stop request ended the capture.
    pub(crate) const fn is_stop(&self) -> bool {
        matches!(self.detail, CaptureDetail::Stopped(_))
    }
}
