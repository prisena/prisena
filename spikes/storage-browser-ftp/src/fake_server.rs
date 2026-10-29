//! Scripted in-process FTPS server for deterministic protocol edge cases.
//! Test-only; certificates are generated per test run.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

pub struct TestPki {
    pub ca: CertificateDer<'static>,
    pub leaf: CertificateDer<'static>,
    pub key: PrivatePkcs8KeyDer<'static>,
}

pub fn pki() -> TestPki {
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "prisena ftp spike test CA");
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let leaf_key = rcgen::KeyPair::generate().unwrap();
    let leaf_params =
        rcgen::CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()])
            .unwrap();
    let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();
    TestPki {
        ca: ca.der().clone(),
        leaf: leaf.der().clone(),
        key: PrivatePkcs8KeyDer::from(leaf_key.serialize_der()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataEndMode {
    CloseNotify,
    FinWithoutCloseNotify,
}

#[derive(Clone)]
pub struct Script {
    pub auth_reply: &'static [u8],
    /// Sent in the same write as the AUTH reply (response injection).
    pub inject_after_auth: &'static [u8],
    pub prot_reply: &'static [u8],
    pub epsv: bool,
    pub pasv_ip: Ipv4Addr,
    pub listing: Vec<u8>,
    pub data_end: DataEndMode,
    /// Empty: never send a completion reply.
    pub completion: Vec<u8>,
    pub abort_replies: &'static [u8],
    /// Write the listing in 1 KiB pieces with a pause (cancellation tests).
    pub slow: bool,
    /// Accept the data TLS handshake before sending 150.
    pub tls_before_preliminary: bool,
    pub require_session_reuse: bool,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            auth_reply: b"234 AUTH TLS ok\r\n",
            inject_after_auth: b"",
            prot_reply: b"200 PROT P ok\r\n",
            epsv: true,
            pasv_ip: Ipv4Addr::new(127, 0, 0, 2),
            listing: b"type=cdir; .\r\ntype=file;size=3; a.txt\r\ntype=dir; sub\r\n".to_vec(),
            data_end: DataEndMode::CloseNotify,
            completion: b"226 Transfer complete\r\n".to_vec(),
            abort_replies: b"426 Transfer aborted\r\n226 Abort successful\r\n",
            slow: false,
            tls_before_preliminary: false,
            require_session_reuse: true,
        }
    }
}

pub struct FakeServer {
    pub addr: SocketAddr,
    pub log: Arc<Mutex<Vec<String>>>,
    pub pki: TestPki,
}

impl FakeServer {
    pub fn commands(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

pub async fn start(script: Script) -> FakeServer {
    let pki = pki();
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
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let task_log = log.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let script = script.clone();
            let acceptor = acceptor.clone();
            let log = task_log.clone();
            tokio::spawn(async move {
                let _ = serve(socket, script, acceptor, log).await;
            });
        }
    });
    FakeServer { addr, log, pki }
}

fn record(log: &Mutex<Vec<String>>, line: &str) {
    let shown = if line.to_ascii_uppercase().starts_with("PASS ") {
        "PASS <redacted>".to_string()
    } else {
        line.to_string()
    };
    log.lock().unwrap().push(shown);
}

async fn serve(
    mut socket: TcpStream,
    script: Script,
    acceptor: TlsAcceptor,
    log: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    socket.write_all(b"220 fake FTPS ready\r\n").await?;
    let mut plain = BufReader::new(socket);
    let mut line = String::new();
    plain.read_line(&mut line).await?;
    record(&log, line.trim_end());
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
            record(&log, line.trim_end());
            plain
                .get_mut()
                .write_all(b"530 Please login with USER and PASS\r\n")
                .await?;
        }
    }
    let socket = plain.into_inner();
    let tls = acceptor.accept(socket).await?;
    record(&log, "<control TLS established>");
    control_loop(tls, script, acceptor, log).await
}

enum DataDone {
    Finished,
}

async fn control_loop<S: AsyncRead + AsyncWrite + Unpin>(
    io: S,
    script: Script,
    acceptor: TlsAcceptor,
    log: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    let mut io = BufReader::new(io);
    let mut data_listener: Option<TcpListener> = None;
    let (done_tx, mut done_rx) = mpsc::channel::<DataDone>(1);
    let mut transfer: Option<tokio::task::JoinHandle<()>> = None;
    let mut line = String::new();
    loop {
        // `read_line` keeps partial input in `line` if the other branch wins.
        tokio::select! {
            read = io.read_line(&mut line) => {
                if read? == 0 {
                    return Ok(());
                }
            }
            Some(DataDone::Finished) = done_rx.recv() => {
                transfer = None;
                if !script.completion.is_empty() {
                    io.get_mut().write_all(&script.completion).await?;
                }
                continue;
            }
        }
        let command = line.trim_end().to_string();
        line.clear();
        record(&log, &command);
        let verb = command
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        match verb.as_str() {
            "PBSZ" => io.get_mut().write_all(b"200 PBSZ=0\r\n").await?,
            "PROT" => io.get_mut().write_all(script.prot_reply).await?,
            "USER" => io.get_mut().write_all(b"331 password please\r\n").await?,
            "PASS" => io.get_mut().write_all(b"230 logged in\r\n").await?,
            "NOOP" => io.get_mut().write_all(b"200 NOOP ok\r\n").await?,
            "QUIT" => {
                io.get_mut().write_all(b"221 bye\r\n").await?;
                let _ = io.get_mut().shutdown().await;
                return Ok(());
            }
            "EPSV" if script.epsv => {
                let listener = TcpListener::bind("127.0.0.1:0").await?;
                let port = listener.local_addr()?.port();
                data_listener = Some(listener);
                let reply = format!("229 Entering Extended Passive Mode (|||{port}|)\r\n");
                io.get_mut().write_all(reply.as_bytes()).await?;
            }
            "EPSV" => {
                io.get_mut()
                    .write_all(b"500 EPSV not understood\r\n")
                    .await?
            }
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
                io.get_mut().write_all(reply.as_bytes()).await?;
            }
            "MLSD" | "LIST" => {
                let Some(listener) = data_listener.take() else {
                    io.get_mut().write_all(b"425 Use EPSV first\r\n").await?;
                    continue;
                };
                let (data, _) = listener.accept().await?;
                let data_tls = if script.tls_before_preliminary {
                    let tls = acceptor.accept(data).await?;
                    io.get_mut()
                        .write_all(b"150 Opening data connection\r\n")
                        .await?;
                    tls
                } else {
                    io.get_mut()
                        .write_all(b"150 Opening data connection\r\n")
                        .await?;
                    acceptor.accept(data).await?
                };
                let resumed =
                    data_tls.get_ref().1.handshake_kind() == Some(rustls::HandshakeKind::Resumed);
                record(&log, &format!("<data TLS resumed={resumed}>"));
                if script.require_session_reuse && !resumed {
                    drop(data_tls);
                    io.get_mut()
                        .write_all(b"522 SSL connection failed: session reuse required\r\n")
                        .await?;
                    continue;
                }
                let script = script.clone();
                let done_tx = done_tx.clone();
                transfer = Some(tokio::spawn(async move {
                    let mut data_tls = data_tls;
                    let chunk = if script.slow {
                        1024
                    } else {
                        script.listing.len().max(1)
                    };
                    for piece in script.listing.chunks(chunk) {
                        if data_tls.write_all(piece).await.is_err() {
                            return;
                        }
                        if script.slow {
                            let _ = data_tls.flush().await;
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    }
                    let _ = data_tls.flush().await;
                    match script.data_end {
                        DataEndMode::CloseNotify => {
                            let _ = data_tls.shutdown().await;
                        }
                        DataEndMode::FinWithoutCloseNotify => {
                            let (mut tcp, _) = data_tls.into_inner();
                            let _ = tcp.shutdown().await;
                        }
                    }
                    let _ = done_tx.send(DataDone::Finished).await;
                }));
            }
            "ABOR" => {
                if let Some(task) = transfer.take() {
                    task.abort();
                }
                io.get_mut().write_all(script.abort_replies).await?;
            }
            _ => io.get_mut().write_all(b"502 not implemented\r\n").await?,
        }
    }
}
