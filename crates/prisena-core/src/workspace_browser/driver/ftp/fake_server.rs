//! Scripted in-process FTPS server for deterministic protocol orders that
//! real servers do not produce naturally (B06 replies after a clean data
//! end, TLS before 150, injected plaintext, unanswered ABOR). Test-only; its
//! certificates come from the runtime test PKI.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use super::test_pki::{TestPki, pki};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataEndMode {
    CloseNotify,
    FinWithoutCloseNotify,
}

#[derive(Clone)]
pub(crate) struct Script {
    pub implicit: bool,
    pub greeting: Vec<u8>,
    pub auth_reply: &'static [u8],
    /// Sent in the same write as the AUTH reply (response injection).
    pub inject_after_auth: &'static [u8],
    pub prot_reply: &'static [u8],
    pub pass_reply: &'static [u8],
    pub password: &'static [u8],
    pub feat_reply: Vec<u8>,
    /// The whole reply to `MLST <path>` (the Mounted Root Check's probe).
    pub mlst_reply: Vec<u8>,
    /// Capture-only replies; later MLST/SIZE observations can change.
    pub mlst_after: Option<Vec<u8>>,
    pub type_reply: &'static [u8],
    pub size_reply: Vec<u8>,
    pub size_after: Option<Vec<u8>>,
    /// RETR body; unlike MLSD these bytes have no line framing.
    pub body: Vec<u8>,
    /// Flush each chunk as its own TLS record (ciphertext-budget tests).
    pub chunk_bytes: Option<usize>,
    /// Delay a selected command after receipt, before replying.
    pub command_delay: Option<(&'static str, Duration)>,
    /// Keep the data connection open without delivering bytes.
    pub stall_data: bool,
    /// Replaces the MLSD preliminary reply; no data connection is used.
    pub mlsd_refusal: Option<&'static [u8]>,
    pub epsv: bool,
    pub pasv_ip: Ipv4Addr,
    pub listing: Vec<u8>,
    pub data_end: DataEndMode,
    pub invalid_data_tls: bool,
    /// Empty: never send a completion reply.
    pub completion: Vec<u8>,
    pub abort_replies: &'static [u8],
    /// End the control TLS stream after ABOR's scripted replies. Allows
    /// no FTP reply at all, or a last 426 without an ABOR acknowledgement.
    pub close_control_after_abort: bool,
    /// End it when NOOP arrives instead of answering the sentinel.
    pub close_control_on_noop: bool,
    /// Write the listing in 1 KiB pieces with a pause.
    pub slow: bool,
    /// Accept the data TLS handshake before sending 150.
    pub tls_before_preliminary: bool,
    pub require_session_reuse: bool,
}

pub(crate) const PASSWORD: &[u8] = b"not-a-real-password-7c1e";

impl Default for Script {
    fn default() -> Self {
        Self {
            implicit: false,
            greeting: b"220 fake FTPS ready\r\n".to_vec(),
            auth_reply: b"234 AUTH TLS ok\r\n",
            inject_after_auth: b"",
            prot_reply: b"200 PROT P ok\r\n",
            pass_reply: b"230 logged in\r\n",
            password: PASSWORD,
            feat_reply: b"211-Features:\r\n EPSV\r\n MLST type*;size*;modify*;unique*;\r\n PBSZ\r\n PROT\r\n211 End\r\n"
                .to_vec(),
            mlst_reply: b"250-Listing /data\r\n type=dir;perm=el;modify=20261029101112; /data\r\n250 End\r\n"
                .to_vec(),
            mlst_after: None,
            type_reply: b"200 TYPE I ok\r\n",
            size_reply: b"213 3\r\n".to_vec(),
            size_after: None,
            body: b"abc".to_vec(),
            chunk_bytes: None,
            command_delay: None,
            stall_data: false,
            mlsd_refusal: None,
            epsv: true,
            pasv_ip: Ipv4Addr::new(127, 0, 0, 2),
            listing: b"type=cdir; .\r\ntype=file;size=3;modify=20261029101112; a.txt\r\ntype=dir; sub\r\n"
                .to_vec(),
            data_end: DataEndMode::CloseNotify,
            invalid_data_tls: false,
            completion: b"226 Transfer complete\r\n".to_vec(),
            abort_replies: b"426 Transfer aborted\r\n226 Abort successful\r\n",
            close_control_after_abort: false,
            close_control_on_noop: false,
            slow: false,
            tls_before_preliminary: false,
            require_session_reuse: true,
        }
    }
}

pub(crate) struct FakeServer {
    pub addr: SocketAddr,
    pub log: Arc<Mutex<Vec<String>>>,
    /// The PKI the server started with (`rotate_certificate` replaces only
    /// what later connections are served; `leaf` names the current one).
    pub pki: TestPki,
    pub sessions: Arc<AtomicUsize>,
    pub connections: Arc<AtomicUsize>,
    control: Arc<Control>,
}

/// What later connections are served (WP11b application tests): the script,
/// the TLS identity and whether connections are dropped unanswered.
struct Control {
    script: Mutex<Script>,
    identity: Mutex<(TlsAcceptor, CertificateDer<'static>)>,
    unreachable: AtomicBool,
    /// When set, data connections use this TLS identity instead of the
    /// control connection's (WP11b review P1-1).
    data_identity: Mutex<Option<TlsAcceptor>>,
}

/// Serves exactly `chain` with `key`, skipping rustls' own certificate/key
/// consistency check: a v1 leaf, or a pinned leaf presented by a peer that
/// does not hold its key (WP11b review P2-1).
pub(crate) fn keyless_acceptor(
    chain: Vec<CertificateDer<'static>>,
    key: &rustls::pki_types::PrivatePkcs8KeyDer<'static>,
) -> TlsAcceptor {
    #[derive(Debug)]
    struct Fixed(Arc<rustls::sign::CertifiedKey>);
    impl rustls::server::ResolvesServerCert for Fixed {
        fn resolve(
            &self,
            _: rustls::server::ClientHello<'_>,
        ) -> Option<Arc<rustls::sign::CertifiedKey>> {
            Some(Arc::clone(&self.0))
        }
    }
    let signing = rustls::crypto::ring::sign::any_eddsa_type(key).unwrap();
    let certified = Arc::new(rustls::sign::CertifiedKey::new(chain, signing));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Fixed(certified)));
    TlsAcceptor::from(Arc::new(config))
}

fn acceptor(pki: &TestPki) -> TlsAcceptor {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![pki.leaf.clone()],
            PrivateKeyDer::Pkcs8(pki.key.clone_key()),
        )
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

impl FakeServer {
    /// Changes the script later connections follow.
    pub(crate) fn update(&self, change: impl FnOnce(&mut Script)) {
        change(&mut self.control.script.lock().unwrap());
    }

    /// A renewed (or substituted) certificate at the same address: later
    /// connections present a fresh leaf. Returns it.
    pub(crate) fn rotate_certificate(&self) -> CertificateDer<'static> {
        let pki = pki();
        let leaf = pki.leaf.clone();
        *self.control.identity.lock().unwrap() = (acceptor(&pki), leaf.clone());
        leaf
    }

    /// The leaf later connections present.
    pub(crate) fn leaf(&self) -> CertificateDer<'static> {
        self.control.identity.lock().unwrap().1.clone()
    }

    /// Later control connections present `acceptor`'s identity, announced
    /// as `leaf`.
    pub(crate) fn serve_identity(&self, acceptor: TlsAcceptor, leaf: CertificateDer<'static>) {
        *self.control.identity.lock().unwrap() = (acceptor, leaf);
    }

    /// Later data connections present a fresh certificate (not the control
    /// connection's); returns it.
    pub(crate) fn rotate_data_certificate(&self) -> CertificateDer<'static> {
        let pki = pki();
        *self.control.data_identity.lock().unwrap() = Some(acceptor(&pki));
        pki.leaf
    }

    /// While set, connections are accepted and dropped without a greeting.
    pub(crate) fn set_unreachable(&self, unreachable: bool) {
        self.control
            .unreachable
            .store(unreachable, Ordering::SeqCst);
    }

    pub(crate) fn commands(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    pub(crate) fn sent_credentials(&self) -> bool {
        self.commands()
            .iter()
            .any(|line| line.starts_with("USER") || line.starts_with("PASS"))
    }

    /// Waits (bounded) until the log holds `line`.
    pub(crate) async fn wait_for(&self, line: &str) -> bool {
        for _ in 0..200 {
            if self.commands().iter().any(|logged| logged == line) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// Waits (bounded) until no control session is open.
    pub(crate) async fn wait_idle(&self) -> bool {
        for _ in 0..200 {
            if self.sessions.load(Ordering::SeqCst) == 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

struct Session(Arc<AtomicUsize>);

impl Drop for Session {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) async fn start(script: Script) -> FakeServer {
    let pki = pki();
    let control = Arc::new(Control {
        script: Mutex::new(script),
        identity: Mutex::new((acceptor(&pki), pki.leaf.clone())),
        unreachable: AtomicBool::new(false),
        data_identity: Mutex::new(None),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let sessions = Arc::new(AtomicUsize::new(0));
    let connections = Arc::new(AtomicUsize::new(0));
    let task_log = Arc::clone(&log);
    let task_sessions = Arc::clone(&sessions);
    let task_connections = Arc::clone(&connections);
    let task_control = Arc::clone(&control);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            task_connections.fetch_add(1, Ordering::SeqCst);
            if task_control.unreachable.load(Ordering::SeqCst) {
                drop(socket);
                continue;
            }
            task_sessions.fetch_add(1, Ordering::SeqCst);
            let session = Session(Arc::clone(&task_sessions));
            let script = task_control.script.lock().unwrap().clone();
            let acceptor = task_control.identity.lock().unwrap().0.clone();
            let data_acceptor = task_control
                .data_identity
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| acceptor.clone());
            let log = Arc::clone(&task_log);
            tokio::spawn(async move {
                let _session = session;
                let _ = serve(socket, script, acceptor, data_acceptor, log).await;
            });
        }
    });
    FakeServer {
        addr,
        log,
        pki,
        sessions,
        connections,
        control,
    }
}

fn record(log: &Mutex<Vec<String>>, line: &str, script: &Script) {
    let shown = if line.to_ascii_uppercase().starts_with("PASS ") {
        // The test checks the bytes arrived intact without retaining them.
        if line.as_bytes().get(5..) == Some(script.password) {
            "PASS <expected>".to_string()
        } else {
            "PASS <unexpected>".to_string()
        }
    } else {
        line.to_string()
    };
    log.lock().unwrap().push(shown);
}

async fn serve(
    mut socket: TcpStream,
    script: Script,
    acceptor: TlsAcceptor,
    data_acceptor: TlsAcceptor,
    log: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    if script.implicit {
        let mut tls = acceptor.accept(socket).await?;
        record(&log, "<control TLS established>", &script);
        tls.write_all(&script.greeting).await?;
        return control_loop(tls, script, data_acceptor, log).await;
    }
    socket.write_all(&script.greeting).await?;
    if !script.greeting.starts_with(b"220") {
        return Ok(());
    }
    let mut plain = BufReader::new(socket);
    let mut line = String::new();
    if plain.read_line(&mut line).await? == 0 {
        return Ok(());
    }
    record(&log, line.trim_end(), &script);
    let mut reply = script.auth_reply.to_vec();
    reply.extend_from_slice(script.inject_after_auth);
    plain.get_mut().write_all(&reply).await?;
    if !script.auth_reply.starts_with(b"234") {
        // Keep reading to prove the client sends nothing else in plaintext.
        loop {
            line.clear();
            if plain.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            record(&log, line.trim_end(), &script);
            plain
                .get_mut()
                .write_all(b"530 Please login with USER and PASS\r\n")
                .await?;
        }
    }
    let socket = plain.into_inner();
    let tls = acceptor.accept(socket).await?;
    record(&log, "<control TLS established>", &script);
    control_loop(tls, script, data_acceptor, log).await
}

async fn control_loop<S: AsyncRead + AsyncWrite + Unpin>(
    io: S,
    script: Script,
    acceptor: TlsAcceptor,
    log: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    let mut io = BufReader::new(io);
    let mut data_listener: Option<TcpListener> = None;
    let (done_tx, mut done_rx) = mpsc::channel::<()>(1);
    let mut transfer: Option<tokio::task::JoinHandle<()>> = None;
    let mut mlst_count = 0;
    let mut size_count = 0;
    let mut line = String::new();
    loop {
        // `read_line` keeps partial input in `line` if the other branch wins.
        tokio::select! {
            read = io.read_line(&mut line) => {
                if read? == 0 {
                    record(&log, "<control closed>", &script);
                    return Ok(());
                }
            }
            Some(()) = done_rx.recv() => {
                transfer = None;
                if !script.completion.is_empty() {
                    io.get_mut().write_all(&script.completion).await?;
                }
                continue;
            }
        }
        let command = line.trim_end().to_string();
        line.clear();
        record(&log, &command, &script);
        let verb = command
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let out = io.get_mut();
        if let Some((delayed, duration)) = script.command_delay
            && verb == delayed
        {
            tokio::time::sleep(duration).await;
        }
        match verb.as_str() {
            "PBSZ" => out.write_all(b"200 PBSZ=0\r\n").await?,
            "PROT" => out.write_all(script.prot_reply).await?,
            "USER" => out.write_all(b"331 password please\r\n").await?,
            "PASS" => out.write_all(script.pass_reply).await?,
            "FEAT" => out.write_all(&script.feat_reply).await?,
            "MLST" => {
                let reply = if mlst_count > 0 {
                    script.mlst_after.as_ref().unwrap_or(&script.mlst_reply)
                } else {
                    &script.mlst_reply
                };
                mlst_count += 1;
                out.write_all(reply).await?;
            }
            "TYPE" => out.write_all(script.type_reply).await?,
            "SIZE" => {
                let reply = if size_count > 0 {
                    script.size_after.as_ref().unwrap_or(&script.size_reply)
                } else {
                    &script.size_reply
                };
                size_count += 1;
                out.write_all(reply).await?;
            }
            "NOOP" => {
                if script.close_control_on_noop {
                    record(&log, "<control TLS close_notify>", &script);
                    out.shutdown().await?;
                    return Ok(());
                }
                out.write_all(b"200 NOOP ok\r\n").await?;
            }
            "QUIT" => {
                out.write_all(b"221 bye\r\n").await?;
                let _ = out.shutdown().await;
                return Ok(());
            }
            "EPSV" if script.epsv => {
                let listener = TcpListener::bind("127.0.0.1:0").await?;
                let port = listener.local_addr()?.port();
                data_listener = Some(listener);
                let reply = format!("229 Entering Extended Passive Mode (|||{port}|)\r\n");
                out.write_all(reply.as_bytes()).await?;
            }
            "EPSV" => out.write_all(b"500 EPSV not understood\r\n").await?,
            "PASV" => {
                let listener = TcpListener::bind("127.0.0.1:0").await?;
                let port = listener.local_addr()?.port();
                data_listener = Some(listener);
                let ip = script.pasv_ip.octets();
                let reply = format!(
                    "227 Entering Passive Mode ({},{},{},{},{},{})\r\n",
                    ip[0],
                    ip[1],
                    ip[2],
                    ip[3],
                    port / 256,
                    port % 256
                );
                out.write_all(reply.as_bytes()).await?;
            }
            "MLSD" | "LIST" | "RETR" => {
                if let Some(refusal) = script.mlsd_refusal {
                    data_listener = None;
                    out.write_all(refusal).await?;
                    continue;
                }
                let Some(listener) = data_listener.take() else {
                    out.write_all(b"425 Use EPSV first\r\n").await?;
                    continue;
                };
                let (mut data, _) = listener.accept().await?;
                if script.invalid_data_tls {
                    out.write_all(b"150 Opening data connection\r\n").await?;
                    let mut record = vec![0u8; 4101];
                    record[..5].copy_from_slice(&[22, 3, 3, 16, 0]);
                    data.write_all(&record).await?;
                    continue;
                }
                let data_tls = if script.tls_before_preliminary {
                    let tls = acceptor.accept(data).await?;
                    out.write_all(b"150 Opening data connection\r\n").await?;
                    tls
                } else {
                    out.write_all(b"150 Opening data connection\r\n").await?;
                    acceptor.accept(data).await?
                };
                let resumed =
                    data_tls.get_ref().1.handshake_kind() == Some(rustls::HandshakeKind::Resumed);
                record(&log, &format!("<data TLS resumed={resumed}>"), &script);
                if script.require_session_reuse && !resumed {
                    drop(data_tls);
                    out.write_all(b"522 SSL connection failed: session reuse required\r\n")
                        .await?;
                    continue;
                }
                let script = script.clone();
                let done_tx = done_tx.clone();
                let log = Arc::clone(&log);
                transfer = Some(tokio::spawn(async move {
                    let mut data_tls = data_tls;
                    if script.stall_data {
                        std::future::pending::<()>().await;
                    }
                    let body = if verb == "RETR" {
                        &script.body
                    } else {
                        &script.listing
                    };
                    let chunk = script
                        .chunk_bytes
                        .unwrap_or_else(|| if script.slow { 1024 } else { body.len().max(1) })
                        .max(1);
                    for piece in body.chunks(chunk) {
                        let written = async {
                            data_tls.write_all(piece).await?;
                            data_tls.flush().await
                        }
                        .await;
                        if written.is_err() {
                            record(&log, "<data write failed>", &script);
                            return;
                        }
                        if script.slow {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    }
                    match script.data_end {
                        DataEndMode::CloseNotify => {
                            let _ = data_tls.shutdown().await;
                            record(&log, "<data close_notify>", &script);
                        }
                        DataEndMode::FinWithoutCloseNotify => {
                            let (mut tcp, _) = data_tls.into_inner();
                            let _ = tcp.shutdown().await;
                            record(&log, "<data FIN>", &script);
                        }
                    }
                    let _ = done_tx.send(()).await;
                }));
            }
            "ABOR" => {
                if let Some(task) = transfer.take() {
                    task.abort();
                }
                out.write_all(script.abort_replies).await?;
                if script.close_control_after_abort {
                    record(&log, "<control TLS close_notify>", &script);
                    out.shutdown().await?;
                    return Ok(());
                }
            }
            _ => out.write_all(b"502 not implemented\r\n").await?,
        }
    }
}
