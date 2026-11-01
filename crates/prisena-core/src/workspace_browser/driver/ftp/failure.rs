//! Sanitized failure classification of the FTPS Driver.
//!
//! A failure carries the contract's fixed `BrowserErrorCode` plus a `Copy`
//! detail made of protocol steps, reply codes and I/O kinds only. Server
//! reply text, paths and credential bytes never enter it, so neither Debug
//! output nor a later log line can leak them.

use std::fmt;
use std::io;

use crate::workspace_browser::contract::{BrowserFailure, StopReason, TicketRefusal};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason};

/// The protocol step a timeout, reply or I/O failure belongs to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FtpStep {
    Reservation,
    Credential,
    Resolve,
    Connect,
    ControlTls,
    Greeting,
    AuthTls,
    Pbsz,
    Prot,
    User,
    Pass,
    Feat,
    /// The Mounted Root Check's MLST probe of the Mount path (WP11b).
    Mlst,
    Type,
    Size,
    Epsv,
    Pasv,
    DataConnect,
    DataTls,
    Preliminary,
    Data,
    Completion,
    Abort,
    Noop,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReplyBound {
    LineTooLong,
    TooManyLines,
    TooLarge,
    Malformed,
}

/// How a data stream ended without an authenticated close.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DataEndKind {
    /// TCP FIN without TLS `close_notify`: a possible truncation, never an end.
    UnauthenticatedEof,
    IdleTimeout,
    /// TLS record or alert failure on the data connection.
    Tls,
    Io(io::ErrorKind),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthorityRefusal {
    Admission,
    Completion,
    InvalidTicket(TicketRefusal),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FtpDetail {
    Io {
        step: FtpStep,
        kind: io::ErrorKind,
    },
    Timeout(FtpStep),
    /// A reply the step does not accept.
    Reply {
        step: FtpStep,
        code: u16,
    },
    ReplyBound {
        step: FtpStep,
        bound: ReplyBound,
    },
    /// The peer closed the control connection before a complete reply.
    ControlClosed(FtpStep),
    /// Bytes followed the 234 reply before the TLS handshake (injection).
    PlaintextAfterAuthTls,
    /// Certificate or pin verification refused the peer: a control
    /// connection's first contact or changed certificate (always reported
    /// for review), or a roots path-validation failure.
    Certificate(FtpStep),
    /// The handshake signature did not verify with the presented
    /// certificate's key (WP11b review P2-1); nothing was reported.
    CertificateKeyNotProven(FtpStep),
    /// The presented certificate cannot verify a handshake signature at all
    /// (an X.509 v1 certificate, an unsupported key); nothing was reported.
    CertificateUnusable(FtpStep),
    /// A data connection did not present the certificate the verified
    /// control connection did (WP11b review P1-1). `USER`/`PASS` had gone
    /// over the verified control connection; nothing on the data connection
    /// was used. The endpoint is not qualified, never a trust change.
    DataCertificateMismatch,
    /// The Mounted Root Check's MLST probe named something other than a
    /// directory; the listing never started.
    NotDirectory,
    /// Another TLS handshake or record failure.
    Tls(FtpStep),
    /// A user name or password contains CR, LF or NUL.
    CredentialNotRepresentable,
    /// FEAT answered without MLST, so the server offers no MLSD.
    MachineListingNotAdvertised,
    PassiveMalformed(FtpStep),
    /// EPSV is not implemented and PASV cannot address an IPv6 peer.
    PassiveUnavailableOnIpv6,
    DataEnd(DataEndKind),
    Limit(BrowserLimitReason),
    Stopped(StopReason),
    /// The finite operation's own wall deadline.
    OperationExpired,
    Authority(AuthorityRefusal),
    InvalidLocator,
    InvalidDemand,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct FtpError {
    pub code: BrowserErrorCode,
    pub axis: Option<BrowserLimitReason>,
    pub detail: FtpDetail,
}

impl fmt::Debug for FtpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {:?}", self.code, self.detail)?;
        if let Some(axis) = self.axis {
            write!(formatter, " ({axis:?})")?;
        }
        Ok(())
    }
}

impl FtpError {
    pub(crate) fn new(code: BrowserErrorCode, detail: FtpDetail) -> Self {
        Self {
            code,
            axis: None,
            detail,
        }
    }

    pub(crate) fn limit(axis: BrowserLimitReason) -> Self {
        Self {
            code: BrowserErrorCode::Limit,
            axis: Some(axis),
            detail: FtpDetail::Limit(axis),
        }
    }

    pub(crate) fn stopped(reason: StopReason) -> Self {
        Self::new(BrowserErrorCode::Cancelled, FtpDetail::Stopped(reason))
    }

    pub(crate) fn expired() -> Self {
        Self {
            code: BrowserErrorCode::OperationExpired,
            axis: Some(BrowserLimitReason::Deadline),
            detail: FtpDetail::OperationExpired,
        }
    }

    /// An individual connect, reply or data wait timed out. Only the Slice
    /// wall is `OperationExpired`.
    pub(crate) fn timeout(step: FtpStep) -> Self {
        Self::new(
            BrowserErrorCode::EndpointUnavailable,
            FtpDetail::Timeout(step),
        )
    }

    pub(crate) fn io(step: FtpStep, error: &io::Error) -> Self {
        Self::new(
            BrowserErrorCode::EndpointUnavailable,
            FtpDetail::Io {
                step,
                kind: error.kind(),
            },
        )
    }

    pub(crate) fn protocol(detail: FtpDetail) -> Self {
        Self::new(BrowserErrorCode::Protocol, detail)
    }

    pub(crate) fn is_stop(&self) -> bool {
        matches!(self.detail, FtpDetail::Stopped(_))
    }

    pub(crate) fn browser_failure(&self) -> BrowserFailure {
        BrowserFailure {
            qualification_reason: match self.detail {
                FtpDetail::MachineListingNotAdvertised
                | FtpDetail::Reply {
                    step: FtpStep::Preliminary,
                    code: 500 | 502 | 504,
                } => Some(
                    crate::workspace_browser::wire::BrowserQualificationReason::MachineListingUnavailable,
                ),
                FtpDetail::Reply {
                    step: FtpStep::AuthTls | FtpStep::Pbsz | FtpStep::Prot,
                    code: 500..=599,
                }
                | FtpDetail::DataCertificateMismatch => Some(
                    crate::workspace_browser::wire::BrowserQualificationReason::TlsListingNotQualified,
                ),
                _ => None,
            },
            omissions: Default::default(),
            code: self.code,
            limiting_axis: self.axis,
        }
    }

    pub(crate) fn from_authority(failure: BrowserFailure, refusal: AuthorityRefusal) -> Self {
        Self {
            code: failure.code,
            axis: failure.limiting_axis,
            detail: FtpDetail::Authority(refusal),
        }
    }

    /// A reply the step cannot accept, mapped to the fixed recovery classes:
    /// transient 4xx backs off, `550` stays ambiguous (missing or denied),
    /// security refusals end the profile and unknown replies are protocol
    /// errors, never an empty directory.
    pub(crate) fn reply(step: FtpStep, code: u16) -> Self {
        use BrowserErrorCode::*;
        let detail = FtpDetail::Reply { step, code };
        let class = match (step, code) {
            (_, 421) | (FtpStep::Greeting, 120) => EndpointUnavailable,
            (FtpStep::User | FtpStep::Pass, 332 | 500..=599) => Unauthorized,
            (FtpStep::AuthTls | FtpStep::Pbsz | FtpStep::Prot, 500..=599) => UnsupportedPath,
            (_, 400..=499) => EndpointUnavailable,
            (_, 530) => PermissionDenied,
            (_, 550) => UnknownCause,
            (FtpStep::Preliminary, 500 | 502 | 504) => UnsupportedPath,
            (FtpStep::Preliminary, 501 | 553) => UnsupportedPath,
            (FtpStep::Epsv | FtpStep::Pasv, 500..=599) => UnsupportedPath,
            _ => Protocol,
        };
        Self::new(class, detail)
    }
}

/// Classifies a failed TLS handshake or record: a control certificate the
/// leaf verifier refused (first contact, change, no proof of key, unusable)
/// or a roots refusal awaits trust attention as TrustChanged; a data
/// certificate that differs from the verified control certificate is a
/// NotQualified endpoint; other TLS failures are protocol errors; a
/// transport failure is endpoint unavailability.
pub(crate) fn tls_failure(step: FtpStep, error: &io::Error) -> FtpError {
    use super::tls::LeafRefusal;
    if error
        .get_ref()
        .is_some_and(|e| e.is::<super::network::NetworkLimit>())
    {
        return FtpError::limit(BrowserLimitReason::ProtocolInput);
    }
    let rustls = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match rustls.and_then(LeafRefusal::of) {
        Some(LeafRefusal::KeyNotProven) => {
            return FtpError::new(
                BrowserErrorCode::TrustChanged,
                FtpDetail::CertificateKeyNotProven(step),
            );
        }
        Some(LeafRefusal::Unusable) => {
            return FtpError::new(
                BrowserErrorCode::TrustChanged,
                FtpDetail::CertificateUnusable(step),
            );
        }
        Some(LeafRefusal::DataCertificateMismatch) => {
            return FtpError::new(
                BrowserErrorCode::UnsupportedPath,
                FtpDetail::DataCertificateMismatch,
            );
        }
        None => {}
    }
    match rustls {
        Some(
            rustls::Error::InvalidCertificate(_)
            | rustls::Error::NoCertificatesPresented
            | rustls::Error::InvalidCertRevocationList(_),
        ) => FtpError::new(BrowserErrorCode::TrustChanged, FtpDetail::Certificate(step)),
        Some(_) => FtpError::protocol(FtpDetail::Tls(step)),
        None => FtpError::io(step, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_codes_keep_ambiguity_and_never_mean_empty() {
        use BrowserErrorCode::*;
        for (step, code, expected) in [
            (FtpStep::Greeting, 421, EndpointUnavailable),
            (FtpStep::AuthTls, 500, UnsupportedPath),
            (FtpStep::AuthTls, 534, UnsupportedPath),
            (FtpStep::Prot, 536, UnsupportedPath),
            (FtpStep::User, 530, Unauthorized),
            (FtpStep::Pass, 530, Unauthorized),
            (FtpStep::Pass, 332, Unauthorized),
            (FtpStep::Preliminary, 550, UnknownCause),
            (FtpStep::Preliminary, 500, UnsupportedPath),
            (FtpStep::Preliminary, 425, EndpointUnavailable),
            (FtpStep::Preliminary, 530, PermissionDenied),
            (FtpStep::Completion, 451, EndpointUnavailable),
            (FtpStep::Completion, 426, EndpointUnavailable),
            (FtpStep::Completion, 522, Protocol),
            (FtpStep::Completion, 225, Protocol),
            (FtpStep::Completion, 150, Protocol),
            (FtpStep::Epsv, 502, UnsupportedPath),
        ] {
            assert_eq!(
                FtpError::reply(step, code).code,
                expected,
                "{step:?} {code}"
            );
        }
    }

    #[test]
    fn certificate_refusals_await_trust_repair() {
        let certificate = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer),
        );
        assert_eq!(
            tls_failure(FtpStep::ControlTls, &certificate).code,
            BrowserErrorCode::TrustChanged
        );
        let alert = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::AlertReceived(rustls::AlertDescription::HandshakeFailure),
        );
        assert_eq!(
            tls_failure(FtpStep::ControlTls, &alert).code,
            BrowserErrorCode::Protocol
        );
        let reset = io::Error::from(io::ErrorKind::ConnectionReset);
        assert_eq!(
            tls_failure(FtpStep::DataTls, &reset).code,
            BrowserErrorCode::EndpointUnavailable
        );
    }
}
