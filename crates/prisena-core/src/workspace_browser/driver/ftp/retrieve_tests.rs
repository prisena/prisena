//! WP12c design-correctness tests over the real TLS transport and the
//! WP11b scripted server. Containers qualify interoperability separately.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::fake_server::{self, DataEndMode, FakeServer, PASSWORD, Script};
use super::*;
use crate::captured_copy::tests_support::{
    CountedAttempts, Harness, test_binding, test_clock, test_limits,
};
use crate::captured_copy::{
    CaptureDetail, CaptureFailureCode as Code, CaptureLimits, CaptureOutcome, CaptureProtocol,
    CaptureRequest, CaptureTarget, LengthBasis, ObservedField, UniqueCheck,
};
use crate::workspace_browser::contract::StopReason;

pub(super) struct Credentials {
    pub binding: BindingRevision,
    pub password: Vec<u8>,
    pub acquisitions: Arc<AtomicUsize>,
    pub after_acquire: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl FtpCredentialSource for Credentials {
    async fn acquire(&self, binding: &BindingRevision) -> Result<FtpCredentials, BrowserFailure> {
        self.acquisitions.fetch_add(1, Ordering::SeqCst);
        assert_eq!(binding, &self.binding);
        if let Some(hook) = &self.after_acquire {
            hook();
        }
        Ok(FtpCredentials::new(
            b"spike".to_vec(),
            self.password.clone(),
        ))
    }

    async fn admit_first_contact(&self, _: &BindingRevision) -> Result<(), BrowserFailure> {
        panic!("a captured copy cannot perform first contact")
    }
}

pub(super) fn request(endpoint: &FtpsEndpoint, limits: CaptureLimits) -> CaptureRequest {
    let mut binding = test_binding(CaptureProtocol::Ftps);
    binding.endpoint = format!("ftps://{}:{}", endpoint.host, endpoint.port);
    CaptureRequest::new(
        OperationId(7),
        CaptureProtocol::Ftps,
        binding,
        "mount-1".into(),
        CaptureTarget::new(b"/data", b"file.bin").unwrap(),
        None,
        limits,
    )
    .unwrap()
}

pub(super) fn transport(
    endpoint: FtpsEndpoint,
    trust: FtpsTrust,
    request: &CaptureRequest,
    password: &[u8],
    tls: TlsProfile,
) -> FtpDriver<Credentials> {
    FtpDriver::new(
        FtpDriverConfig {
            endpoint,
            trust,
            reporter: None,
            mlst_root_probe: false,
            binding: request.binding().clone(),
            capability_epoch: CapabilityEpoch(1),
            limits: FtpProtocolLimits::prototype(),
            passive: PassivePolicy::EpsvThenPasv,
            max_operations: 1,
            tls,
        },
        Credentials {
            binding: request.binding().clone(),
            password: password.to_vec(),
            acquisitions: Arc::default(),
            after_acquire: None,
        },
        test_clock(),
    )
    .unwrap()
}

pub(super) fn mlst(facts: &[u8]) -> Vec<u8> {
    let mut out = b"250-Listing\r\n ".to_vec();
    out.extend_from_slice(facts);
    out.extend_from_slice(b" /data/file.bin\r\n250 End\r\n");
    out
}

fn script(size: bool) -> Script {
    Script {
        mlst_reply: mlst(b"type=file;size=3;modify=20261029101112;unique=id-before;"),
        feat_reply: if size {
            b"211-Features\r\n MLST type*;size*;modify*;unique*;\r\n SIZE\r\n211 End\r\n".to_vec()
        } else {
            Script::default().feat_reply
        },
        ..Script::default()
    }
}

struct Fixture {
    server: FakeServer,
    driver: FtpDriver<Credentials>,
    harness: Harness<FtpStop>,
}

async fn fixture(script: Script) -> Fixture {
    let implicit = script.implicit;
    let server = fake_server::start(script).await;
    let endpoint = FtpsEndpoint::new(
        "127.0.0.1",
        server.addr.port(),
        if implicit {
            FtpsMode::Implicit
        } else {
            FtpsMode::Explicit
        },
    )
    .unwrap();
    let request = request(&endpoint, test_limits());
    let driver = transport(
        endpoint,
        FtpsTrust::PinnedLeafSha256(tls::sha256(server.pki.leaf.as_ref())),
        &request,
        PASSWORD,
        TlsProfile::default(),
    );
    let harness = Harness::new(&driver, request);
    Fixture {
        server,
        driver,
        harness,
    }
}

fn failure(outcome: &CaptureOutcome, code: Code) {
    assert_eq!(outcome.result.as_ref().unwrap_err().code(), code);
    assert_eq!(outcome.settlement.live(), LiveResources::default());
    assert!(!outcome.settlement.faults.any());
}

#[tokio::test]
async fn capture_ok_with_size_and_authenticated_stream_end_in_both_tls_modes() {
    for size in [true, false] {
        for (implicit, tls12) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut f = fixture(Script {
                implicit,
                tls_before_preliminary: implicit,
                ..script(size)
            })
            .await;
            f.driver = transport(
                f.driver.shared.endpoint.clone(),
                FtpsTrust::PinnedLeafSha256(tls::sha256(f.server.pki.leaf.as_ref())),
                &f.harness.request,
                PASSWORD,
                TlsProfile::for_test(tls12, true),
            );
            let outcome = f.harness.run(&f.driver).await;
            let copy = outcome.result.as_ref().unwrap();
            assert_eq!(copy.content.bytes(), b"abc");
            assert_eq!(*copy.witness.sha256(), tls::sha256(b"abc"));
            assert_eq!(
                copy.witness.basis(),
                if size {
                    LengthBasis::Exact
                } else {
                    LengthBasis::StreamEnd
                }
            );
            assert_eq!(copy.witness.unique(), UniqueCheck::Matched);
            assert_eq!(
                copy.witness.checks(),
                crate::captured_copy::CaptureChecks::required(CaptureProtocol::Ftps)
            );
            assert_eq!(copy.witness.data_connections(), 1);
            assert_eq!(f.harness.attempts.used(), 1);
            assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 1);
            assert_eq!(outcome.settlement.live(), LiveResources::default());
            assert!(!outcome.settlement.faults.any());
            assert!(f.server.wait_idle().await);
            let log = f.server.commands();
            let count = |prefix: &str| log.iter().filter(|line| line.starts_with(prefix)).count();
            assert_eq!(count("EPSV"), 1);
            assert_eq!(count("RETR /data/file.bin"), 1);
            assert_eq!(count("MLST /data/file.bin"), 2);
            assert_eq!(count("SIZE /data/file.bin"), if size { 2 } else { 0 });
            assert_eq!(count("REST"), 0);
            assert_eq!(count("PASV"), 0);
            assert_eq!(count("<data TLS resumed=true>"), 1);
            let pos = |line: &str| log.iter().position(|entry| entry == line).unwrap();
            assert!(pos("TYPE I") < pos("MLST /data/file.bin"));
            assert!(
                pos("<data close_notify>")
                    < log
                        .iter()
                        .rposition(|line| line == "MLST /data/file.bin")
                        .unwrap()
            );
            assert_eq!(count("QUIT"), 1);
            assert_eq!(count("ABOR"), 0);
            assert_eq!(outcome.settlement.cost.authentications, 1);
            assert_eq!(outcome.settlement.cost.physical_attempts, 2);
            assert!(outcome.settlement.cost.source_bytes > copy.content.length());
            assert_eq!(
                copy.witness.counters().requests,
                outcome.settlement.cost.logical_requests
            );
        }
    }
}

#[tokio::test]
async fn capture_rejects_growth_short_stream_and_stream_cap() {
    for (size, body, cap, expected) in [
        (true, b"abcd".to_vec(), 100, Code::SourceChanged),
        (true, b"ab".to_vec(), 100, Code::SourceChanged),
        (false, b"abcd".to_vec(), 3, Code::TooLarge),
    ] {
        let mut f = fixture(Script {
            body,
            ..script(size)
        })
        .await;
        let limits = CaptureLimits {
            max_bytes: cap,
            ..test_limits()
        };
        f.harness = Harness::new(&f.driver, request(&f.driver.shared.endpoint, limits));
        let outcome = f.harness.run(&f.driver).await;
        failure(&outcome, expected);
        assert!(f.server.wait_idle().await);
        assert_eq!(f.harness.attempts.used(), 1);
    }
}

#[tokio::test]
async fn capture_mlst_size_is_approximate_and_size_supplies_the_exact_length() {
    for offered in [false, true] {
        let f = fixture(Script {
            body: b"four".to_vec(),
            size_reply: b"213 4\r\n".to_vec(),
            ..script(offered)
        })
        .await;
        let outcome = f.harness.run(&f.driver).await;
        let copy = outcome.result.unwrap();
        assert_eq!(copy.content.bytes(), b"four");
        assert_eq!(copy.witness.length(), 4);
        assert_eq!(
            copy.witness.before().size.unwrap().bytes,
            if offered { 4 } else { 3 }
        );
        assert_eq!(
            copy.witness.basis(),
            if offered {
                LengthBasis::Exact
            } else {
                LengthBasis::StreamEnd
            }
        );
    }
}

#[tokio::test]
async fn capture_requires_close_notify_and_226_or_250_after_eof() {
    for (end, completion) in [
        (
            DataEndMode::FinWithoutCloseNotify,
            b"226 complete\r\n".to_vec(),
        ),
        (DataEndMode::CloseNotify, b"426 failed\r\n".to_vec()),
        (DataEndMode::CloseNotify, b"451 failed\r\n".to_vec()),
    ] {
        let f = fixture(Script {
            data_end: end,
            completion,
            ..script(true)
        })
        .await;
        failure(&f.harness.run(&f.driver).await, Code::Incomplete);
        assert_eq!(
            f.server
                .commands()
                .iter()
                .filter(|line| line.starts_with("MLST "))
                .count(),
            1
        );
    }
    let f = fixture(Script {
        completion: b"250 complete\r\n".to_vec(),
        ..script(true)
    })
    .await;
    assert!(f.harness.run(&f.driver).await.result.is_ok());
}

#[tokio::test]
async fn capture_compares_mlst_facts_and_exact_size_independently() {
    let changes = [
        (
            b"type=file;size=4;modify=20261029101112;unique=id-before;".as_slice(),
            ObservedField::Size,
        ),
        (
            b"type=file;size=3;modify=20261029101113;unique=id-before;",
            ObservedField::Modified,
        ),
        (
            b"type=file;size=3;modify=20261029101112;unique=id-after;",
            ObservedField::Unique,
        ),
        (
            b"type=file;size=3;modify=20261029101112;",
            ObservedField::Unique,
        ),
        (
            b"type=dir;size=3;modify=20261029101112;unique=id-before;",
            ObservedField::Kind,
        ),
    ];
    for (facts, field) in changes {
        let f = fixture(Script {
            mlst_after: Some(mlst(facts)),
            ..script(true)
        })
        .await;
        let outcome = f.harness.run(&f.driver).await;
        failure(&outcome, Code::SourceChanged);
        assert_eq!(
            outcome.result.unwrap_err().detail(),
            CaptureDetail::Changed(field)
        );
    }
    let f = fixture(Script {
        size_after: Some(b"213 4\r\n".to_vec()),
        ..script(true)
    })
    .await;
    failure(&f.harness.run(&f.driver).await, Code::SourceChanged);
    let f = fixture(Script {
        mlst_after: Some(b"550 disappeared\r\n".to_vec()),
        ..script(true)
    })
    .await;
    failure(&f.harness.run(&f.driver).await, Code::SourceChanged);
}

#[tokio::test]
async fn capture_hashes_long_and_empty_unique_without_silent_omission() {
    for unique in [Vec::new(), vec![b'a'; 512]] {
        let mut before = b"type=file;size=3;modify=20261029101112;unique=".to_vec();
        before.extend_from_slice(&unique);
        before.push(b';');
        let f = fixture(Script {
            mlst_reply: mlst(&before),
            ..script(false)
        })
        .await;
        assert_eq!(
            f.harness
                .run(&f.driver)
                .await
                .result
                .unwrap()
                .witness
                .unique(),
            UniqueCheck::Matched
        );
        let mut after = before.clone();
        after.insert(after.len() - 1, b'b');
        let f = fixture(Script {
            mlst_reply: mlst(&before),
            mlst_after: Some(mlst(&after)),
            ..script(false)
        })
        .await;
        failure(&f.harness.run(&f.driver).await, Code::SourceChanged);
    }
}

#[tokio::test]
async fn capture_refuses_bad_pre_observations_without_epsv_or_retr() {
    for (facts, expected) in [
        (
            b"type=dir;size=3;modify=20261029101112;".as_slice(),
            Code::NotRegularFile,
        ),
        (
            b"type=OS.unix=slink;size=3;modify=20261029101112;",
            Code::NotRegularFile,
        ),
        (b"type=file;modify=20261029101112;", Code::SizeUnavailable),
        (b"type=file;size=3;", Code::WitnessUnavailable),
        (
            b"type=file;size=3;modify=not-a-time;",
            Code::WitnessUnavailable,
        ),
        (
            b"type=file;size=1048577;modify=20261029101112;",
            Code::TooLarge,
        ),
        (
            b"type=file;type=dir;size=3;modify=20261029101112;",
            Code::Protocol,
        ),
    ] {
        let f = fixture(Script {
            mlst_reply: mlst(facts),
            ..script(true)
        })
        .await;
        failure(&f.harness.run(&f.driver).await, expected);
        assert!(
            !f.server
                .commands()
                .iter()
                .any(|line| line == "EPSV" || line.starts_with("RETR"))
        );
    }
    let f = fixture(Script {
        size_reply: b"213 1048577\r\n".to_vec(),
        ..script(true)
    })
    .await;
    failure(&f.harness.run(&f.driver).await, Code::TooLarge);
    assert!(!f.server.commands().iter().any(|line| line == "EPSV"));
}

#[tokio::test]
async fn capture_size_when_offered_never_falls_back_and_epsv_never_uses_pasv() {
    for reply in [
        b"550 unavailable\r\n".to_vec(),
        b"213 -1\r\n".to_vec(),
        b"213 18446744073709551616\r\n".to_vec(),
    ] {
        let f = fixture(Script {
            size_reply: reply,
            ..script(true)
        })
        .await;
        assert!(f.harness.run(&f.driver).await.result.is_err());
        assert!(!f.server.commands().iter().any(|line| line == "EPSV"));
    }
    let f = fixture(Script {
        epsv: false,
        ..script(true)
    })
    .await;
    assert!(f.harness.run(&f.driver).await.result.is_err());
    assert!(
        !f.server
            .commands()
            .iter()
            .any(|line| line == "PASV" || line.starts_with("RETR"))
    );
}

#[tokio::test]
async fn capture_rejects_data_certificate_change_and_non_resumed_channel() {
    let f = fixture(script(true)).await;
    f.server.rotate_data_certificate();
    failure(&f.harness.run(&f.driver).await, Code::TlsNotQualified);
    assert!(
        f.harness
            .progress
            .reports()
            .iter()
            .all(|report| report.copied == 0)
    );
    let mut f = fixture(Script {
        require_session_reuse: false,
        ..script(true)
    })
    .await;
    f.driver.shared = Arc::new(Shared {
        tls_profile: TlsProfile::for_test(false, false),
        ..Arc::try_unwrap(f.driver.shared).ok().unwrap()
    });
    failure(&f.harness.run(&f.driver).await, Code::TlsNotQualified);
    assert!(
        f.harness
            .progress
            .reports()
            .iter()
            .all(|report| report.copied == 0)
    );
}

#[tokio::test]
async fn capture_prepare_rejects_cr_lf_and_small_writes_before_secret_or_network() {
    for path in [b"file\r.bin".as_slice(), b"file\n.bin", b"file\xff.bin"] {
        let mut f = fixture(script(true)).await;
        let request = CaptureRequest::new(
            OperationId(7),
            CaptureProtocol::Ftps,
            f.harness.request.binding().clone(),
            "mount-1".into(),
            CaptureTarget::new(b"/data", path).unwrap(),
            None,
            test_limits(),
        )
        .unwrap();
        f.harness = Harness::new(&f.driver, request);
        failure(&f.harness.run(&f.driver).await, Code::UnsupportedPath);
        assert_eq!(f.harness.attempts.used(), 0);
        assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 0);
        assert_eq!(f.server.connections.load(Ordering::SeqCst), 0);
    }
    let mut f = fixture(script(true)).await;
    let limits = CaptureLimits {
        max_write_bytes: (FtpProtocolLimits::prototype().data_buffer_bytes - 1) as u64,
        ..test_limits()
    };
    f.harness = Harness::new(&f.driver, request(&f.driver.shared.endpoint, limits));
    failure(&f.harness.run(&f.driver).await, Code::Protocol);
    assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn capture_first_contact_reads_no_vault_and_stopped_runs_debit_nothing() {
    let mut f = fixture(script(true)).await;
    let endpoint = f.driver.shared.endpoint.clone();
    f.driver = transport(
        endpoint,
        FtpsTrust::Unpinned,
        &f.harness.request,
        PASSWORD,
        TlsProfile::default(),
    );
    failure(&f.harness.run(&f.driver).await, Code::TrustChanged);
    assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 0);
    assert_eq!(f.harness.attempts.used(), 0);
    assert_eq!(f.server.connections.load(Ordering::SeqCst), 0);
    let f = fixture(script(true)).await;
    f.harness.control.request_stop(StopReason::Revoked);
    failure(&f.harness.run(&f.driver).await, Code::Revoked);
    assert_eq!(f.harness.attempts.used(), 0);
    assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn capture_attempt_refusal_precedes_dns_and_tcp() {
    let mut f = fixture(script(true)).await;
    let attempts = CountedAttempts::new(0);
    f.harness = Harness::with_attempts(&f.driver, f.harness.request.clone(), Arc::clone(&attempts));
    failure(
        &f.harness.run(&f.driver).await,
        Code::ConnectionAttemptLimit,
    );
    assert_eq!(attempts.used(), 0);
    assert_eq!(f.server.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn capture_stop_during_preparation_never_debits_an_attempt() {
    let mut f = fixture(script(true)).await;
    let control = f.harness.control.clone();
    f.driver.credentials.after_acquire =
        Some(Arc::new(move || control.request_stop(StopReason::Revoked)));
    failure(&f.harness.run(&f.driver).await, Code::Revoked);
    assert_eq!(f.harness.attempts.used(), 0);
    assert_eq!(f.driver.credentials.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(f.server.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn capture_cleanup_exhaustion_retires_without_spending_fresh_attempts() {
    for (calls, bytes) in [(0, 64 * 1024), (1, 64 * 1024), (8, 1)] {
        let mut f = fixture(Script {
            slow: true,
            body: vec![0; 512 * 1024],
            size_reply: b"213 524288\r\n".to_vec(),
            mlst_reply: mlst(b"type=file;size=524288;modify=20261029101112;"),
            ..script(true)
        })
        .await;
        let limits = CaptureLimits {
            cleanup: crate::workspace_browser::contract::CleanupLimits {
                calls,
                bytes,
                ..test_limits().cleanup
            },
            ..test_limits()
        };
        f.harness = Harness::new(&f.driver, request(&f.driver.shared.endpoint, limits));
        let control = f.harness.control.clone();
        f.harness.progress.on_report(move |progress| {
            if progress.copied > 0 {
                control.request_stop(StopReason::Cancelled);
            }
        });
        let outcome = f.harness.run(&f.driver).await;
        failure(&outcome, Code::Canceled);
        assert_eq!(f.harness.attempts.used(), 1);
        assert!(outcome.settlement.cost.cleanup_calls <= calls);
        assert!(outcome.settlement.cost.cleanup_bytes <= bytes);
        assert!(f.server.wait_idle().await);
        let log = f.server.commands();
        assert!(!log.iter().any(|line| line == "NOOP" || line == "QUIT"));
        assert_eq!(
            log.iter().filter(|line| line.as_str() == "ABOR").count(),
            usize::from(calls == 1)
        );
    }
}

#[tokio::test]
async fn capture_cancel_closes_data_then_aborts_sentinels_and_quits_without_retry() {
    for replies in [
        b"426 aborted\r\n226 ok\r\n".as_slice(),
        b"226 ok\r\n426 aborted\r\n",
        b"226 complete\r\n226 aborted\r\n",
    ] {
        let f = fixture(Script {
            slow: true,
            body: vec![b'x'; 512 * 1024],
            size_reply: b"213 524288\r\n".to_vec(),
            mlst_reply: mlst(b"type=file;size=524288;modify=20261029101112;"),
            abort_replies: replies,
            ..script(true)
        })
        .await;
        let control = f.harness.control.clone();
        f.harness.progress.on_report(move |report| {
            if report.copied > 0 {
                control.request_stop(StopReason::Cancelled);
            }
        });
        let outcome = f.harness.run(&f.driver).await;
        failure(&outcome, Code::Canceled);
        assert_eq!(f.harness.attempts.used(), 1);
        assert_eq!(f.harness.authority.data_connections(), 1);
        assert!(f.server.wait_idle().await);
        let log = f.server.commands();
        let commands: Vec<_> = log
            .iter()
            .filter(|line| matches!(line.as_str(), "ABOR" | "NOOP" | "QUIT"))
            .map(String::as_str)
            .collect();
        assert_eq!(commands, ["ABOR", "NOOP", "QUIT"]);
        assert!(!log.iter().any(|line| line == "<data close_notify>"));
        assert_eq!(outcome.settlement.cost.cleanup_calls, 3);
    }
}

#[tokio::test]
async fn capture_zero_length_file_and_large_buffer_write_are_complete() {
    for body in [
        Vec::new(),
        vec![0x9a; FtpProtocolLimits::prototype().data_buffer_bytes * 2 + 17],
    ] {
        let n = body.len();
        let f = fixture(Script {
            body: body.clone(),
            size_reply: format!("213 {n}\r\n").into_bytes(),
            mlst_reply: mlst(format!("type=file;size={n};modify=20261029101112;").as_bytes()),
            ..script(true)
        })
        .await;
        assert_eq!(
            f.harness
                .run(&f.driver)
                .await
                .result
                .unwrap()
                .content
                .bytes(),
            body
        );
    }
}

fn slow_resolve(_: &str, port: u16) -> std::io::Result<Vec<std::net::SocketAddr>> {
    std::thread::sleep(Duration::from_millis(300));
    Ok(vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))])
}

#[tokio::test]
async fn capture_stop_during_dns_keeps_the_unexited_resolver_paid() {
    let f = fixture(script(true)).await;
    let endpoint =
        FtpsEndpoint::new("localhost", f.server.addr.port(), FtpsMode::Explicit).unwrap();
    let limits = CaptureLimits {
        cleanup: crate::workspace_browser::contract::CleanupLimits {
            grace: Duration::from_millis(10),
            ..test_limits().cleanup
        },
        ..test_limits()
    };
    let request = request(&endpoint, limits);
    let driver = transport(
        endpoint,
        FtpsTrust::PinnedLeafSha256(tls::sha256(f.server.pki.leaf.as_ref())),
        &request,
        PASSWORD,
        TlsProfile::default(),
    )
    .with_resolver(slow_resolve);
    let h = Harness::new(&driver, request);
    let stopper = async {
        while h.attempts.used() == 0 {
            tokio::task::yield_now().await;
        }
        h.control.request_stop(StopReason::Cancelled);
    };
    let (outcome, ()) = tokio::join!(h.run(&driver), stopper);
    assert_eq!(outcome.result.unwrap_err().code(), Code::Canceled);
    assert_eq!(outcome.settlement.live().tasks, 1);
    assert_eq!(h.attempts.used(), 1);
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(outcome.settlement.live(), LiveResources::default());
    assert_eq!(f.server.connections.load(Ordering::SeqCst), 0);
}
