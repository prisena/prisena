//! Deterministic protocol cases against the scripted fake server.
//! Evidence category: design/protocol behaviour of the client code, not
//! server interoperability (that is the container harness).

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;

use crate::client::{
    CancelToken, ControlState, Credentials, Endpoint, FtpError, Listing, PassReport, PassivePolicy,
    Secret, Session, TlsMode,
};
use crate::evidence::{Completeness, DataEnd, StopReason};
use crate::fake_server::{self, DataEndMode, FakeServer, Script};
use crate::limits::{Limits, PassBudget};
use crate::mlsd::Entry;
use crate::tls::{Trust, client_config, sha256};

fn credentials() -> Credentials {
    Credentials {
        user: b"spike".to_vec(),
        password: Secret::new(b"not-a-real-password".to_vec()),
    }
}

fn endpoint(server: &FakeServer, name: &str) -> Endpoint {
    Endpoint {
        addr: server.addr,
        server_name: ServerName::try_from(name.to_string()).unwrap(),
        mode: TlsMode::Explicit,
    }
}

fn roots(server: &FakeServer) -> Arc<rustls::ClientConfig> {
    client_config(&Trust::Roots(vec![server.pki.ca.clone()]), true).unwrap()
}

async fn connect(server: &FakeServer, limits: &Limits) -> Result<Session, FtpError> {
    Session::connect(
        &endpoint(server, "localhost"),
        roots(server),
        &credentials(),
        limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
}

async fn mlsd(session: &mut Session, budget: &PassBudget) -> (PassReport, Vec<Entry>) {
    let mut seen = Vec::new();
    let report = session
        .list_pass(
            Listing::Mlsd,
            b"/dir",
            budget,
            &CancelToken::default(),
            &mut |batch: &[Entry]| seen.extend_from_slice(batch),
        )
        .await
        .unwrap();
    (report, seen)
}

fn no_credentials_sent(server: &FakeServer) -> bool {
    !server
        .commands()
        .iter()
        .any(|line| line.starts_with("USER") || line.starts_with("PASS"))
}

#[tokio::test]
async fn explicit_mlsd_resumes_the_data_session_and_reports_server_coverage() {
    let server = fake_server::start(Script::default()).await;
    let limits = Limits::default();
    let mut session = connect(&server, &limits).await.unwrap();
    let (report, entries) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.data_end, DataEnd::TlsCloseNotify);
    assert_eq!(report.completeness, Completeness::ServerReported);
    assert_eq!(report.control_state, ControlState::Synced);
    assert_eq!(report.data_tls.as_ref().unwrap().handshake, "Resumed");
    assert_eq!(report.cdir_pdir, 1);
    let names: Vec<&[u8]> = entries.iter().map(|entry| &*entry.name).collect();
    assert_eq!(names, vec![&b"a.txt"[..], &b"sub"[..]]);
    assert_eq!(session.quit().await, Some(221));
    let log = server.commands();
    assert_eq!(log[0], "AUTH TLS");
    assert_eq!(log[1], "<control TLS established>");
    assert_eq!(
        &log[2..6],
        ["PBSZ 0", "PROT P", "USER spike", "PASS <redacted>"]
    );
    assert!(log.contains(&"<data TLS resumed=true>".to_string()));
}

#[tokio::test]
async fn refused_auth_tls_never_falls_back_to_plaintext() {
    let server = fake_server::start(Script {
        auth_reply: b"500 AUTH not understood\r\n",
        ..Script::default()
    })
    .await;
    let error = connect(&server, &Limits::default()).await.err().unwrap();
    assert!(matches!(error, FtpError::AuthTlsRefused(_)), "{error}");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(server.commands(), vec!["AUTH TLS".to_string()]);
}

#[tokio::test]
async fn plaintext_injected_after_234_is_refused() {
    let server = fake_server::start(Script {
        inject_after_auth: b"230 injected before TLS\r\n",
        ..Script::default()
    })
    .await;
    let error = connect(&server, &Limits::default()).await.err().unwrap();
    assert!(
        matches!(
            error,
            FtpError::PlaintextAfterAuth(_) | FtpError::TlsHandshake(_)
        ),
        "{error}"
    );
    assert!(no_credentials_sent(&server));
}

#[tokio::test]
async fn refused_prot_p_fails_before_credentials() {
    let server = fake_server::start(Script {
        prot_reply: b"536 PROT P not supported\r\n",
        ..Script::default()
    })
    .await;
    let error = connect(&server, &Limits::default()).await.err().unwrap();
    assert!(
        matches!(error, FtpError::DataProtectionRefused(_)),
        "{error}"
    );
    assert!(no_credentials_sent(&server));
}

#[tokio::test]
async fn untrusted_certificates_fail_before_credentials() {
    let server = fake_server::start(Script::default()).await;
    let limits = Limits::default();
    let other = fake_server::pki();
    let wrong_ca = client_config(&Trust::Roots(vec![other.ca]), true).unwrap();
    let error = Session::connect(
        &endpoint(&server, "localhost"),
        wrong_ca,
        &credentials(),
        &limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(error, FtpError::TlsHandshake(_)), "{error}");
    let error = Session::connect(
        &endpoint(&server, "wrong.test"),
        roots(&server),
        &credentials(),
        &limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(error, FtpError::TlsHandshake(_)), "{error}");
    let wrong_pin = client_config(&Trust::PinnedLeafSha256([7; 32]), true).unwrap();
    let error = Session::connect(
        &endpoint(&server, "localhost"),
        wrong_pin,
        &credentials(),
        &limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(error, FtpError::TlsHandshake(_)), "{error}");
    assert!(no_credentials_sent(&server));
    let pin = client_config(
        &Trust::PinnedLeafSha256(sha256(server.pki.leaf.as_ref())),
        true,
    )
    .unwrap();
    let mut session = Session::connect(
        &endpoint(&server, "localhost"),
        pin,
        &credentials(),
        &limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
    .unwrap();
    let (report, _) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.completeness, Completeness::ServerReported);
}

#[tokio::test]
async fn pasv_fallback_ignores_the_advertised_host() {
    let server = fake_server::start(Script {
        epsv: false,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let (report, entries) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.passive.mode, "PASV");
    assert_eq!(report.passive.epsv_reply, Some(500));
    assert_eq!(report.passive.pasv_advertised.as_deref(), Some("127.0.0.2"));
    assert!(report.passive.pasv_address_differs_from_control_peer);
    assert_eq!(entries.len(), 2);
}

#[tokio::test]
async fn fin_without_close_notify_is_never_end_evidence() {
    let server = fake_server::start(Script {
        data_end: DataEndMode::FinWithoutCloseNotify,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let (report, entries) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.data_end, DataEnd::TlsUnauthenticatedEof);
    assert_eq!(report.completion.as_ref().unwrap().0, 226);
    assert!(matches!(report.completeness, Completeness::Unknown(_)));
    assert!(!report.completeness.is_end_evidence());
    // The entries that did arrive are still delivered as observations.
    assert_eq!(entries.len(), 2);
}

#[tokio::test]
async fn failure_reply_after_clean_data_eof_is_a_failure() {
    for completion in [
        &b"451 Requested action aborted: local error\r\n"[..],
        &b"426 Connection closed; transfer aborted\r\n"[..],
    ] {
        let server = fake_server::start(Script {
            completion: completion.to_vec(),
            ..Script::default()
        })
        .await;
        let mut session = connect(&server, &Limits::default()).await.unwrap();
        let (report, _) = mlsd(&mut session, &PassBudget::default()).await;
        assert_eq!(report.data_end, DataEnd::TlsCloseNotify);
        assert!(matches!(report.completeness, Completeness::Failed { .. }));
    }
}

#[tokio::test]
async fn visible_truncation_notice_is_known_truncated() {
    let server = fake_server::start(Script {
        completion: b"226-Output truncated to 2000 matches\r\n226 end\r\n".to_vec(),
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let (report, _) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(
        report.completeness,
        Completeness::KnownTruncated {
            reported: Some(2000)
        }
    );
}

#[tokio::test]
async fn malformed_lines_stay_visible_as_client_skips() {
    let mut listing = b"type=file;size=1; ok\r\ntype=file; bare-lf\n".to_vec();
    listing.extend_from_slice(b"type=file; ");
    listing.extend(std::iter::repeat_n(b'x', 20_000));
    listing.extend_from_slice(b"\r\ntype=file;size=2; \xff\xferaw\r\n");
    let server = fake_server::start(Script {
        listing,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let (report, entries) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.completeness, Completeness::ServerReported);
    assert_eq!(report.client_skipped, 2);
    assert_eq!(report.non_utf8_names, 1);
    assert_eq!(&*entries[1].name, b"\xff\xferaw");
}

fn large_listing(entries: usize) -> Vec<u8> {
    let mut listing = Vec::with_capacity(entries * 40);
    for index in 0..entries {
        listing.extend_from_slice(format!("type=file;size={index}; f{index:08}\r\n").as_bytes());
    }
    listing
}

#[tokio::test]
async fn cancel_closes_data_then_abor_then_noop_sentinel() {
    let server = fake_server::start(Script {
        listing: large_listing(200_000),
        slow: true,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let cancel = CancelToken::default();
    let trigger = cancel.clone();
    let mut seen = 0usize;
    let report = session
        .list_pass(
            Listing::Mlsd,
            b"/big",
            &PassBudget::default(),
            &cancel,
            &mut |batch: &[Entry]| {
                seen += batch.len();
                trigger.cancel();
            },
        )
        .await
        .unwrap();
    assert_eq!(
        report.data_end,
        DataEnd::StoppedByClient(StopReason::Cancelled)
    );
    assert_eq!(
        report.completeness,
        Completeness::Partial(StopReason::Cancelled)
    );
    let abort = report.abort.as_ref().unwrap();
    let codes: Vec<u16> = abort.abort_replies.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, vec![426, 226]);
    let sentinel: Vec<u16> = abort
        .sentinel_replies
        .iter()
        .map(|(code, _)| *code)
        .collect();
    assert_eq!(sentinel, vec![200]);
    assert!(abort.noop_synced);
    assert_eq!(report.control_state, ControlState::Synced);
    assert!(seen >= 1024);
    let log = server.commands();
    let abor = log.iter().position(|line| line == "ABOR").unwrap();
    assert_eq!(log[abor + 1], "NOOP");
}

/// ProFTPD 1.3.9c answered ABOR with 226 before the transfer's 426 (5/5
/// container runs); vsftpd 3.0.5 sent 426 then 225.
#[tokio::test]
async fn sentinel_settles_server_specific_abort_orders() {
    for (replies, expected_abort, expected_sentinel) in [
        (
            &b"226 Abort successful\r\n426 Transfer aborted. Data connection closed\r\n"[..],
            vec![226],
            vec![426, 200],
        ),
        (
            &b"426 Failure writing network stream.\r\n225 No transfer to ABOR.\r\n"[..],
            vec![426, 225],
            vec![200],
        ),
    ] {
        let server = fake_server::start(Script {
            listing: large_listing(200_000),
            slow: true,
            abort_replies: replies,
            ..Script::default()
        })
        .await;
        let mut session = connect(&server, &Limits::default()).await.unwrap();
        let cancel = CancelToken::default();
        let trigger = cancel.clone();
        let report = session
            .list_pass(
                Listing::Mlsd,
                b"/big",
                &PassBudget::default(),
                &cancel,
                &mut |_: &[Entry]| trigger.cancel(),
            )
            .await
            .unwrap();
        let abort = report.abort.unwrap();
        let codes: Vec<u16> = abort.abort_replies.iter().map(|(code, _)| *code).collect();
        let sentinel: Vec<u16> = abort
            .sentinel_replies
            .iter()
            .map(|(code, _)| *code)
            .collect();
        assert_eq!(codes, expected_abort);
        assert_eq!(sentinel, expected_sentinel);
        assert_eq!(report.control_state, ControlState::Synced);
        assert_eq!(session.quit().await, Some(221));
    }
}

#[tokio::test]
async fn unanswered_abor_leaves_control_state_unknown() {
    let server = fake_server::start(Script {
        listing: large_listing(200_000),
        slow: true,
        abort_replies: b"",
        ..Script::default()
    })
    .await;
    let limits = Limits {
        abort_drain_timeout: Duration::from_millis(300),
        ..Limits::default()
    };
    let mut session = connect(&server, &limits).await.unwrap();
    let cancel = CancelToken::default();
    let trigger = cancel.clone();
    let report = session
        .list_pass(
            Listing::Mlsd,
            b"/big",
            &PassBudget::default(),
            &cancel,
            &mut |_: &[Entry]| trigger.cancel(),
        )
        .await
        .unwrap();
    assert!(matches!(report.control_state, ControlState::Unknown(_)));
    session.retire();
}

#[tokio::test]
async fn entry_budget_stops_the_pass_and_settles() {
    let server = fake_server::start(Script {
        listing: large_listing(50_000),
        slow: true,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let budget = PassBudget {
        max_entries: 3000,
        ..PassBudget::default()
    };
    let (report, entries) = mlsd(&mut session, &budget).await;
    assert_eq!(
        report.completeness,
        Completeness::Partial(StopReason::EntryBudget)
    );
    assert_eq!(entries.len(), 3000);
    assert_eq!(report.control_state, ControlState::Synced);
}

#[tokio::test]
async fn data_tls_before_150_does_not_deadlock() {
    let server = fake_server::start(Script {
        tls_before_preliminary: true,
        ..Script::default()
    })
    .await;
    let mut session = connect(&server, &Limits::default()).await.unwrap();
    let (report, _) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.completeness, Completeness::ServerReported);
}

#[tokio::test]
async fn missing_session_reuse_is_refused_by_a_reuse_requiring_server() {
    let server = fake_server::start(Script::default()).await;
    let limits = Limits::default();
    let no_resumption = client_config(&Trust::Roots(vec![server.pki.ca.clone()]), false).unwrap();
    let mut session = Session::connect(
        &endpoint(&server, "localhost"),
        no_resumption,
        &credentials(),
        &limits,
        PassivePolicy::EpsvThenPasv,
    )
    .await
    .unwrap();
    let (report, _) = mlsd(&mut session, &PassBudget::default()).await;
    assert_eq!(report.data_tls.as_ref().unwrap().handshake, "Full");
    assert_eq!(report.completeness, Completeness::Failed { code: 522 });
}

#[cfg(feature = "suppaftp-route")]
mod suppaftp_route {
    use super::*;
    use crate::supp;

    async fn supp_connect(
        server: &FakeServer,
    ) -> Result<suppaftp::tokio::AsyncRustlsFtpStream, String> {
        supp::connect(
            server.addr,
            TlsMode::Explicit,
            roots(server),
            "localhost",
            "spike",
            "not-a-real-password",
            &Limits::default(),
        )
        .await
    }

    async fn supp_mlsd(ftp: &mut suppaftp::tokio::AsyncRustlsFtpStream) -> supp::SuppPassReport {
        supp::mlsd_stream(
            ftp,
            "/dir",
            &Limits::default(),
            &PassBudget::default(),
            &CancelToken::default(),
            &mut |_: &[Entry]| {},
        )
        .await
    }

    #[tokio::test]
    async fn explicit_stream_resumes_and_reports() {
        let server = fake_server::start(Script::default()).await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let report = supp_mlsd(&mut ftp).await;
        assert_eq!(report.data_tls.as_ref().unwrap().handshake, "Resumed");
        assert_eq!(report.data_end, DataEnd::TlsCloseNotify);
        assert_eq!(report.completeness, Completeness::ServerReported);
        assert_eq!(report.entries, 2);
    }

    #[tokio::test]
    async fn refused_auth_tls_is_an_error_without_credentials() {
        let server = fake_server::start(Script {
            auth_reply: b"500 AUTH not understood\r\n",
            ..Script::default()
        })
        .await;
        assert!(supp_connect(&server).await.is_err());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(server.commands(), vec!["AUTH TLS".to_string()]);
    }

    #[tokio::test]
    async fn plaintext_injected_after_234_is_silently_discarded() {
        let server = fake_server::start(Script {
            inject_after_auth: b"230 injected before TLS\r\n",
            ..Script::default()
        })
        .await;
        // `into_secure` drops its BufReader: injected bytes vanish unreported.
        let mut ftp = supp_connect(&server).await.unwrap();
        assert_eq!(
            supp_mlsd(&mut ftp).await.completeness,
            Completeness::ServerReported
        );
    }

    #[tokio::test]
    async fn truncation_notice_is_invisible_through_finish() {
        let server = fake_server::start(Script {
            completion: b"226-Output truncated to 2000 matches\r\n226 end\r\n".to_vec(),
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let report = supp_mlsd(&mut ftp).await;
        // The library returns () for 226: the notice is lost, so the same
        // listing classifies as ServerReported instead of KnownTruncated.
        assert_eq!(report.completeness, Completeness::ServerReported);
    }

    #[tokio::test]
    async fn fin_without_close_notify_surfaces_through_transfer_stream() {
        let server = fake_server::start(Script {
            data_end: DataEndMode::FinWithoutCloseNotify,
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let report = supp_mlsd(&mut ftp).await;
        assert_eq!(report.data_end, DataEnd::TlsUnauthenticatedEof);
        assert!(!report.completeness.is_end_evidence());
        // The library's own `mlsd()` maps the same condition to BadResponse.
        let collected = supp::mlsd_collect(&mut ftp, "/dir", Duration::from_secs(5)).await;
        assert!(collected.error.is_some());
    }

    #[tokio::test]
    async fn default_pasv_trusts_the_advertised_host() {
        let server = fake_server::start(Script {
            epsv: false,
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        ftp.set_mode(suppaftp::Mode::Passive);
        // Advertised 127.0.0.2 stays on lo0 but nothing listens there.
        let attempt = tokio::time::timeout(Duration::from_secs(2), ftp.mlsd(Some("/dir"))).await;
        assert!(
            !matches!(attempt, Ok(Ok(_))),
            "connected to the advertised host"
        );
        drop(ftp);
        let mut ftp = supp_connect(&server).await.unwrap();
        ftp.set_mode(suppaftp::Mode::Passive);
        ftp.set_passive_nat_workaround(true);
        let lines = ftp.mlsd(Some("/dir")).await.unwrap();
        assert_eq!(lines.len(), 3);
    }

    #[tokio::test]
    async fn data_tls_before_150_deadlocks_the_library() {
        let server = fake_server::start(Script {
            tls_before_preliminary: true,
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let attempt = tokio::time::timeout(
            Duration::from_secs(3),
            ftp.custom_data_command("MLSD /dir", &[suppaftp::Status::AboutToSend]),
        )
        .await;
        assert!(
            attempt.is_err(),
            "the library waits for 150 before starting TLS"
        );
    }

    async fn supp_abort_then_noop(replies: &'static [u8]) -> (String, Result<(), String>) {
        let server = fake_server::start(Script {
            listing: large_listing(200_000),
            slow: true,
            abort_replies: replies,
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let cancel = CancelToken::default();
        let trigger = cancel.clone();
        let report = supp::mlsd_stream(
            &mut ftp,
            "/big",
            &Limits::default(),
            &PassBudget::default(),
            &cancel,
            &mut |_: &[Entry]| trigger.cancel(),
        )
        .await;
        let noop = ftp.noop().await.map_err(|error| supp::describe(&error));
        (report.abort.unwrap().result, noop)
    }

    #[tokio::test]
    async fn abort_leaves_a_late_reply_for_the_next_command() {
        // ProFTPD order: the ABOR reply precedes the transfer's 426.
        let (abort, noop) = supp_abort_then_noop(
            b"226 Abort successful\r\n426 Transfer aborted. Data connection closed\r\n",
        )
        .await;
        assert_eq!(abort, "ok");
        assert!(
            noop.unwrap_err().contains("426"),
            "desynchronised by one reply"
        );
    }

    #[tokio::test]
    async fn abort_reports_failure_for_a_225_acknowledgement() {
        // vsftpd order: 426 then 225; the stream is in step, the call fails.
        let (abort, noop) = supp_abort_then_noop(
            b"426 Failure writing network stream.\r\n225 No transfer to ABOR.\r\n",
        )
        .await;
        assert!(abort.contains("225"));
        assert!(noop.is_ok());
    }

    #[tokio::test]
    async fn abort_after_partial_read() {
        let server = fake_server::start(Script {
            listing: large_listing(200_000),
            slow: true,
            ..Script::default()
        })
        .await;
        let mut ftp = supp_connect(&server).await.unwrap();
        let cancel = CancelToken::default();
        let trigger = cancel.clone();
        let report = supp::mlsd_stream(
            &mut ftp,
            "/big",
            &Limits::default(),
            &PassBudget::default(),
            &cancel,
            &mut |_: &[Entry]| trigger.cancel(),
        )
        .await;
        assert_eq!(
            report.completeness,
            Completeness::Partial(StopReason::Cancelled)
        );
        assert_eq!(report.abort.as_ref().unwrap().result, "ok");
        let log = server.commands();
        assert!(log.contains(&"ABOR".to_string()));
    }
}
