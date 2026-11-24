use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use rustls::ServerConfig;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use super::*;
use crate::OperationUsage;

#[derive(Clone, Copy)]
enum DataEnd {
    Completed,
    Interrupted,
    Canceled,
    RevokedDuringAbort,
}

struct Fixture {
    endpoint: FtpsEndpoint,
    source: Arc<FixtureSource>,
    waiting: oneshot::Receiver<()>,
    abort_started: oneshot::Receiver<()>,
    release: oneshot::Sender<()>,
    commands: tokio::task::JoinHandle<Vec<String>>,
}

async fn expect_command(socket: &mut BufReader<impl AsyncRead + Unpin>, command: &str) {
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert_eq!(line, command);
}

async fn reply(socket: &mut BufReader<impl AsyncRead + AsyncWrite + Unpin>, response: &[u8]) {
    socket.get_mut().write_all(response).await.unwrap();
}

async fn fixture(end: DataEnd, cleanup: bool) -> Fixture {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let data_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let data_port = data_listener.local_addr().unwrap().port();
    let endpoint = FtpsEndpoint::new(
        "127.0.0.1".into(),
        listener.local_addr().unwrap().port(),
        "fixture".into(),
        FtpsMode::Implicit,
    )
    .unwrap();
    let pki = super::super::test_pki::pki();
    let pin = Sha256::digest(pki.leaf.as_ref()).into();
    let source = source("ftps-browse", 1, Some(pin), "fixture-only");
    let tls = TlsAcceptor::from(Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![pki.leaf], pki.key.into())
            .unwrap(),
    ));
    let (signal, waiting) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    let (notify_abort, abort_started) = oneshot::channel();
    let commands = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut control = BufReader::new(tls.accept(tcp).await.unwrap());
        reply(&mut control, b"220 Ready\r\n").await;
        for (command, response) in [
            ("PBSZ 0\r\n", b"200 Protected\r\n".as_slice()),
            ("PROT P\r\n", b"200 Protected\r\n"),
            ("USER fixture\r\n", b"331 Password needed\r\n"),
            ("PASS fixture-only\r\n", b"230 Signed in\r\n"),
            (
                "FEAT\r\n",
                b"211-Features\r\n MLST type*;size*;\r\n211 End\r\n",
            ),
            ("TYPE I\r\n", b"200 Binary\r\n"),
        ] {
            expect_command(&mut control, command).await;
            reply(&mut control, response).await;
        }
        expect_command(&mut control, "EPSV\r\n").await;
        reply(
            &mut control,
            format!("229 Entering Extended Passive Mode (|||{data_port}|)\r\n").as_bytes(),
        )
        .await;
        expect_command(&mut control, "MLSD /owned\r\n").await;
        reply(&mut control, b"150 Starting\r\n").await;
        let (tcp, _) = data_listener.accept().await.unwrap();
        let mut data = tls.accept(tcp).await.unwrap();
        let mut rows = Vec::new();
        for row in 0..BROWSE_WINDOW_ENTRIES {
            rows.extend_from_slice(format!("type=file;size=1; row-{row}\r\n").as_bytes());
        }
        // This incomplete window must only appear after authenticated EOF
        // and success on the control socket.
        rows.extend_from_slice(b"type=file;size=1; last\r\n");
        if matches!(end, DataEnd::Interrupted) {
            rows.extend_from_slice(b"unrepresentable trailing line\r\n");
        }
        data.write_all(&rows).await.unwrap();
        data.flush().await.unwrap();
        signal.send(()).unwrap();
        let mut commands = Vec::new();
        match end {
            DataEnd::Completed => {
                wait.await.unwrap();
                data.shutdown().await.unwrap();
                drop(data);
                reply(&mut control, b"226 Transfer complete\r\n").await;
            }
            DataEnd::Interrupted => {
                wait.await.unwrap();
                drop(data);
                reply(&mut control, b"426 Transfer interrupted\r\n").await;
            }
            DataEnd::Canceled | DataEnd::RevokedDuringAbort => {
                let mut byte = [0];
                let closed = data.read(&mut byte).await.unwrap_err();
                assert!(matches!(
                    closed.kind(),
                    std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                ));
                drop(data);
                if cleanup {
                    expect_command(&mut control, "ABOR\r\n").await;
                    commands.push("ABOR".into());
                    if matches!(end, DataEnd::RevokedDuringAbort) {
                        notify_abort.send(()).unwrap();
                    } else {
                        reply(&mut control, b"426 Aborted\r\n226 Settled\r\n").await;
                        expect_command(&mut control, "NOOP\r\n").await;
                        commands.push("NOOP".into());
                        reply(&mut control, b"225 Older reply\r\n200 Sentinel\r\n").await;
                    }
                }
            }
        }
        if matches!(end, DataEnd::Completed) || matches!(end, DataEnd::Canceled) && cleanup {
            expect_command(&mut control, "QUIT\r\n").await;
            commands.push("QUIT".into());
            reply(&mut control, b"221 Closed\r\n").await;
        }
        let mut byte = [0];
        let closed = control.read(&mut byte).await.unwrap_err();
        assert!(matches!(
            closed.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
        ));
        commands
    });
    Fixture {
        endpoint,
        source,
        waiting,
        abort_started,
        release,
        commands,
    }
}

#[derive(Clone)]
struct Observer {
    windows: mpsc::Sender<FtpsDirectoryWindow>,
    facts: Arc<Mutex<Observed>>,
    permit_abort: bool,
}

#[derive(Default)]
struct Observed {
    completed: Vec<(
        FtpsBrowseStep,
        OperationUsage,
        FtpsListingCounts,
        Result<(), StorageFailure>,
    )>,
    cleanup: Vec<(FtpsCleanupStep, u64, u64)>,
    windows: usize,
}

impl FtpsBrowseAdmission for Observer {
    fn reserves_foreground_attempt(&self) -> bool {
        false
    }

    fn admit(
        &self,
        step: FtpsBrowseStep,
        _wire_ceiling: u64,
    ) -> Result<Box<dyn FtpsBrowseTicket>, StorageFailure> {
        Ok(Box::new((self.clone(), step)))
    }

    fn admit_cleanup(
        &self,
        step: FtpsCleanupStep,
    ) -> Result<Box<dyn FtpsCleanupTicket>, StorageFailure> {
        if step == FtpsCleanupStep::Abort && !self.permit_abort {
            return Err(StorageFailure::Canceled);
        }
        Ok(Box::new((self.clone(), step)))
    }
}

impl FtpsBrowseTicket for (Observer, FtpsBrowseStep) {
    fn admit_window(&self) -> Result<(), StorageFailure> {
        assert_eq!(self.1, FtpsBrowseStep::List);
        lock(&self.0.facts).windows += 1;
        Ok(())
    }

    fn deliver(
        &self,
        window: FtpsDirectoryWindow,
    ) -> Pin<Box<dyn Future<Output = Result<(), StorageFailure>> + Send + '_>> {
        Box::pin(async move {
            assert_eq!(self.1, FtpsBrowseStep::List);
            self.0
                .windows
                .send(window)
                .await
                .map_err(|_| StorageFailure::Canceled)
        })
    }

    fn complete(
        self: Box<Self>,
        usage: OperationUsage,
        counts: FtpsListingCounts,
        result: Result<(), StorageFailure>,
    ) -> Result<(), StorageFailure> {
        lock(&self.0.facts)
            .completed
            .push((self.1, usage, counts, result));
        Ok(())
    }
}

impl FtpsCleanupTicket for (Observer, FtpsCleanupStep) {
    fn allowance(&self) -> FtpsCleanupAllowance {
        FtpsCleanupAllowance {
            bytes: 1024,
            calls: 1,
            deadline: Instant::now() + Duration::from_secs(1),
        }
    }

    fn complete(self: Box<Self>, bytes: u64, calls: u64) {
        lock(&self.0.facts).cleanup.push((self.1, bytes, calls));
    }
}

async fn run_stream(end: DataEnd, permit_abort: bool) {
    let fixture = fixture(end, permit_abort).await;
    let storage = StorageAccess::new().unwrap();
    let scope = scope(&storage, &fixture.endpoint, Arc::clone(&fixture.source));
    storage.prepare_ftps_operation(scope).await.unwrap();
    let (windows, mut received) = mpsc::channel(1);
    let facts = Arc::new(Mutex::new(Observed::default()));
    let observer = Observer {
        windows,
        facts: Arc::clone(&facts),
        permit_abort,
    };
    let stop = FtpsBrowseStop {
        canceled: tokio_util::sync::CancellationToken::new(),
        revoked: tokio_util::sync::CancellationToken::new(),
    };
    let call = storage.browse_ftps(
        FtpsBrowseRequest {
            scope,
            directory: RemoteLocator::relative("owned".into()).unwrap(),
            handshake_wire_bytes: 1024 * 1024,
            connect_timeout: Duration::from_secs(4),
            window_bytes: BROWSE_WINDOW_BYTES,
            stop: stop.clone(),
        },
        CallAdmission::default(),
        Arc::new(observer),
    );
    tokio::pin!(call);
    let window = tokio::select! {
        value = received.recv() => value.unwrap(),
        early = &mut call => panic!("stream ended before its first window: {early:?}"),
    };
    assert_eq!(window.entries.len(), BROWSE_WINDOW_ENTRIES);
    fixture.waiting.await.unwrap();
    assert!(received.try_recv().is_err());
    let abort_started = if matches!(end, DataEnd::Canceled | DataEnd::RevokedDuringAbort) {
        stop.canceled.cancel();
        if matches!(end, DataEnd::RevokedDuringAbort) {
            tokio::select! {
                reached = fixture.abort_started => reached.unwrap(),
                early = &mut call => panic!("stream never attempted ABOR: {early:?}"),
            }
            // Even a cleanup whose Operation was already removed must
            // follow later hard revocation of its original Session.
            storage.cancel_operation(scope.operation);
            storage.revoke_session_key(&fixture.source.key);
            true
        } else {
            false
        }
    } else {
        fixture.release.send(()).unwrap();
        false
    };
    let result = if abort_started {
        tokio::time::timeout(Duration::from_millis(600), call)
            .await
            .unwrap()
    } else {
        call.await
    };
    let commands = fixture.commands.await.unwrap();
    let facts = lock(&facts);
    assert_eq!(facts.completed.len(), 2);
    assert_eq!(facts.completed[0].0, FtpsBrowseStep::Authenticate);
    assert_eq!(facts.completed[0].1.sign_ins, 1);
    assert_eq!(facts.completed[1].0, FtpsBrowseStep::List);
    assert!(facts.completed[1].2.inspected_entries >= BROWSE_WINDOW_ENTRIES as u32);
    assert!(facts.windows >= 2);
    let expected_cleanup = match end {
        DataEnd::Completed => {
            let reply = result.unwrap();
            assert_eq!(reply.value.partial_limit, None);
            assert_eq!(received.try_recv().unwrap().entries[0].name, "last");
            assert_eq!(commands, ["QUIT"]);
            storage.finish_operation(scope.operation);
            vec![FtpsCleanupStep::Quit]
        }
        DataEnd::Interrupted => {
            assert_eq!(
                result.unwrap_err().reason,
                StorageFailure::Ftps(FtpsFailure::ListingInterrupted)
            );
            assert_eq!(facts.completed[1].2.unrepresentable_entries, 1);
            assert!(received.try_recv().is_err());
            assert!(commands.is_empty());
            vec![]
        }
        DataEnd::Canceled => {
            assert_eq!(result.unwrap_err().reason, StorageFailure::Canceled);
            assert!(received.try_recv().is_err());
            if permit_abort {
                assert_eq!(commands, ["ABOR", "NOOP", "QUIT"]);
                vec![
                    FtpsCleanupStep::Abort,
                    FtpsCleanupStep::Synchronize,
                    FtpsCleanupStep::Quit,
                ]
            } else {
                assert!(commands.is_empty());
                vec![]
            }
        }
        DataEnd::RevokedDuringAbort => {
            assert_eq!(result.unwrap_err().reason, StorageFailure::Canceled);
            assert!(received.try_recv().is_err());
            assert_eq!(commands, ["ABOR"]);
            vec![FtpsCleanupStep::Abort]
        }
    };
    assert_eq!(fixture.source.borrowed.load(Ordering::Acquire), 1);
    assert_eq!(
        facts
            .cleanup
            .iter()
            .map(|(step, _, _)| *step)
            .collect::<Vec<_>>(),
        expected_cleanup
    );
    assert!(
        facts
            .cleanup
            .iter()
            .all(|(_, bytes, calls)| (1..=1024).contains(bytes) && *calls == 1)
    );
}

#[tokio::test]
async fn streams_before_completed_end_and_discards_the_window_at_interruption() {
    tokio::time::timeout(Duration::from_secs(10), async {
        run_stream(DataEnd::Completed, true).await;
        run_stream(DataEnd::Interrupted, true).await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancellation_closes_data_and_uses_only_admitted_control_cleanup() {
    tokio::time::timeout(Duration::from_secs(10), async {
        run_stream(DataEnd::Canceled, true).await;
        run_stream(DataEnd::Canceled, false).await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn revocation_interrupts_an_already_admitted_abort() {
    tokio::time::timeout(
        Duration::from_secs(10),
        run_stream(DataEnd::RevokedDuringAbort, true),
    )
    .await
    .unwrap();
}
