//! Scripted control and data peers for the captured-copy lifecycle.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::atomic::AtomicU64;

use rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

use super::*;
use crate::capture::{CapturedFile, CopyDestination, CopyRefusal, CopyWriter, MAX_CAPTURE_BYTES};

const BODY: &[u8] = b"ftps capture fixture";
const FACTS: &[u8] =
    b"250-Listing\r\n type=file;size=19;modify=20261124010000.020;unique=; /file.pq\r\n250 End\r\n";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    Clean,
    BareFin,
    BadEnd,
    Changed,
    TooLong,
    SourceBudget,
    FullHandshake,
    EpsvRefused,
    Canceled,
    Revoked,
}

#[derive(Default)]
struct Destination {
    reservation: AtomicU64,
}

struct Writer(Vec<u8>);

impl CopyDestination for Destination {
    fn reserve(&self, bytes: u64) -> Result<Box<dyn CopyWriter>, CopyRefusal> {
        assert_eq!(self.reservation.swap(bytes, Ordering::AcqRel), 0);
        Ok(Box::new(Writer(Vec::new())))
    }
}

impl CopyWriter for Writer {
    fn append(&mut self, bytes: &[u8]) -> Result<(), CopyRefusal> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn seal(self: Box<Self>, bytes: u64) -> Result<CapturedFile, CopyRefusal> {
        use std::io::Write;
        assert_eq!(bytes, self.0.len() as u64);
        let mut temporary = tempfile::NamedTempFile::new().unwrap();
        temporary.write_all(&self.0).unwrap();
        let descriptor = File::open(temporary.path()).unwrap();
        let release_witness = File::open(temporary.path()).unwrap();
        drop(temporary);
        Ok(CapturedFile {
            descriptor,
            release_witness,
            size: bytes,
            sha256: tls::sha256(&self.0),
            quota: Arc::new(()),
        })
    }
}

async fn settled_control(
    mut control: BufReader<impl AsyncRead + AsyncWrite + Unpin>,
    outcome: Outcome,
) {
    if matches!(
        outcome,
        Outcome::BareFin
            | Outcome::BadEnd
            | Outcome::Canceled
            | Outcome::FullHandshake
            | Outcome::TooLong
    ) {
        expect_command(&mut control, "ABOR\r\n").await;
        reply(&mut control, b"426 Aborted\r\n226 Released\r\n").await;
        expect_command(&mut control, "NOOP\r\n").await;
        reply(&mut control, b"225 Older reply\r\n200 Synchronized\r\n").await;
    }
    if outcome != Outcome::Revoked {
        expect_command(&mut control, "QUIT\r\n").await;
        reply(&mut control, b"221 Closing\r\n").await;
    }
    match control.read(&mut [0]).await {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
            ) => {}
        other => panic!("unexpected command after settlement: {other:?}"),
    }
}

async fn run(outcome: Outcome, size_offered: bool) -> Result<Reply<FtpsCopy>, StorageError> {
    let control_socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let data_socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let data_port = data_socket.local_addr().unwrap().port();
    let endpoint = FtpsEndpoint::new(
        "127.0.0.1".into(),
        control_socket.local_addr().unwrap().port(),
        "fixture".into(),
        FtpsMode::Implicit,
    )
    .unwrap();
    let pki = super::super::test_pki::pki();
    let pin = tls::sha256(pki.leaf.as_ref());
    let credentials = source("ftps-copy-fixture", 1, Some(pin), "fixture-only");
    let control_tls =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![pki.leaf], pki.key.into())
            .unwrap();
    let mut data_tls = control_tls.clone();
    if outcome == Outcome::FullHandshake {
        data_tls.session_storage = rustls::server::ServerSessionMemoryCache::new(32);
    }
    let control_tls = TlsAcceptor::from(Arc::new(control_tls));
    let data_tls = TlsAcceptor::from(Arc::new(data_tls));
    let (signal_ready, ready) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut control = BufReader::new(
            control_tls
                .accept(control_socket.accept().await.unwrap().0)
                .await
                .unwrap(),
        );
        reply(&mut control, b"220 Ready\r\n").await;
        for (command, response) in [
            ("PBSZ 0\r\n", b"200 Protected\r\n".as_slice()),
            ("PROT P\r\n", b"200 Protected\r\n"),
            ("USER fixture\r\n", b"331 Password needed\r\n"),
            ("PASS fixture-only\r\n", b"230 Signed in\r\n"),
            (
                "FEAT\r\n",
                if size_offered {
                    b"211-Features\r\n MLST type*;size*;modify*;\r\n SIZE\r\n211 End\r\n"
                } else {
                    b"211-Features\r\n MLST type*;size*;modify*;\r\n211 End\r\n"
                },
            ),
            ("TYPE I\r\n", b"200 Binary\r\n"),
            ("MLST /file.pq\r\n", FACTS),
        ] {
            expect_command(&mut control, command).await;
            reply(&mut control, response).await;
        }
        if size_offered {
            expect_command(&mut control, "SIZE /file.pq\r\n").await;
            reply(&mut control, b"213 20\r\n").await;
        }
        if outcome == Outcome::SourceBudget {
            settled_control(control, outcome).await;
            return;
        }
        expect_command(&mut control, "EPSV\r\n").await;
        if outcome == Outcome::EpsvRefused {
            reply(&mut control, b"502 No EPSV\r\n").await;
            settled_control(control, outcome).await;
            return;
        }
        reply(
            &mut control,
            format!("229 Passive (|||{data_port}|)\r\n").as_bytes(),
        )
        .await;
        expect_command(&mut control, "RETR /file.pq\r\n").await;
        reply(&mut control, b"150 Sending\r\n").await;
        let mut data = data_tls
            .accept(data_socket.accept().await.unwrap().0)
            .await
            .unwrap();
        match outcome {
            Outcome::Canceled | Outcome::Revoked => {
                signal_ready.send(()).unwrap();
                // The data socket must close before the first control cleanup.
                assert!(data.read(&mut [0]).await.is_err());
            }
            Outcome::FullHandshake => {}
            Outcome::TooLong => {
                data.write_all(&[BODY, b"!"].concat()).await.unwrap();
                data.flush().await.unwrap();
            }
            _ => {
                data.write_all(BODY).await.unwrap();
                data.flush().await.unwrap();
                if outcome != Outcome::BareFin {
                    data.shutdown().await.unwrap();
                }
            }
        }
        drop(data);
        match outcome {
            Outcome::BadEnd => reply(&mut control, b"451 Transfer failed\r\n").await,
            Outcome::Clean | Outcome::Changed => {
                reply(&mut control, b"226 Complete\r\n").await;
                expect_command(&mut control, "MLST /file.pq\r\n").await;
                let changed = b"250-Listing\r\n type=file;size=19;modify=20261124010000.021;unique=x; /file.pq\r\n250 End\r\n";
                reply(
                    &mut control,
                    if outcome == Outcome::Changed {
                        changed
                    } else {
                        FACTS
                    },
                )
                .await;
                if size_offered {
                    expect_command(&mut control, "SIZE /file.pq\r\n").await;
                    reply(&mut control, b"213 20\r\n").await;
                }
            }
            _ => {}
        }
        settled_control(control, outcome).await;
    });

    let access = Arc::new(StorageAccess::new().unwrap());
    let key = credentials.key.clone();
    let session = access
        .ftps_session(key.clone(), endpoint, Some(pin), credentials)
        .unwrap();
    let scope = RequestScope {
        session,
        operation: access
            .begin_operation(
                session,
                if outcome == Outcome::SourceBudget {
                    LIST_DIRECTORY_ENVELOPE
                } else {
                    FTPS_CAPTURE_ENVELOPE
                },
                None,
            )
            .unwrap(),
    };
    let destination = Arc::new(Destination::default());
    let request = FtpsCopyRequest {
        scope,
        locator: RemoteLocator::relative("file.pq".into()).unwrap(),
        destination: destination.clone(),
    };
    let copy = async {
        let operation = access.copy_ftps(request);
        if matches!(outcome, Outcome::Canceled | Outcome::Revoked) {
            tokio::join!(operation, async {
                ready.await.unwrap();
                if outcome == Outcome::Revoked {
                    access.revoke_session_key(&key);
                } else {
                    access.cancel_operation(scope.operation);
                }
            })
            .0
        } else {
            operation.await
        }
    };
    let (result, server) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(copy, server)
    })
    .await
    .unwrap();
    server.unwrap();
    access.finish_operation(scope.operation);
    assert_eq!(
        destination.reservation.load(Ordering::Acquire),
        if outcome == Outcome::SourceBudget {
            0
        } else if size_offered {
            BODY.len() as u64
        } else {
            MAX_CAPTURE_BYTES
        }
    );
    result
}

#[tokio::test]
async fn capture_reserves_the_original_source_bytes_before_retr_and_accounts_a_failed_body() {
    let no_budget = run(Outcome::SourceBudget, true).await.unwrap_err();
    assert_eq!(
        no_budget.reason,
        StorageFailure::Limit(LimitAxis::SourceBytes)
    );
    assert_eq!(no_budget.usage.source_bytes, 0);

    let overlong = run(Outcome::TooLong, true).await.unwrap_err();
    assert_eq!(overlong.reason, StorageFailure::SourceChanged);
    assert_eq!(overlong.usage.source_bytes, BODY.len() as u64);
}

#[tokio::test]
async fn capture_requires_resumption_and_prefers_binary_size_to_mlst_estimate() {
    for size_offered in [true, false] {
        let accepted = run(Outcome::Clean, size_offered).await.unwrap();
        let mut observed = [0; BODY.len()];
        accepted
            .value
            .file
            .descriptor
            .read_exact_at(&mut observed, 0)
            .unwrap();
        assert_eq!(&observed, BODY);
        assert_eq!(accepted.value.file.sha256, tls::sha256(BODY));
        assert_eq!(accepted.value.exact_length, size_offered);
        assert!(accepted.value.unique_compared);
        assert_eq!(accepted.value.modified.nanoseconds, 20_000_000);
        assert_eq!(accepted.usage.sign_ins, 1);
        assert_eq!(accepted.usage.source_bytes, BODY.len() as u64);
    }
}

#[tokio::test]
async fn capture_refuses_untrusted_transfer_tails_and_changed_observations() {
    for (outcome, reason) in [
        (
            Outcome::BareFin,
            StorageFailure::Copy(CopyRefusal::EarlyEnd),
        ),
        (Outcome::BadEnd, StorageFailure::Copy(CopyRefusal::EarlyEnd)),
        (Outcome::Changed, StorageFailure::SourceChanged),
        (
            Outcome::FullHandshake,
            StorageFailure::Copy(CopyRefusal::TlsNotQualified),
        ),
        (
            Outcome::EpsvRefused,
            StorageFailure::Copy(CopyRefusal::TlsNotQualified),
        ),
        (Outcome::Canceled, StorageFailure::Canceled),
        (Outcome::Revoked, StorageFailure::Revoked),
    ] {
        assert_eq!(
            run(outcome, true).await.unwrap_err().reason,
            reason,
            "{outcome:?}"
        );
    }
}

#[tokio::test]
#[ignore = "requires an owned stock FTPS fixture"]
async fn stock_fixed_parquet_uses_the_authenticated_data_channel() {
    let port = std::env::var("PRISENA_FTPS_TEST_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let mode = match std::env::var("PRISENA_FTPS_TEST_MODE").unwrap().as_str() {
        "explicit" => FtpsMode::Explicit,
        "implicit" => FtpsMode::Implicit,
        _ => panic!("fixture TLS mode"),
    };
    let machine_listing = std::env::var("PRISENA_FTPS_TEST_MLSD").unwrap() == "yes";
    let exact = std::env::var("PRISENA_FTPS_TEST_SERVER").unwrap() != "pure-ftpd-no-size";
    let password_path = PathBuf::from(std::env::var_os("PRISENA_FTPS_TEST_PASSWORD_FILE").unwrap());
    let password = Zeroizing::new(std::fs::read_to_string(password_path).unwrap());
    let password = password.trim_end_matches(['\r', '\n']);
    let endpoint = FtpsEndpoint::new("127.0.0.1".into(), port, "spike".into(), mode).unwrap();
    let access = StorageAccess::new().unwrap();
    access.set_vault_locked(true);
    let first = source("ftps-copy-stock", 0, None, password);
    let locator = RemoteLocator::relative("parquet-copy/demo.parquet".into()).unwrap();
    let first_scope = scope(&access, &endpoint, Arc::clone(&first));
    let refusal = access
        .copy_ftps(FtpsCopyRequest {
            scope: first_scope,
            locator: locator.clone(),
            destination: Arc::new(Destination::default()),
        })
        .await
        .unwrap_err();
    assert_eq!(refusal.reason, StorageFailure::TrustChanged);
    assert_eq!(refusal.usage.sign_ins, 0);
    assert_eq!(first.borrowed.load(Ordering::Acquire), 0);
    assert!(lock(&first.observed).is_empty());
    access.finish_operation(first_scope.operation);

    let first_scope = scope(&access, &endpoint, Arc::clone(&first));
    let refusal = access
        .list(list(first_scope, "small", 4))
        .await
        .unwrap_err();
    assert_eq!(refusal.reason, StorageFailure::TrustChanged);
    assert_eq!(first.borrowed.load(Ordering::Acquire), 0);
    let pin = lock(&first.observed)[0].0.sha256;
    access.finish_operation(first_scope.operation);
    access.set_vault_locked(false);

    let pinned = source("ftps-copy-stock", 1, Some(pin), password);
    let session = access
        .ftps_session(pinned.key.clone(), endpoint, Some(pin), pinned.clone())
        .unwrap();
    let scope = RequestScope {
        session,
        operation: access
            .begin_operation(session, FTPS_CAPTURE_ENVELOPE, None)
            .unwrap(),
    };
    let destination = Arc::new(Destination::default());
    let result = access
        .copy_ftps(FtpsCopyRequest {
            scope,
            locator,
            destination: destination.clone(),
        })
        .await;
    access.finish_operation(scope.operation);
    assert_eq!(Arc::strong_count(&destination), 1);
    assert_eq!(pinned.borrowed.load(Ordering::Acquire), 1);
    if !machine_listing {
        let refusal = result.unwrap_err();
        assert_eq!(
            refusal.reason,
            StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable)
        );
        assert_eq!(refusal.usage.source_bytes, 0);
        assert_eq!(destination.reservation.load(Ordering::Acquire), 0);
        return;
    }
    let copied = result.unwrap();
    let expected = include_bytes!("../../../../../test-data/prisena-demo.parquet");
    let mut body = vec![0; expected.len()];
    copied
        .value
        .file
        .descriptor
        .read_exact_at(&mut body, 0)
        .unwrap();
    assert_eq!(body.as_slice(), expected);
    assert_eq!(copied.value.file.size, expected.len() as u64);
    assert_eq!(copied.value.file.sha256, tls::sha256(expected));
    assert_eq!(copied.value.exact_length, exact);
    assert_eq!(copied.usage.sign_ins, 1);
    assert_eq!(copied.usage.source_bytes, expected.len() as u64);
    assert_eq!(
        destination.reservation.load(Ordering::Acquire),
        if exact {
            expected.len() as u64
        } else {
            MAX_CAPTURE_BYTES
        }
    );
}
