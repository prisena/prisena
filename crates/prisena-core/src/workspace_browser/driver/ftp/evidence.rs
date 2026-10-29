//! End-of-listing evidence: how the data stream ended and what the control
//! completion reply said (complete design §6.4, B06/B21).
//!
//! Only a data connection that ended with an authenticated TLS
//! `close_notify` followed by EOF, together with a 226/250 completion reply,
//! is a legal end. A bare TCP FIN, a missing reply, a failure reply after a
//! clean data end (426/451) or an out-of-protocol reply (225, another 1xx)
//! never is. A legal end is still only what the server reported; a
//! recognized truncation notice can only lower it to KnownTruncated.

use super::failure::{DataEndKind, FtpDetail, FtpError, FtpStep};
use super::reply::Reply;
use crate::workspace_browser::wire::BrowserErrorCode;

/// How the data stream ended, as observed by the client.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DataEnd {
    /// TLS `close_notify` received, then EOF: an authenticated end.
    TlsCloseNotify,
    Incomplete(DataEndKind),
}

/// A legal protocol end and what its completion reply disclosed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LegalEnd {
    pub completion_code: u16,
    /// Pure-FTPd `MSG_LS_TRUNCATED` ("Output truncated to %u matches").
    pub truncated: bool,
    pub truncation_limit: Option<u64>,
    /// Pure-FTPd `MSG_LS_SUCCESS` ("%u matches total"): lines it sent, not a
    /// coverage proof (it silently skips names it cannot list).
    pub reported_total: Option<u64>,
}

/// Classifies a started listing transfer from its data end and the control
/// completion reply that followed it.
pub(crate) fn classify(data_end: DataEnd, completion: &Reply) -> Result<LegalEnd, FtpError> {
    if !matches!(completion.code, 226 | 250) {
        return Err(FtpError::reply(FtpStep::Completion, completion.code));
    }
    match data_end {
        DataEnd::TlsCloseNotify => {}
        DataEnd::Incomplete(kind @ (DataEndKind::UnauthenticatedEof | DataEndKind::Tls)) => {
            return Err(FtpError::protocol(FtpDetail::DataEnd(kind)));
        }
        DataEnd::Incomplete(kind) => {
            return Err(FtpError::new(
                BrowserErrorCode::EndpointUnavailable,
                FtpDetail::DataEnd(kind),
            ));
        }
    }
    let truncation = known_truncation(&completion.text);
    Ok(LegalEnd {
        completion_code: completion.code,
        truncated: truncation.is_some(),
        truncation_limit: truncation.flatten(),
        reported_total: reported_total(&completion.text),
    })
}

/// Pure-FTPd's English truncation notice in a success reply. A localized
/// server is not recognised; that only fails to detect truncation, so the
/// recognition is used to lower a basis, never to raise one.
pub(crate) fn known_truncation(text: &[u8]) -> Option<Option<u64>> {
    let needle = b"Output truncated to ";
    let at = find(text, needle)?;
    Some(leading_number(&text[at + needle.len()..]))
}

pub(crate) fn reported_total(text: &[u8]) -> Option<u64> {
    let at = find(text, b" matches total")?;
    let digits_start = text[..at]
        .iter()
        .rposition(|byte| !byte.is_ascii_digit())
        .map_or(0, |position| position + 1);
    leading_number(&text[digits_start..at])
}

fn find(text: &[u8], needle: &[u8]) -> Option<usize> {
    text.windows(needle.len())
        .position(|window| window == needle)
}

fn leading_number(text: &[u8]) -> Option<u64> {
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    if digits == 0 || digits > 20 {
        return None;
    }
    text[..digits].iter().try_fold(0u64, |out, digit| {
        out.checked_mul(10)?.checked_add(u64::from(digit - b'0'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(code: u16, text: &[u8]) -> Reply {
        Reply {
            code,
            text: text.to_vec(),
            lines: 1,
        }
    }

    #[test]
    fn recognises_pure_ftpd_messages_only_as_disclosed() {
        assert_eq!(
            known_truncation(b"226-Output truncated to 2000 matches\n226 end"),
            Some(Some(2000))
        );
        assert_eq!(reported_total(b"226 16 matches total"), Some(16));
        assert_eq!(known_truncation(b"226 Transfer complete"), None);
        assert_eq!(reported_total(b"226 Transfer complete"), None);
    }

    #[test]
    fn only_close_notify_and_226_or_250_are_a_legal_end() {
        for code in [226, 250] {
            let end = classify(DataEnd::TlsCloseNotify, &reply(code, b"ok")).unwrap();
            assert!(!end.truncated);
        }
        for code in [200, 225, 150, 125] {
            let error = classify(DataEnd::TlsCloseNotify, &reply(code, b"?")).unwrap_err();
            assert_eq!(error.code, BrowserErrorCode::Protocol);
        }
        let truncated = classify(
            DataEnd::TlsCloseNotify,
            &reply(226, b"226 Output truncated to 2000 matches"),
        )
        .unwrap();
        assert_eq!(
            (truncated.truncated, truncated.truncation_limit),
            (true, Some(2000))
        );
    }

    #[test]
    fn a_failure_after_a_clean_data_end_is_never_completion() {
        // B06: 426/451 after close_notify, as scripted fake servers send them.
        for code in [426, 451] {
            let error = classify(DataEnd::TlsCloseNotify, &reply(code, b"aborted")).unwrap_err();
            assert_eq!(error.code, BrowserErrorCode::EndpointUnavailable);
            assert_eq!(
                error.detail,
                FtpDetail::Reply {
                    step: FtpStep::Completion,
                    code
                }
            );
        }
    }

    #[test]
    fn an_unauthenticated_eof_is_never_completion_even_with_226() {
        let error = classify(
            DataEnd::Incomplete(DataEndKind::UnauthenticatedEof),
            &reply(226, b"226 Transfer complete"),
        )
        .unwrap_err();
        assert_eq!(error.code, BrowserErrorCode::Protocol);
        assert_eq!(
            error.detail,
            FtpDetail::DataEnd(DataEndKind::UnauthenticatedEof)
        );
        let idle = classify(
            DataEnd::Incomplete(DataEndKind::IdleTimeout),
            &reply(226, b"226 ok"),
        )
        .unwrap_err();
        assert_eq!(idle.code, BrowserErrorCode::EndpointUnavailable);
    }
}
