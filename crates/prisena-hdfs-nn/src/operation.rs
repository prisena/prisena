use std::{
    future::Future,
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};

use prisena_hdfs_contract::Endpoint;
use tokio::{
    net::{TcpSocket, TcpStream},
    sync::watch,
    time,
};

use crate::{Failure, LimitReason, Result, resolver};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FROZEN_ENDPOINTS: usize = 1_024;
const IO_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Cancellation(watch::Sender<bool>);

impl Default for Cancellation {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}

impl Cancellation {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    async fn canceled(&self) {
        let mut signal = self.0.subscribe();
        let _ = signal.wait_for(|canceled| *canceled).await;
    }
}

/// One caller-supplied envelope shared by NameNode RPCs and DataNode segments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationLimits {
    pub deadline: Instant,
    pub logical_requests: u32,
    pub physical_attempts: u32,
    pub source_bytes: u64,
    pub wire_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OperationUsage {
    pub logical_requests: u32,
    pub physical_attempts: u32,
    pub source_bytes: u64,
    pub wire_bytes_sent: u64,
    pub wire_bytes_received: u64,
}

impl OperationUsage {
    pub fn wire_bytes(self) -> u64 {
        self.wire_bytes_sent + self.wire_bytes_received
    }
}

/// A bounded operation including its actual usage on failure and cancellation.
pub struct Operation {
    limits: OperationLimits,
    cancellation: Cancellation,
    usage: OperationUsage,
    resolved: Vec<(Endpoint, Result<Vec<SocketAddr>>)>,
}

impl Operation {
    pub fn new(limits: OperationLimits, cancellation: Cancellation) -> Self {
        Self {
            limits,
            cancellation,
            usage: OperationUsage::default(),
            resolved: Vec::new(),
        }
    }

    pub fn usage(&self) -> OperationUsage {
        self.usage
    }

    pub fn checkpoint(&self) -> Result<()> {
        if *self.cancellation.0.borrow() {
            Err(Failure::Canceled)
        } else if Instant::now() >= self.limits.deadline {
            Err(Failure::Deadline)
        } else {
            Ok(())
        }
    }

    pub(crate) async fn wait<T>(&self, task: impl Future<Output = T>) -> Result<T> {
        self.checkpoint()?;
        tokio::select! {
            biased;
            () = self.cancellation.canceled() => Err(Failure::Canceled),
            () = time::sleep_until(self.limits.deadline.into()) => Err(Failure::Deadline),
            value = task => {
                self.checkpoint()?;
                Ok(value)
            }
        }
    }

    pub fn begin_logical_request(&mut self) -> Result<()> {
        self.checkpoint()?;
        if self.usage.logical_requests >= self.limits.logical_requests {
            return Err(Failure::Limit(LimitReason::LogicalRequests));
        }
        self.usage.logical_requests += 1;
        Ok(())
    }

    pub fn check_source_bytes(&self, bytes: u64) -> Result<()> {
        self.checkpoint()?;
        if bytes > self.limits.source_bytes - self.usage.source_bytes {
            return Err(Failure::Limit(LimitReason::SourceBytes));
        }
        Ok(())
    }

    pub fn record_source_bytes(&mut self, bytes: u64) -> Result<()> {
        if bytes > self.limits.source_bytes - self.usage.source_bytes {
            return Err(Failure::Limit(LimitReason::SourceBytes));
        }
        self.usage.source_bytes += bytes;
        self.checkpoint()
    }

    pub fn check_wire_bytes(&self, bytes: usize) -> Result<()> {
        self.checkpoint()?;
        if bytes as u64 > self.limits.wire_bytes - self.usage.wire_bytes() {
            return Err(Failure::Limit(LimitReason::WireBytes));
        }
        Ok(())
    }

    /// Wait for an authorized endpoint once and freeze its answer or refusal for this operation.
    pub async fn freeze_endpoint(&mut self, endpoint: &Endpoint) -> Result<Vec<SocketAddr>> {
        self.checkpoint()?;
        if let Some((_, addresses)) = self
            .resolved
            .iter()
            .find(|(previous, _)| previous == endpoint)
        {
            return addresses.clone();
        }
        if self.resolved.len() >= MAX_FROZEN_ENDPOINTS {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let resolved = match endpoint.ip_addr() {
            Some(ip) => Ok(vec![SocketAddr::new(ip, endpoint.port())]),
            None => resolver::resolve(self, endpoint).await,
        };
        self.resolved.push((endpoint.clone(), resolved.clone()));
        resolved
    }

    /// Count an actual TCP attempt against the same budget as every other segment or RPC.
    pub async fn connect(&mut self, address: SocketAddr) -> Result<TcpStream> {
        self.checkpoint()?;
        if !self.resolved.iter().any(|(_, resolved)| {
            resolved
                .as_ref()
                .is_ok_and(|addresses| addresses.contains(&address))
        }) {
            return Err(Failure::InvalidRequest);
        }
        if self.usage.physical_attempts >= self.limits.physical_attempts {
            return Err(Failure::Limit(LimitReason::PhysicalAttempts));
        }
        let socket = if address.is_ipv4() {
            TcpSocket::new_v4()
        } else {
            TcpSocket::new_v6()
        }
        .map_err(|_| Failure::Connect)?;
        socket
            .set_recv_buffer_size(IO_CHUNK_BYTES as u32)
            .map_err(|_| Failure::Io)?;
        socket
            .set_send_buffer_size(IO_CHUNK_BYTES as u32)
            .map_err(|_| Failure::Io)?;
        let mut started = false;
        let connected = self
            .wait(async {
                started = true;
                time::timeout(CONNECT_TIMEOUT, socket.connect(address)).await
            })
            .await;
        self.usage.physical_attempts += u32::from(started);
        let stream = connected?
            .map_err(|_| Failure::Connect)?
            .map_err(|_| Failure::Connect)?;
        if stream.peer_addr().map_err(|_| Failure::Io)? != address {
            return Err(Failure::Protocol);
        }
        stream.set_nodelay(true).map_err(|_| Failure::Io)?;
        Ok(stream)
    }

    pub async fn read_exact(&mut self, stream: &TcpStream, output: &mut [u8]) -> Result<()> {
        self.check_wire_bytes(output.len())?;
        let mut position = 0;
        while position < output.len() {
            self.wait(stream.readable())
                .await?
                .map_err(|_| Failure::Io)?;
            let end = output.len().min(position + IO_CHUNK_BYTES);
            match stream.try_read(&mut output[position..end]) {
                Ok(0) => return Err(Failure::Eof),
                Ok(count) => {
                    self.usage.wire_bytes_received += count as u64;
                    position += count;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(_) => return Err(Failure::Io),
            }
        }
        self.checkpoint()
    }

    pub async fn write_all(&mut self, stream: &TcpStream, input: &[u8]) -> Result<()> {
        self.check_wire_bytes(input.len())?;
        let mut position = 0;
        while position < input.len() {
            self.wait(stream.writable())
                .await?
                .map_err(|_| Failure::Io)?;
            let end = input.len().min(position + IO_CHUNK_BYTES);
            match stream.try_write(&input[position..end]) {
                Ok(0) => return Err(Failure::Eof),
                Ok(count) => {
                    self.usage.wire_bytes_sent += count as u64;
                    position += count;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(_) => return Err(Failure::Io),
            }
        }
        self.checkpoint()
    }
}
