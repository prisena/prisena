//! End-of-listing evidence shared by both routes.

use crate::mlsd::ParseCounters;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub enum StopReason {
    Cancelled,
    EntryBudget,
    ByteBudget,
    Deadline,
}

/// How the data stream ended, as observed by the client.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub enum DataEnd {
    /// TLS `close_notify` received, then EOF: an authenticated end.
    TlsCloseNotify,
    /// TCP FIN without `close_notify` on a protected data connection.
    TlsUnauthenticatedEof,
    /// EOF of an unprotected data connection (never produced by these
    /// routes; kept so that a plaintext profile cannot reach ServerReported).
    PlainEof,
    IdleTimeout,
    Error(String),
    StoppedByClient(StopReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub enum Completeness {
    /// Protocol-valid end with a success reply; coverage is what the server
    /// reported, not a verified complete directory.
    ServerReported,
    /// The server said it truncated the listing.
    KnownTruncated { reported: Option<u64> },
    /// The end cannot be trusted (unauthenticated EOF, missing reply, ...).
    Unknown(String),
    /// A failure reply ended the transfer.
    Failed { code: u16 },
    /// The client stopped before the end.
    Partial(StopReason),
}

impl Completeness {
    pub fn is_end_evidence(&self) -> bool {
        matches!(self, Self::ServerReported | Self::KnownTruncated { .. })
    }
}

/// Pure-FTPd `MSG_LS_TRUNCATED` ("Output truncated to %u matches") in a
/// success reply. A localized server is not recognised; that only fails to
/// detect truncation, so it must never be used to upgrade a basis.
pub fn known_truncation(text: &[u8]) -> Option<Option<u64>> {
    let needle = b"Output truncated to ";
    let at = text
        .windows(needle.len())
        .position(|window| window == needle)?;
    Some(leading_number(&text[at + needle.len()..]))
}

/// Pure-FTPd `MSG_LS_SUCCESS` ("%u matches total").
pub fn reported_total(text: &[u8]) -> Option<u64> {
    let needle = b" matches total";
    let at = text
        .windows(needle.len())
        .position(|window| window == needle)?;
    let digits_start = text[..at]
        .iter()
        .rposition(|byte| !byte.is_ascii_digit())
        .map_or(0, |position| position + 1);
    leading_number(&text[digits_start..at])
}

fn leading_number(text: &[u8]) -> Option<u64> {
    let digits: Vec<u8> = text
        .iter()
        .copied()
        .take_while(u8::is_ascii_digit)
        .collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

/// Classifies one listing from its data end, its completion reply (code and
/// text, if the route can see it) and client counters.
pub fn classify(
    data_end: &DataEnd,
    completion: Option<(u16, Option<&[u8]>)>,
    _counters: &ParseCounters,
) -> Completeness {
    if let DataEnd::StoppedByClient(reason) = data_end {
        return Completeness::Partial(*reason);
    }
    let Some((code, text)) = completion else {
        return Completeness::Unknown("no completion reply".into());
    };
    // Only 226/250 complete a listing transfer. Another positive code (for
    // example 225, an ABOR acknowledgement) or a second preliminary reply is
    // out of protocol here; a 4xx/5xx is a failure.
    match code {
        226 | 250 => {}
        400..=599 => return Completeness::Failed { code },
        _ => {
            return Completeness::Unknown(format!("unexpected reply {code} ends the transfer"));
        }
    }
    match data_end {
        DataEnd::TlsCloseNotify => {}
        DataEnd::TlsUnauthenticatedEof => {
            return Completeness::Unknown(
                "data connection ended by TCP FIN without TLS close_notify".into(),
            );
        }
        DataEnd::PlainEof => {
            return Completeness::Unknown(
                "unprotected data connection: end not authenticated".into(),
            );
        }
        DataEnd::IdleTimeout => return Completeness::Unknown("data idle timeout".into()),
        DataEnd::Error(error) => return Completeness::Unknown(format!("data error: {error}")),
        DataEnd::StoppedByClient(_) => unreachable!(),
    }
    match text {
        Some(text) => match known_truncation(text) {
            Some(reported) => Completeness::KnownTruncated { reported },
            None => Completeness::ServerReported,
        },
        // The route hides the reply text: truncation notices are invisible.
        None => Completeness::ServerReported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_pure_ftpd_messages() {
        assert_eq!(
            known_truncation(b"226-Output truncated to 2000 matches"),
            Some(Some(2000))
        );
        assert_eq!(reported_total(b"226 12 matches total"), Some(12));
        assert_eq!(known_truncation(b"226 Transfer complete"), None);
    }

    #[test]
    fn only_226_and_250_complete_a_listing() {
        let counters = ParseCounters::default();
        for code in [226, 250] {
            assert_eq!(
                classify(
                    &DataEnd::TlsCloseNotify,
                    Some((code, Some(b"ok"))),
                    &counters
                ),
                Completeness::ServerReported
            );
        }
        for code in [200, 225, 150] {
            assert!(matches!(
                classify(
                    &DataEnd::TlsCloseNotify,
                    Some((code, Some(b"?"))),
                    &counters
                ),
                Completeness::Unknown(_)
            ));
        }
        assert_eq!(
            classify(&DataEnd::PlainEof, Some((226, Some(b"ok"))), &counters),
            Completeness::Unknown("unprotected data connection: end not authenticated".into())
        );
    }

    #[test]
    fn unauthenticated_eof_is_never_end_evidence() {
        let counters = ParseCounters::default();
        let basis = classify(
            &DataEnd::TlsUnauthenticatedEof,
            Some((226, Some(b"226 Transfer complete"))),
            &counters,
        );
        assert!(!basis.is_end_evidence());
        let failed = classify(
            &DataEnd::TlsCloseNotify,
            Some((451, Some(b"451 local error"))),
            &counters,
        );
        assert_eq!(failed, Completeness::Failed { code: 451 });
    }
}
