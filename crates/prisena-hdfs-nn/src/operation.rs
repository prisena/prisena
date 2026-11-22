use std::{
    future::Future,
    io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use prisena_hdfs_contract::{Endpoint, MAX_KDC_ENDPOINTS};
use tokio::{
    net::{TcpSocket, TcpStream},
    sync::{Mutex, watch},
    time,
};

use crate::{Failure, KerberosNameNodeFacts, LimitReason, NameNodeObservation, Result, resolver};

#[cfg(feature = "kerberos")]
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_WINDOW: Duration = Duration::from_secs(15);
const MAX_REQUEST_ATTEMPTS: u32 = 3;
const MAX_KDC_ATTEMPTS: u32 = (MAX_KDC_ENDPOINTS * resolver::MAX_DNS_ADDRESSES) as u32;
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

/// Shared only by requests in one admitted storage operation.
#[derive(Clone, Default)]
pub struct OperationScope(Arc<ScopeState>);

type ResolvedEndpoint = (Endpoint, Result<Vec<SocketAddr>>);

#[derive(Default)]
struct ScopeState {
    entries: Mutex<Vec<ResolvedEndpoint>>,
    namenode: crate::client::NameNodeLoan,
    #[cfg(feature = "kerberos")]
    read_ticket: OnceLock<ReadTicketDeadline>,
}

#[cfg(feature = "kerberos")]
struct ReadTicketDeadline {
    monotonic: Instant,
    unix_seconds: u64,
}

impl OperationScope {
    /// Release the operation's connection after all of its I/O has ended.
    /// A clean operation can return the connection to its own session.
    pub fn retire(&self, clean: bool) {
        self.0.namenode.retire(clean);
    }

    pub(crate) fn namenode(&self) -> &crate::client::NameNodeLoan {
        &self.0.namenode
    }

    pub(crate) fn same_operation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    #[cfg(feature = "kerberos")]
    pub(crate) fn pin_read_ticket(&self, monotonic: Instant, unix_seconds: u64) {
        let _ = self.0.read_ticket.set(ReadTicketDeadline {
            monotonic,
            unix_seconds,
        });
    }

    /// The original read generation's live monotonic deadline, if pinned.
    #[cfg(feature = "kerberos")]
    pub fn read_ticket_deadline(&self) -> Result<Option<Instant>> {
        self.0
            .read_ticket
            .get()
            .map(|ticket| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| Failure::Protocol)?;
                if Instant::now() >= ticket.monotonic || now.as_secs() >= ticket.unix_seconds {
                    return Err(Failure::CredentialExpired);
                }
                Ok(ticket.monotonic)
            })
            .transpose()
    }
}

#[derive(Clone, Copy)]
pub enum ProtocolBytes {
    Source,
    Wire,
}

/// A length reserved from the Host's original operation for one I/O.
pub trait ByteReservation: Send {
    fn consumed(&mut self, bytes: u64) -> Result<()>;
}

/// The original operation's source allowance for one protected block segment.
#[cfg(feature = "kerberos")]
pub struct VerifiedSourceAllowance {
    operation: Arc<()>,
    remaining: u64,
    reservation: Option<Box<dyn ByteReservation>>,
}

#[cfg(feature = "kerberos")]
impl VerifiedSourceAllowance {
    pub fn check(&self, bytes: u64) -> Result<()> {
        if bytes > self.remaining {
            Err(Failure::Limit(LimitReason::SourceBytes))
        } else {
            Ok(())
        }
    }
}

/// The Storage Access Layer supplies the live original budget and per-call
/// usage destination. Each read or write reports actual bytes before yielding.
pub trait ProtocolBudget: Send + Sync {
    fn checkpoint(&self) -> Result<()>;
    fn request(&self) -> Result<()>;
    fn attempt(&self) -> Result<()>;
    fn reserve(&self, kind: ProtocolBytes, bytes: u64) -> Result<Box<dyn ByteReservation>>;
}

enum Budget {
    Standalone(OperationLimits),
    Host {
        deadline: Instant,
        budget: Box<dyn ProtocolBudget>,
        maximum_attempts: u32,
    },
}

/// A bounded operation including its actual usage on failure and cancellation.
pub struct Operation {
    scope: OperationScope,
    budget: Budget,
    cancellation: Cancellation,
    usage: OperationUsage,
    name_node_exchange: Option<NameNodeExchange>,
    #[cfg(feature = "kerberos")]
    data_node_protection: Option<crate::DataNodeProtection>,
    #[cfg(feature = "kerberos")]
    data_node_protection_refusal: Option<crate::DataNodeProtection>,
    #[cfg(feature = "kerberos")]
    verified_source_owner: Option<Arc<()>>,
    request_deadline: Option<Instant>,
    request_attempts_left: u32,
}

struct NameNodeExchange {
    endpoint: Endpoint,
    outcome: NameNodeOutcome,
}

enum NameNodeOutcome {
    Completed(NameNodeObservation),
    #[cfg(feature = "kerberos")]
    MinimumRefused(KerberosNameNodeFacts),
}

impl Operation {
    pub fn new(limits: OperationLimits, cancellation: Cancellation) -> Self {
        Self::with_budget(
            OperationScope::default(),
            Budget::Standalone(limits),
            cancellation,
        )
    }

    pub fn for_storage(
        scope: OperationScope,
        deadline: Instant,
        budget: impl ProtocolBudget + 'static,
        maximum_attempts: u32,
    ) -> Self {
        Self::with_budget(
            scope,
            Budget::Host {
                deadline,
                budget: Box::new(budget),
                maximum_attempts: maximum_attempts.min(MAX_REQUEST_ATTEMPTS),
            },
            Cancellation::default(),
        )
    }

    fn with_budget(scope: OperationScope, budget: Budget, cancellation: Cancellation) -> Self {
        Self {
            scope,
            budget,
            cancellation,
            usage: OperationUsage::default(),
            name_node_exchange: None,
            #[cfg(feature = "kerberos")]
            data_node_protection: None,
            #[cfg(feature = "kerberos")]
            data_node_protection_refusal: None,
            #[cfg(feature = "kerberos")]
            verified_source_owner: None,
            request_deadline: None,
            request_attempts_left: 0,
        }
    }

    pub fn usage(&self) -> OperationUsage {
        self.usage
    }

    /// Facts recorded when the latest NameNode RPC exchange completed.
    pub fn name_node_observation(&self) -> Option<&NameNodeObservation> {
        match self
            .name_node_exchange
            .as_ref()
            .map(|exchange| &exchange.outcome)
        {
            Some(NameNodeOutcome::Completed(observation)) => Some(observation),
            _ => None,
        }
    }

    /// A mutually authenticated, signed offer refused by the configured minimum.
    pub fn name_node_minimum_refusal(&self) -> Option<&KerberosNameNodeFacts> {
        match self
            .name_node_exchange
            .as_ref()
            .map(|exchange| &exchange.outcome)
        {
            #[cfg(feature = "kerberos")]
            Some(NameNodeOutcome::MinimumRefused(facts)) => Some(facts),
            _ => None,
        }
    }

    /// The explicit NameNode that produced the latest completed reply or
    /// verified protection refusal.
    pub fn responding_name_node(&self) -> Option<&Endpoint> {
        self.name_node_exchange
            .as_ref()
            .map(|exchange| &exchange.endpoint)
    }

    pub(crate) fn begin_name_node_exchange(&mut self) {
        self.name_node_exchange = None;
    }

    pub(crate) fn observe_name_node(
        &mut self,
        endpoint: &Endpoint,
        observation: NameNodeObservation,
    ) {
        self.name_node_exchange = Some(NameNodeExchange {
            endpoint: endpoint.clone(),
            outcome: NameNodeOutcome::Completed(observation),
        });
    }

    #[cfg(feature = "kerberos")]
    pub(crate) fn refuse_name_node_protection(
        &mut self,
        endpoint: &Endpoint,
        facts: KerberosNameNodeFacts,
    ) {
        self.name_node_exchange = Some(NameNodeExchange {
            endpoint: endpoint.clone(),
            outcome: NameNodeOutcome::MinimumRefused(facts),
        });
    }

    pub(crate) fn scope(&self) -> &OperationScope {
        &self.scope
    }

    fn deadline(&self) -> Instant {
        match &self.budget {
            Budget::Standalone(limits) => limits.deadline,
            Budget::Host { deadline, .. } => *deadline,
        }
    }

    pub fn checkpoint(&self) -> Result<()> {
        if let Budget::Host { budget, .. } = &self.budget {
            budget.checkpoint()?;
        }
        check_live(self.deadline(), &self.cancellation)?;
        #[cfg(feature = "kerberos")]
        self.scope.read_ticket_deadline()?;
        Ok(())
    }

    pub(crate) async fn wait<T>(&self, task: impl Future<Output = T>) -> Result<T> {
        self.checkpoint_request()?;
        let result = wait_live(self.io_deadline(), &self.cancellation, task).await;
        self.checkpoint_request()?;
        result
    }

    fn io_deadline(&self) -> Instant {
        let deadline = self
            .request_deadline
            .unwrap_or(self.deadline())
            .min(self.deadline());
        #[cfg(feature = "kerberos")]
        let deadline = self
            .scope
            .0
            .read_ticket
            .get()
            .map_or(deadline, |ticket| deadline.min(ticket.monotonic));
        deadline
    }

    pub(crate) fn checkpoint_request(&self) -> Result<()> {
        self.checkpoint()?;
        check_live(self.io_deadline(), &self.cancellation)
    }

    pub fn begin_logical_request(&mut self) -> Result<()> {
        let attempts = match self.budget {
            Budget::Standalone(_) => MAX_REQUEST_ATTEMPTS,
            Budget::Host {
                maximum_attempts, ..
            } => maximum_attempts,
        };
        self.begin_request(attempts)
    }

    /// Start one KDC exchange with room for a single pass through the ordered
    /// endpoints and their frozen addresses, subject to the original bound.
    pub fn begin_kdc_exchange(&mut self) -> Result<()> {
        self.begin_request(MAX_KDC_ATTEMPTS)
    }

    fn begin_request(&mut self, attempts: u32) -> Result<()> {
        self.checkpoint()?;
        match &self.budget {
            Budget::Standalone(limits)
                if self.usage.logical_requests >= limits.logical_requests =>
            {
                return Err(Failure::Limit(LimitReason::LogicalRequests));
            }
            Budget::Host { budget, .. } => budget.request()?,
            Budget::Standalone(_) => {}
        }
        self.usage.logical_requests += 1;
        self.request_deadline = Some(Instant::now() + REQUEST_WINDOW);
        self.request_attempts_left = attempts;
        Ok(())
    }

    pub fn check_source_bytes(&self, bytes: u64) -> Result<()> {
        drop(self.reserve(ProtocolBytes::Source, bytes)?);
        Ok(())
    }

    pub fn check_wire_bytes(&self, bytes: usize) -> Result<()> {
        drop(self.reserve(ProtocolBytes::Wire, bytes as u64)?);
        Ok(())
    }

    /// Reserve an aligned segment before its protected records can read ahead.
    #[cfg(feature = "kerberos")]
    pub fn reserve_verified_source(&mut self, bytes: u64) -> Result<VerifiedSourceAllowance> {
        self.checkpoint_request()?;
        let reservation = self.reserve(ProtocolBytes::Source, bytes)?;
        let operation = self
            .verified_source_owner
            .get_or_insert_with(|| Arc::new(()));
        Ok(VerifiedSourceAllowance {
            operation: Arc::clone(operation),
            remaining: bytes,
            reservation,
        })
    }

    /// Consume the source portion of a verified record within its segment.
    #[cfg(feature = "kerberos")]
    pub fn consume_verified_source(
        &mut self,
        allowance: &mut VerifiedSourceAllowance,
        bytes: u64,
    ) -> Result<()> {
        self.checkpoint_request()?;
        if !self
            .verified_source_owner
            .as_ref()
            .is_some_and(|operation| Arc::ptr_eq(operation, &allowance.operation))
        {
            return Err(Failure::InvalidRequest);
        }
        allowance.check(bytes)?;
        if matches!(self.budget, Budget::Standalone(_)) {
            self.check_source_bytes(bytes)?;
        }
        if let Some(reservation) = &mut allowance.reservation {
            reservation.consumed(bytes)?;
        }
        allowance.remaining -= bytes;
        self.usage.source_bytes += bytes;
        Ok(())
    }

    #[cfg(feature = "kerberos")]
    pub fn data_node_protection(&self) -> Option<crate::DataNodeProtection> {
        self.data_node_protection
    }

    /// Start a transfer's observations while keeping the operation budget.
    #[cfg(feature = "kerberos")]
    pub fn start_data_node_range(&mut self) {
        self.data_node_protection = None;
        self.data_node_protection_refusal = None;
    }

    /// Facts from the link that failed its protection admission.
    #[cfg(feature = "kerberos")]
    pub fn data_node_protection_refusal(&self) -> Option<crate::DataNodeProtection> {
        self.data_node_protection_refusal
    }

    #[cfg(feature = "kerberos")]
    pub fn refuse_data_node_protection(&mut self, observed: crate::DataNodeProtection) {
        self.data_node_protection_refusal = Some(observed);
    }

    /// Preserve the protection common to the DataNode transfers in this range.
    #[cfg(feature = "kerberos")]
    pub fn observe_data_node_protection(&mut self, observed: crate::DataNodeProtection) {
        self.data_node_protection = Some(
            self.data_node_protection
                .map_or(observed, |current| current.common_protection(observed)),
        );
    }

    fn reserve(&self, kind: ProtocolBytes, bytes: u64) -> Result<Option<Box<dyn ByteReservation>>> {
        self.checkpoint()?;
        if bytes == 0 {
            return Ok(None);
        }
        match &self.budget {
            Budget::Host { budget, .. } => budget.reserve(kind, bytes).map(Some),
            Budget::Standalone(limits) => {
                let (remaining, axis) = match kind {
                    ProtocolBytes::Source => (
                        limits.source_bytes - self.usage.source_bytes,
                        LimitReason::SourceBytes,
                    ),
                    ProtocolBytes::Wire => (
                        limits.wire_bytes - self.usage.wire_bytes(),
                        LimitReason::WireBytes,
                    ),
                };
                if bytes > remaining {
                    Err(Failure::Limit(axis))
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// Wait for an authorized endpoint once and freeze its answer or refusal for this operation.
    pub async fn freeze_endpoint(&mut self, endpoint: &Endpoint) -> Result<Vec<SocketAddr>> {
        self.checkpoint()?;
        let mut frozen = self.wait(self.scope.0.entries.lock()).await?;
        if let Some((_, addresses)) = frozen.iter().find(|(previous, _)| previous == endpoint) {
            return addresses.clone();
        }
        if frozen.len() >= MAX_FROZEN_ENDPOINTS {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let resolved = match endpoint.ip_addr() {
            Some(ip) => Ok(vec![SocketAddr::new(ip, endpoint.port())]),
            None => resolver::resolve(self, endpoint).await,
        };
        if resolved.is_ok() || resolved == Err(Failure::Connect) {
            frozen.push((endpoint.clone(), resolved.clone()));
        }
        resolved
    }

    /// Count an actual TCP attempt against the same budget as every other segment or RPC.
    pub async fn connect(&mut self, address: SocketAddr) -> Result<TcpStream> {
        self.check_attempt()?;
        let deadline = self.io_deadline();
        if !self
            .wait(self.scope.0.entries.lock())
            .await?
            .iter()
            .any(|(_, resolved)| {
                resolved
                    .as_ref()
                    .is_ok_and(|addresses| addresses.contains(&address))
            })
        {
            return Err(Failure::InvalidRequest);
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
        let connected = wait_live(deadline, &self.cancellation, async {
            if let Budget::Host { budget, .. } = &self.budget {
                budget.attempt()?;
            }
            self.usage.physical_attempts += 1;
            self.request_attempts_left -= 1;
            time::timeout(CONNECT_TIMEOUT, socket.connect(address))
                .await
                .map_err(|_| Failure::Connect)?
                .map_err(|_| Failure::Connect)
        })
        .await;
        self.checkpoint_request()?;
        let stream = connected??;
        if stream.peer_addr().map_err(|_| Failure::Io)? != address {
            return Err(Failure::Protocol);
        }
        stream.set_nodelay(true).map_err(|_| Failure::Io)?;
        Ok(stream)
    }

    pub(crate) fn attempt_reused_connection(&mut self) -> Result<()> {
        self.check_attempt()?;
        if let Budget::Host { budget, .. } = &self.budget {
            budget.attempt()?;
        }
        self.usage.physical_attempts += 1;
        self.request_attempts_left -= 1;
        Ok(())
    }

    pub(crate) fn remaining_request_attempts(&self) -> u32 {
        self.request_attempts_left
    }

    fn check_attempt(&self) -> Result<()> {
        self.checkpoint_request()?;
        if self.request_deadline.is_none() {
            return Err(Failure::InvalidRequest);
        }
        if matches!(&self.budget, Budget::Standalone(limits) if self.usage.physical_attempts >= limits.physical_attempts)
            || self.remaining_request_attempts() == 0
        {
            return Err(Failure::Limit(LimitReason::PhysicalAttempts));
        }
        Ok(())
    }

    pub async fn read_exact(&mut self, stream: &TcpStream, output: &mut [u8]) -> Result<()> {
        let wire_length = output.len();
        self.read_frame(stream, output, wire_length).await
    }

    /// Source bytes follow the frame's protocol prefix. Account for both
    /// immediately, including when the next read fails or the future is dropped.
    pub async fn read_frame(
        &mut self,
        stream: &TcpStream,
        output: &mut [u8],
        source_start: usize,
    ) -> Result<()> {
        let data_bytes = output
            .len()
            .checked_sub(source_start)
            .ok_or(Failure::InvalidRequest)?;
        let mut source = self.reserve(ProtocolBytes::Source, data_bytes as u64)?;
        let mut wire = self.reserve(ProtocolBytes::Wire, output.len() as u64)?;
        let mut position = 0;
        while position < output.len() {
            self.wait(stream.readable())
                .await?
                .map_err(|_| Failure::Io)?;
            let end = output.len().min(position + IO_CHUNK_BYTES);
            match stream.try_read(&mut output[position..end]) {
                Ok(0) => return Err(Failure::Eof),
                Ok(count) => {
                    let data = (position + count).saturating_sub(position.max(source_start)) as u64;
                    self.usage.wire_bytes_received += count as u64;
                    self.usage.source_bytes += data;
                    if let Some(wire) = &mut wire {
                        wire.consumed(count as u64)?;
                    }
                    if let Some(source) = &mut source {
                        source.consumed(data)?;
                    }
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
        self.checkpoint_request()
    }

    pub async fn write_all(&mut self, stream: &TcpStream, input: &[u8]) -> Result<()> {
        self.write_all_checked(stream, input, || Ok(())).await
    }

    /// Check the caller's credential after readiness and before each actual write.
    pub async fn write_all_checked(
        &mut self,
        stream: &TcpStream,
        input: &[u8],
        mut check_credential: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        let mut wire = self.reserve(ProtocolBytes::Wire, input.len() as u64)?;
        let mut position = 0;
        while position < input.len() {
            self.wait(stream.writable())
                .await?
                .map_err(|_| Failure::Io)?;
            check_credential()?;
            self.checkpoint_request()?;
            let end = input.len().min(position + IO_CHUNK_BYTES);
            match stream.try_write(&input[position..end]) {
                Ok(0) => return Err(Failure::Eof),
                Ok(count) => {
                    self.usage.wire_bytes_sent += count as u64;
                    if let Some(wire) = &mut wire {
                        wire.consumed(count as u64)?;
                    }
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
        self.checkpoint_request()
    }
}

fn check_live(deadline: Instant, cancellation: &Cancellation) -> Result<()> {
    if *cancellation.0.borrow() {
        Err(Failure::Canceled)
    } else if Instant::now() >= deadline {
        Err(Failure::Deadline)
    } else {
        Ok(())
    }
}

async fn wait_live<T>(
    deadline: Instant,
    cancellation: &Cancellation,
    task: impl Future<Output = T>,
) -> Result<T> {
    check_live(deadline, cancellation)?;
    tokio::select! {
        biased;
        () = cancellation.canceled() => Err(Failure::Canceled),
        () = time::sleep_until(deadline.into()) => Err(Failure::Deadline),
        value = task => {
            check_live(deadline, cancellation)?;
            Ok(value)
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "kerberos")]
    #[test]
    fn data_node_refusal_is_distinct_from_successful_segment_facts() {
        use super::*;
        use crate::DataNodeProtection;

        let mut operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(5),
                logical_requests: 2,
                physical_attempts: 2,
                source_bytes: 16,
                wire_bytes: 256,
            },
            Cancellation::default(),
        );
        operation.observe_data_node_protection(DataNodeProtection::TripleDesPrivacy);
        assert_eq!(operation.data_node_protection_refusal(), None);
        operation.refuse_data_node_protection(DataNodeProtection::AesCtrPrivacy);
        assert_eq!(
            operation.data_node_protection(),
            Some(DataNodeProtection::TripleDesPrivacy)
        );
        assert_eq!(
            operation.data_node_protection_refusal(),
            Some(DataNodeProtection::AesCtrPrivacy)
        );
        operation.begin_logical_request().unwrap();
        operation.start_data_node_range();
        assert_eq!(operation.data_node_protection(), None);
        assert_eq!(operation.data_node_protection_refusal(), None);
        assert_eq!(operation.usage().logical_requests, 1);
    }
    #[cfg(feature = "kerberos")]
    #[tokio::test]
    async fn a_range_wait_ends_at_its_original_scoped_ticket_expiry() {
        use super::*;

        let now = Instant::now();
        let limits = OperationLimits {
            deadline: now + Duration::from_secs(5),
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 16,
            wire_bytes: 256,
        };
        let scope = OperationScope::default();
        let mut operation = Operation::with_budget(
            scope.clone(),
            Budget::Standalone(limits),
            Cancellation::default(),
        );
        operation.begin_logical_request().unwrap();
        scope.pin_read_ticket(Instant::now() + Duration::from_millis(25), u64::MAX);
        scope.pin_read_ticket(limits.deadline, u64::MAX);
        assert_eq!(
            operation.wait(std::future::pending::<()>()).await,
            Err(Failure::CredentialExpired)
        );
        let next =
            Operation::with_budget(scope, Budget::Standalone(limits), Cancellation::default());
        assert_eq!(next.checkpoint(), Err(Failure::CredentialExpired));
    }

    #[cfg(feature = "kerberos")]
    #[tokio::test]
    async fn a_ready_socket_rechecks_the_generation_after_the_peer_credential() {
        use super::*;
        use tokio::io::AsyncReadExt;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let endpoint = Endpoint::new("127.0.0.1", address.port()).unwrap();
        let mut operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(5),
                logical_requests: 1,
                physical_attempts: 1,
                source_bytes: 0,
                wire_bytes: 256,
            },
            Cancellation::default(),
        );
        operation.begin_logical_request().unwrap();
        operation.freeze_endpoint(&endpoint).await.unwrap();
        let (connected, accepted) = tokio::join!(operation.connect(address), listener.accept());
        let connected = connected.unwrap();
        let (mut accepted, _) = accepted.unwrap();
        let scope = operation.scope().clone();
        let result = operation
            .write_all_checked(&connected, b"request", || {
                scope.pin_read_ticket(Instant::now(), u64::MAX);
                Ok(())
            })
            .await;
        assert_eq!(result, Err(Failure::CredentialExpired));
        assert_eq!(operation.usage().wire_bytes_sent, 0);
        drop(connected);
        assert_eq!(accepted.read(&mut [0]).await.unwrap(), 0);
    }
    #[cfg(feature = "kerberos")]
    #[test]
    fn data_node_facts_keep_only_protection_common_to_every_transfer() {
        use crate::DataNodeProtection::*;
        use prisena_hdfs_contract::MinimumProtectionV2;

        assert!(AesCtrPrivacy.satisfies(MinimumProtectionV2::PrivacyRequired));
        assert!(!AesCtrPrivacy.satisfies(MinimumProtectionV2::IntegrityRequired));
        assert_eq!(
            TripleDesPrivacy.common_protection(AesCtrPrivacy),
            MixedPrivacy
        );
        assert_eq!(MixedPrivacy.common_protection(Integrity), Authentication);
        assert_eq!(TripleDesPrivacy.common_protection(Integrity), Integrity);
        assert_eq!(AesCtrPrivacy.common_protection(Plaintext), Plaintext);
    }
    #[cfg(feature = "kerberos")]
    #[test]
    fn source_allowance_cannot_charge_another_call_with_the_same_scope() {
        use super::*;

        let scope = OperationScope::default();
        let limits = OperationLimits {
            deadline: Instant::now() + Duration::from_secs(5),
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 16,
            wire_bytes: 256,
        };
        let mut first = Operation::with_budget(
            scope.clone(),
            Budget::Standalone(limits),
            Cancellation::default(),
        );
        let mut second =
            Operation::with_budget(scope, Budget::Standalone(limits), Cancellation::default());
        first.begin_logical_request().unwrap();
        second.begin_logical_request().unwrap();
        let mut original = first.reserve_verified_source(16).unwrap();
        let _other = second.reserve_verified_source(16).unwrap();
        assert_eq!(
            second.consume_verified_source(&mut original, 8),
            Err(Failure::InvalidRequest)
        );
        assert_eq!(second.usage().source_bytes, 0);
        first.consume_verified_source(&mut original, 8).unwrap();
        assert_eq!(first.usage().source_bytes, 8);
    }
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn per_request_attempts_and_deadline_keep_the_original_operation_totals() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let endpoint = Endpoint::new("127.0.0.1", address.port()).unwrap();
        let mut operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(30),
                logical_requests: 2,
                physical_attempts: 10,
                source_bytes: 0,
                wire_bytes: 0,
            },
            Cancellation::default(),
        );
        operation.begin_logical_request().unwrap();
        assert_eq!(
            operation.freeze_endpoint(&endpoint).await.unwrap(),
            vec![address]
        );
        for _ in 0..3 {
            let (attempt, accepted) = tokio::join!(operation.connect(address), listener.accept());
            drop(attempt.unwrap());
            drop(accepted.unwrap());
        }
        assert_eq!(
            operation.connect(address).await.err(),
            Some(Failure::Limit(LimitReason::PhysicalAttempts))
        );
        operation.request_deadline = Some(Instant::now());
        assert_eq!(
            operation.connect(address).await.err(),
            Some(Failure::Deadline)
        );
        operation.begin_logical_request().unwrap();
        let (attempt, accepted) = tokio::join!(operation.connect(address), listener.accept());
        drop(attempt.unwrap());
        drop(accepted.unwrap());
        assert_eq!(operation.usage().logical_requests, 2);
        assert_eq!(operation.usage().physical_attempts, 4);
    }

    #[tokio::test]
    async fn credential_is_checked_before_every_socket_write() {
        use tokio::io::AsyncReadExt;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let endpoint = Endpoint::new("127.0.0.1", address.port()).unwrap();
        let mut operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(5),
                logical_requests: 1,
                physical_attempts: 1,
                source_bytes: 0,
                wire_bytes: 128 * 1024,
            },
            Cancellation::default(),
        );
        operation.begin_logical_request().unwrap();
        operation.freeze_endpoint(&endpoint).await.unwrap();
        let (connected, accepted) = tokio::join!(operation.connect(address), listener.accept());
        let connected = connected.unwrap();
        let (mut accepted, _) = accepted.unwrap();
        let input = vec![b'a'; IO_CHUNK_BYTES + 1];
        let mut checks = 0;
        let (sent, received) = tokio::join!(
            async {
                let result = operation
                    .write_all_checked(&connected, &input, || {
                        checks += 1;
                        if checks > 1 {
                            return Err(Failure::CredentialExpired);
                        }
                        Ok(())
                    })
                    .await;
                drop(connected);
                result
            },
            async {
                let mut bytes = Vec::new();
                tokio::time::timeout(Duration::from_secs(2), accepted.read_to_end(&mut bytes))
                    .await
                    .unwrap()
                    .unwrap();
                bytes
            },
        );
        assert_eq!(sent, Err(Failure::CredentialExpired));
        assert_eq!(checks, 2);
        assert!(!received.is_empty());
        assert!(received.len() <= IO_CHUNK_BYTES);
        assert_eq!(operation.usage().wire_bytes_sent, received.len() as u64);
    }
}
