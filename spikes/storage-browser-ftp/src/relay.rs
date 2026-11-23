//! Loopback relay used to inject a TLS truncation against real servers.
//!
//! The client connects to the relay on `[::1]`; EPSV/PASV ports are then
//! resolved against `[::1]` too, so the relay also owns the passive ports and
//! forwards them to the same port on 127.0.0.1 (the container mapping). On
//! data connections the server-to-client direction is re-framed into TLS
//! records: a final small record that is immediately followed by the server's
//! EOF (the `close_notify` alert) is dropped and the client receives a bare FIN.
//! Bytes are never altered, so everything else still authenticates.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug)]
pub enum DataFault {
    PassThrough,
    /// Hold an alert-sized record (TLS 1.2 content type 21, or a TLS 1.3
    /// 19-byte encrypted record: 2-byte alert + type + 16-byte tag). If the
    /// server then closes, or stays quiet for `hold` (vsftpd waits for the
    /// client's own close_notify first), drop it and send the client a FIN.
    StripCloseNotify {
        hold: Duration,
    },
}

#[derive(Default, Debug)]
pub struct RelayStats {
    pub control_connections: AtomicU64,
    pub data_connections: AtomicU64,
    /// (TLS outer content type, record length, trigger) of dropped records.
    pub dropped_records: Mutex<Vec<(u8, u16, &'static str)>>,
}

pub struct Relay {
    listeners: Vec<JoinHandle<()>>,
    pub stats: Arc<RelayStats>,
}

impl Relay {
    pub async fn start(
        listen_ip: IpAddr,
        upstream_ip: IpAddr,
        control_ports: &[u16],
        data_ports: std::ops::RangeInclusive<u16>,
        fault: DataFault,
    ) -> std::io::Result<Self> {
        let stats = Arc::new(RelayStats::default());
        let mut listeners = Vec::new();
        for port in control_ports {
            let listener = TcpListener::bind(SocketAddr::new(listen_ip, *port)).await?;
            let upstream = SocketAddr::new(upstream_ip, *port);
            let stats = stats.clone();
            listeners.push(tokio::spawn(async move {
                while let Ok((mut client, _)) = listener.accept().await {
                    stats.control_connections.fetch_add(1, Ordering::Relaxed);
                    tokio::spawn(async move {
                        if let Ok(mut server) = TcpStream::connect(upstream).await {
                            let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                        }
                    });
                }
            }));
        }
        for port in data_ports {
            let listener = TcpListener::bind(SocketAddr::new(listen_ip, port)).await?;
            let upstream = SocketAddr::new(upstream_ip, port);
            let stats = stats.clone();
            listeners.push(tokio::spawn(async move {
                while let Ok((client, _)) = listener.accept().await {
                    stats.data_connections.fetch_add(1, Ordering::Relaxed);
                    let stats = stats.clone();
                    tokio::spawn(async move {
                        let Ok(server) = TcpStream::connect(upstream).await else {
                            return;
                        };
                        let (client_read, client_write) = client.into_split();
                        let (server_read, server_write) = server.into_split();
                        let upward = tokio::spawn(copy_then_shutdown(client_read, server_write));
                        forward_records(server_read, client_write, fault, &stats).await;
                        let _ = upward.await;
                    });
                }
            }));
        }
        Ok(Self { listeners, stats })
    }

    pub fn dropped_records(&self) -> Vec<(u8, u16, &'static str)> {
        self.stats.dropped_records.lock().unwrap().clone()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        for listener in &self.listeners {
            listener.abort();
        }
    }
}

async fn copy_then_shutdown(mut from: OwnedReadHalf, mut to: OwnedWriteHalf) {
    let _ = tokio::io::copy(&mut from, &mut to).await;
    let _ = to.shutdown().await;
}

fn record_len(header: &[u8]) -> usize {
    usize::from(u16::from_be_bytes([header[3], header[4]]))
}

/// TLS 1.2 alert records are visible (type 21); a TLS 1.3 alert is an
/// encrypted 19-byte record (no handshake record is that short).
fn alert_sized(record: &[u8]) -> bool {
    record[0] == 21 || (record[0] == 23 && record_len(record) == 19)
}

fn note_dropped(stats: &RelayStats, record: &[u8], trigger: &'static str) {
    let len = u16::try_from(record_len(record)).unwrap_or(u16::MAX);
    stats
        .dropped_records
        .lock()
        .unwrap()
        .push((record[0], len, trigger));
}

async fn forward_records(
    mut from: OwnedReadHalf,
    mut to: OwnedWriteHalf,
    fault: DataFault,
    stats: &RelayStats,
) {
    let DataFault::StripCloseNotify { hold } = fault else {
        let _ = tokio::io::copy(&mut from, &mut to).await;
        let _ = to.shutdown().await;
        return;
    };
    let mut pending: Vec<u8> = Vec::with_capacity(1 << 16);
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        // Forward every complete record except a trailing alert-sized one.
        let mut offset = 0;
        let mut forward_to = 0;
        while pending.len() >= offset + 5 {
            let end = offset + 5 + record_len(&pending[offset..]);
            if end > pending.len() {
                break;
            }
            if !(end == pending.len() && alert_sized(&pending[offset..])) {
                forward_to = end;
            }
            offset = end;
        }
        if forward_to > 0 {
            if to.write_all(&pending[..forward_to]).await.is_err() {
                return;
            }
            pending.drain(..forward_to);
        }
        let holding = pending.len() >= 5
            && pending.len() == 5 + record_len(&pending)
            && alert_sized(&pending);
        let read = if holding {
            match tokio::time::timeout(hold, from.read(&mut chunk)).await {
                Ok(read) => read,
                Err(_) => {
                    // The server waits for the client's close_notify (vsftpd):
                    // drop the alert and end the client side with a bare FIN.
                    note_dropped(stats, &pending, "quiet");
                    let _ = to.shutdown().await;
                    let _ = tokio::io::copy(&mut from, &mut tokio::io::sink()).await;
                    return;
                }
            }
        } else {
            from.read(&mut chunk).await
        };
        match read {
            Ok(0) | Err(_) => {
                if holding {
                    note_dropped(stats, &pending, "eof");
                } else if !pending.is_empty() {
                    let _ = to.write_all(&pending).await;
                }
                let _ = to.shutdown().await;
                return;
            }
            Ok(read) => pending.extend_from_slice(&chunk[..read]),
        }
    }
}
