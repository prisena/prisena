#[cfg(feature = "kerberos")]
use crate::{KerberosNameNodeFacts, NameNodeProtection};
#[cfg(feature = "kerberos")]
use krb5::stock::Tickets;
use prisena_hdfs_contract::{
    HdfsAbsolutePath, HdfsAuthenticationV2, HdfsConnectionConfigV2, MinimumProtectionV2,
};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tokio::net::TcpStream;

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;

use crate::{
    Failure, LimitReason, NameNodeObservation, Operation, Result, UnsupportedSource,
    metadata::{self, DirectoryListing, Entry, LocatedFile, ObservationOrigin, ServerDefaults},
    proto::{self, Budget, Builder, Message},
};

const PROTOCOL: &str = "org.apache.hadoop.hdfs.protocol.ClientProtocol";
const SIMPLE_PREAMBLE: &[u8; 7] = b"hrpc\x09\x00\x00";
const CONNECTION_CONTEXT_ID: i32 = -3;
pub(crate) const SASL_CALL_ID: i32 = -33;
const AUTHORIZATION_FAILED_ID: u64 = u32::MAX as u64;
const CALL_ID: i32 = 1;
const MAX_SERVER_TEXT: usize = 4096;
const STANDBY_EXCEPTION: &str = "org.apache.hadoop.ipc.StandbyException";

/// A configured nameservice. Sockets and DNS results are bound to the caller's
/// operation, and the Connection configuration grants no path scope.
pub struct NameNodeClient {
    configuration: Arc<HdfsConnectionConfigV2>,
    pool: Option<Arc<ConnectionPool>>,
    #[cfg(feature = "kerberos")]
    tickets: Option<Box<[Arc<Tickets>]>>,
}

impl NameNodeClient {
    pub fn new(config: &HdfsConnectionConfigV2) -> Result<Self> {
        simple_user(config)?;
        require_plaintext(config)?;
        Ok(Self {
            configuration: Arc::new(config.clone()),
            pool: None,
            #[cfg(feature = "kerberos")]
            tickets: None,
        })
    }

    /// A NameNode client owned by one Host Storage Session.
    pub fn for_storage_session(config: &HdfsConnectionConfigV2) -> Result<Self> {
        require_plaintext(config)?;
        Self::for_storage_check(config)
    }

    /// Open a diagnostic client with the exact Connection configuration.
    /// The higher minimum remains in force for ordinary RPCs.
    pub fn for_storage_check(config: &HdfsConnectionConfigV2) -> Result<Self> {
        simple_user(config)?;
        Ok(Self {
            configuration: Arc::new(config.clone()),
            pool: Some(Arc::new(ConnectionPool::default())),
            #[cfg(feature = "kerberos")]
            tickets: None,
        })
    }

    /// Use Host-owned Kerberos tickets for one configured NameNode.
    #[cfg(feature = "kerberos")]
    pub fn for_kerberos_session(
        config: &HdfsConnectionConfigV2,
        tickets: Arc<Tickets>,
    ) -> Result<Self> {
        Self::for_kerberos_nameservice(config, vec![tickets])
    }

    /// The caller supplies one exact service credential for each configured
    /// NameNode, in configuration order, under the same admitted generation.
    #[cfg(feature = "kerberos")]
    pub fn for_kerberos_nameservice(
        config: &HdfsConnectionConfigV2,
        tickets: Vec<Arc<Tickets>>,
    ) -> Result<Self> {
        if !matches!(
            config.authentication(),
            HdfsAuthenticationV2::Kerberos { .. }
        ) || config.name_nodes().len() != tickets.len()
        {
            return Err(Failure::UnsupportedConfiguration);
        }
        Ok(Self {
            configuration: Arc::new(config.clone()),
            pool: Some(Arc::new(ConnectionPool::default())),
            tickets: Some(tickets.into_boxed_slice()),
        })
    }

    #[cfg(feature = "kerberos")]
    fn first_expiring_ticket(&self) -> Option<&Tickets> {
        self.tickets
            .as_deref()?
            .iter()
            .map(Arc::as_ref)
            .min_by_key(|ticket| ticket.expires_at())
    }

    #[cfg(feature = "kerberos")]
    fn tickets_for(&self, node: usize) -> Option<&Tickets> {
        self.tickets
            .as_deref()
            .map(|tickets| tickets[node].as_ref())
    }

    /// File and range calls within this operation retain the admitted
    /// generation's expiry, including I/O that goes directly to a DataNode.
    #[cfg(feature = "kerberos")]
    pub fn pin_file_read_ticket(&self, operation: &Operation) -> Result<()> {
        operation.checkpoint()?;
        if let Some(tickets) = self.first_expiring_ticket() {
            let deadline = crate::sasl::ticket_deadline(tickets)?.into_std();
            let expires =
                u64::try_from(tickets.expires_at()).map_err(|_| Failure::CredentialExpired)?;
            operation.scope().pin_read_ticket(deadline, expires);
        }
        operation.checkpoint()
    }

    /// Close idle connections and prevent a lent connection being returned.
    /// An already admitted call may still complete its exchange.
    pub fn drain(&self) {
        if let Some(pool) = &self.pool {
            let mut state = pool
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.draining = true;
            state.idle = None;
        }
    }

    pub async fn get_listing(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
        after: Option<&str>,
    ) -> Result<DirectoryListing> {
        self.get_listing_bounded(operation, path, after, metadata::MAX_DIRECTORY_ENTRIES)
            .await
    }

    pub async fn get_listing_bounded(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
        after: Option<&str>,
        maximum_entries: usize,
    ) -> Result<DirectoryListing> {
        if maximum_entries == 0 {
            return Err(Failure::Limit(LimitReason::DirectoryEntries));
        }
        let after = after.unwrap_or_default();
        if !after.is_empty() && !metadata::valid_entry_name(after) {
            return Err(Failure::InvalidRequest);
        }
        let mut request = Builder::new();
        request.text(1, path.as_str())?;
        request.text(2, after)?;
        request.uint(3, 0)?;
        self.call(operation, "getListing", request.finish(), |body, _| {
            metadata::directory_listing(body, after, maximum_entries)
        })
        .await
    }

    pub async fn get_file_info(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
    ) -> Result<Entry> {
        let mut request = Builder::new();
        request.text(1, path.as_str())?;
        self.call(operation, "getFileInfo", request.finish(), |body, _| {
            metadata::file_info(body)
        })
        .await
    }

    pub async fn get_located_file_info(
        &self,
        operation: &mut Operation,
        path: &HdfsAbsolutePath,
        need_block_token: bool,
    ) -> Result<LocatedFile> {
        let request = proto::located_file_info_request(path.as_str(), need_block_token)?;
        self.call(
            operation,
            "getLocatedFileInfo",
            request,
            |body, operation| {
                let origin = ObservationOrigin::new(&self.configuration, operation);
                metadata::located_file(body, origin, need_block_token)
            },
        )
        .await
    }

    pub async fn get_server_defaults(&self, operation: &mut Operation) -> Result<ServerDefaults> {
        self.check_protection()?;
        self.observe_server_defaults(operation).await
    }

    /// Obtain the data-transfer key inside the operation that observed the
    /// NameNode's encryption mode.
    #[cfg(feature = "kerberos")]
    pub async fn get_data_encryption_key(
        &self,
        operation: &mut Operation,
        defaults: &ServerDefaults,
    ) -> Result<metadata::DataEncryptionKey> {
        operation.checkpoint()?;
        defaults.admit_encryption_key(&self.configuration, operation)?;
        self.call(
            operation,
            "getDataEncryptionKey",
            Vec::new(),
            |body, operation| {
                metadata::decode_data_encryption_key(
                    body,
                    ObservationOrigin::new(&self.configuration, operation),
                )
            },
        )
        .await
    }

    /// The explicit Check observes the offered NameNode link. Its owner must
    /// evaluate minimum protection before admitting the candidate session.
    pub async fn check_server_defaults(&self, operation: &mut Operation) -> Result<ServerDefaults> {
        self.observe_server_defaults(operation).await
    }

    async fn observe_server_defaults(&self, operation: &mut Operation) -> Result<ServerDefaults> {
        self.exchange(
            operation,
            "getServerDefaults",
            Vec::new(),
            |body, operation| {
                let origin = ObservationOrigin::new(&self.configuration, operation);
                metadata::server_defaults(body, origin)
            },
        )
        .await
    }

    async fn call<T>(
        &self,
        operation: &mut Operation,
        method: &str,
        request: Vec<u8>,
        decode: impl FnOnce(&[u8], &Operation) -> Result<T>,
    ) -> Result<T> {
        self.check_protection()?;
        self.exchange(operation, method, request, decode).await
    }

    fn check_protection(&self) -> Result<()> {
        #[cfg(feature = "kerberos")]
        if self.tickets.is_some() {
            return Ok(());
        }
        require_plaintext(&self.configuration)
    }

    fn user(&self) -> Result<&str> {
        #[cfg(feature = "kerberos")]
        if let HdfsAuthenticationV2::Kerberos {
            client_principal, ..
        } = self.configuration.authentication()
        {
            return Ok(client_principal.as_str());
        }
        simple_user(&self.configuration)
    }

    async fn exchange<T>(
        &self,
        operation: &mut Operation,
        method: &str,
        request: Vec<u8>,
        decode: impl FnOnce(&[u8], &Operation) -> Result<T>,
    ) -> Result<T> {
        operation.begin_name_node_exchange();
        #[cfg(feature = "kerberos")]
        if let Some(tickets) = self.first_expiring_ticket() {
            operation.checkpoint()?;
            let result = match crate::sasl::ticket_deadline(tickets) {
                Ok(deadline) => tokio::time::timeout_at(
                    deadline,
                    self.exchange_candidates(operation, method, &request, decode),
                )
                .await
                .unwrap_or(Err(Failure::CredentialExpired)),
                Err(error) => Err(error),
            };
            if matches!(&result, Err(Failure::CredentialExpired)) {
                self.drain();
            }
            return result;
        }
        self.exchange_candidates(operation, method, &request, decode)
            .await
    }

    async fn exchange_candidates<T>(
        &self,
        operation: &mut Operation,
        method: &str,
        request: &[u8],
        decode: impl FnOnce(&[u8], &Operation) -> Result<T>,
    ) -> Result<T> {
        operation.begin_logical_request()?;
        let scope = operation.scope().clone();
        let loan = scope.namenode();
        let (_exchange, preferred) = match &self.pool {
            Some(pool) => (
                Some(operation.wait(loan.exchange.lock()).await?),
                loan.preferred_node(pool)?,
            ),
            None => (None, 0),
        };
        let count = self.configuration.name_nodes().len();
        let mut decode = Some(decode);
        let mut last_failure = Failure::Connect;
        for offset in 0..count {
            let node = (preferred + offset) % count;
            let has_alternative = offset + 1 < count;
            match self
                .exchange_request(
                    operation,
                    method,
                    request,
                    &mut decode,
                    node,
                    has_alternative,
                )
                .await
            {
                Err(error)
                    if decode.is_some()
                        && (error == Failure::Standby || error.is_transport_failure()) =>
                {
                    operation.checkpoint_request()?;
                    last_failure = error;
                    if operation.remaining_request_attempts() == 0 {
                        break;
                    }
                }
                result => return result,
            }
        }
        Err(last_failure)
    }

    async fn exchange_request<T>(
        &self,
        operation: &mut Operation,
        method: &str,
        request: &[u8],
        decode: &mut Option<impl FnOnce(&[u8], &Operation) -> Result<T>>,
        node: usize,
        has_alternative: bool,
    ) -> Result<T> {
        let user = self.user()?;
        let endpoint = self.configuration.name_nodes()[node].endpoint();
        let addresses = operation.freeze_endpoint(endpoint).await?;
        let scope = operation.scope().clone();
        let loan = scope.namenode();
        let cached = self
            .pool
            .as_ref()
            .map(|pool| loan.take(pool, node, &addresses))
            .transpose()?
            .flatten();
        let exchange = async {
            let (mut connection, outgoing) = if let Some(connection) = cached {
                let outgoing = encode_call(
                    None,
                    &connection.client_id,
                    connection.next_call,
                    method,
                    request,
                )?;
                operation.check_wire_bytes(outgoing.len())?;
                operation.attempt_reused_connection()?;
                (connection, outgoing)
            } else {
                if self.pool.as_ref().is_some_and(|pool| pool.draining()) {
                    return Err(Failure::CredentialUnavailable);
                }
                let mut client_id = [0; 16];
                getrandom::fill(&mut client_id).map_err(|_| Failure::Protocol)?;
                let simple_user = Some(user);
                #[cfg(feature = "kerberos")]
                let simple_user = simple_user.filter(|_| self.tickets.is_none());
                let outgoing = encode_call(simple_user, &client_id, CALL_ID, method, request)?;
                operation.check_wire_bytes(outgoing.len())?;
                let (stream, peer) = connect(
                    operation,
                    &addresses,
                    self.pool.as_ref().map(|_| loan),
                    has_alternative,
                )
                .await?;
                let connection = Connection {
                    stream,
                    peer,
                    node,
                    client_id,
                    next_call: CALL_ID,
                    #[cfg(feature = "kerberos")]
                    sasl: None,
                };
                (connection, outgoing)
            };

            #[cfg(feature = "kerberos")]
            if let Some(tickets) = self.tickets_for(node) {
                if let Some(layer) = &connection.sasl {
                    loan.record_protection(layer.protection().map_err(|_| Failure::Protocol)?);
                } else {
                    let (client, service) = kerberos_identity(&self.configuration, node)?;
                    connection.sasl = Some(
                        crate::sasl::open(
                            operation,
                            &connection.stream,
                            tickets,
                            client,
                            service,
                            loan.required_protection(self.configuration.minimum_protection()),
                            |protection| loan.record_protection(protection),
                        )
                        .await?,
                    );
                    let mut context = Vec::new();
                    append_context(&mut context, user, &connection.client_id)?;
                    connection.write_rpc(operation, &context).await?;
                }
            }

            // The connection stays local until the entire RPC and its result pass.
            // Cancellation or any transport or decode failure drops this socket.
            connection.write_rpc(operation, &outgoing).await?;
            let result = connection.read_rpc(operation).await.and_then(|response| {
                decode.take().ok_or(Failure::Protocol)?(response.body(), operation)
            });
            #[cfg(feature = "kerberos")]
            if let Some(tickets) = self.first_expiring_ticket() {
                operation.checkpoint_request()?;
                crate::sasl::ticket_time(tickets)?;
            }
            let result = result?;
            operation.checkpoint_request()?;
            operation.observe_name_node(self.observe_connection(&connection)?);
            if self.pool.is_some()
                && let Some(next_call) = connection.next_call.checked_add(1)
            {
                connection.next_call = next_call;
                loan.put(connection);
            }
            Ok(result)
        }
        .await;
        #[cfg(feature = "kerberos")]
        if let (Some(tickets), Err(Failure::KerberosProtectionInsufficient(protection))) =
            (self.tickets_for(node), &exchange)
        {
            operation.refuse_name_node_protection(self.kerberos_facts(
                node,
                tickets,
                *protection,
            )?);
        }
        if let Err(error) = exchange
            && !error.is_transport_failure()
            && self.pool.is_some()
        {
            loan.set_route(DialRoute::Failed(error));
        }
        match exchange {
            Err(error)
                if error.is_transport_failure()
                    && self.pool.as_ref().is_some_and(|pool| pool.draining()) =>
            {
                Err(Failure::CredentialUnavailable)
            }
            result => result,
        }
    }

    fn observe_connection(&self, connection: &Connection) -> Result<NameNodeObservation> {
        #[cfg(not(feature = "kerberos"))]
        let _ = connection;
        #[cfg(feature = "kerberos")]
        if let Some(tickets) = self.tickets_for(connection.node) {
            let protection = connection
                .sasl
                .as_ref()
                .ok_or(Failure::Protocol)?
                .protection()
                .map_err(|_| Failure::Protocol)?;
            return self
                .kerberos_facts(connection.node, tickets, protection)
                .map(NameNodeObservation::Kerberos);
        }
        Ok(NameNodeObservation::Simple)
    }

    #[cfg(feature = "kerberos")]
    fn kerberos_facts(
        &self,
        node: usize,
        tickets: &Tickets,
        protection: NameNodeProtection,
    ) -> Result<KerberosNameNodeFacts> {
        let (_, service) = kerberos_identity(&self.configuration, node)?;
        let ticket_encryption_type =
            u16::try_from(tickets.service_enctype()).map_err(|_| Failure::Protocol)?;
        Ok(KerberosNameNodeFacts {
            service_principal: service.as_str().to_owned(),
            ticket_encryption_type,
            protection,
        })
    }
}

#[derive(Default)]
struct ConnectionPool {
    state: Mutex<PoolState>,
}

impl ConnectionPool {
    fn draining(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .draining
    }
}

#[derive(Default)]
struct PoolState {
    idle: Option<Connection>,
    draining: bool,
}

#[derive(Default)]
pub(crate) struct NameNodeLoan {
    exchange: tokio::sync::Mutex<()>,
    state: Mutex<LoanState>,
}

#[derive(Default)]
struct LoanState {
    pool: Option<Arc<ConnectionPool>>,
    connection: Option<Connection>,
    node: usize,
    route: DialRoute,
    retired: bool,
    #[cfg(feature = "kerberos")]
    protection: Option<NameNodeProtection>,
}

enum DialRoute {
    Unconnected { next: usize },
    Pinned(SocketAddr),
    Failed(Failure),
}

impl Default for DialRoute {
    fn default() -> Self {
        Self::Unconnected { next: 0 }
    }
}

impl NameNodeLoan {
    fn preferred_node(&self, pool: &Arc<ConnectionPool>) -> Result<usize> {
        let loan = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if loan.retired {
            return Err(Failure::Canceled);
        }
        if let Some(original) = &loan.pool {
            return if Arc::ptr_eq(original, pool) {
                Ok(loan.node)
            } else {
                Err(Failure::InvalidRequest)
            };
        }
        let idle = pool
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(idle.idle.as_ref().map_or(0, |connection| connection.node))
    }

    fn take(
        &self,
        pool: &Arc<ConnectionPool>,
        node: usize,
        addresses: &[SocketAddr],
    ) -> Result<Option<Connection>> {
        let mut loan = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if loan.retired {
            return Err(Failure::Canceled);
        }
        if let Some(original) = &loan.pool {
            if !Arc::ptr_eq(original, pool) {
                return Err(Failure::InvalidRequest);
            }
            if loan.node != node {
                loan.node = node;
                loan.connection = None;
                loan.route = DialRoute::default();
            }
            if let Some(connection) = loan.connection.take() {
                if connection.node != node || !addresses.contains(&connection.peer) {
                    return Err(Failure::Protocol);
                }
                return Ok(Some(connection));
            }
            return if pool.draining() {
                Err(Failure::CredentialUnavailable)
            } else if let DialRoute::Failed(error) = loan.route {
                Err(error)
            } else {
                Ok(None)
            };
        }
        let mut idle = pool
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if idle.draining {
            return Err(Failure::CredentialUnavailable);
        }
        loan.pool = Some(Arc::clone(pool));
        loan.node = node;
        let connection = idle
            .idle
            .take()
            .filter(|connection| connection.node == node && addresses.contains(&connection.peer));
        if let Some(connection) = &connection {
            loan.route = DialRoute::Pinned(connection.peer);
        }
        Ok(connection)
    }

    fn dial_target(&self, addresses: &[SocketAddr]) -> Result<(SocketAddr, bool)> {
        let mut loan = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &mut loan.route {
            DialRoute::Unconnected { next } => {
                let address = addresses.get(*next).copied().ok_or(Failure::Connect)?;
                *next = (*next + 1) % addresses.len();
                Ok((address, true))
            }
            DialRoute::Pinned(peer) if addresses.contains(peer) => Ok((*peer, false)),
            DialRoute::Pinned(_) => Err(Failure::Protocol),
            DialRoute::Failed(error) => Err(*error),
        }
    }

    fn set_route(&self, route: DialRoute) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .route = route;
    }

    #[cfg(feature = "kerberos")]
    fn required_protection(&self, configured: MinimumProtectionV2) -> MinimumProtectionV2 {
        use MinimumProtectionV2::{FollowCluster, IntegrityRequired, PrivacyRequired};
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match (configured, state.protection) {
            (PrivacyRequired, _) | (_, Some(NameNodeProtection::Privacy)) => PrivacyRequired,
            (IntegrityRequired, _) | (_, Some(NameNodeProtection::Integrity)) => IntegrityRequired,
            _ => FollowCluster,
        }
    }

    #[cfg(feature = "kerberos")]
    fn record_protection(&self, protection: NameNodeProtection) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.protection = state.protection.max(Some(protection));
    }

    fn put(&self, connection: Connection) {
        let mut loan = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !loan.retired {
            loan.connection = Some(connection);
        }
    }

    pub(crate) fn retire(&self, clean: bool) {
        let mut loan = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loan.retired = true;
        let connection = loan.connection.take();
        let pool = loan.pool.take();
        if clean
            && let Some(pool) = pool
            && let Some(connection) = connection
        {
            let mut idle = pool
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !idle.draining && idle.idle.is_none() {
                idle.idle = Some(connection);
            }
        }
    }
}

struct Connection {
    stream: TcpStream,
    peer: SocketAddr,
    node: usize,
    client_id: [u8; 16],
    next_call: i32,
    #[cfg(feature = "kerberos")]
    sasl: Option<crate::sasl::SaslLayer>,
}

impl Connection {
    async fn write_rpc(&mut self, operation: &mut Operation, bytes: &[u8]) -> Result<()> {
        #[cfg(feature = "kerberos")]
        if let Some(layer) = &mut self.sasl {
            return crate::sasl::write_rpc(operation, &self.stream, layer, bytes).await;
        }
        operation.write_all(&self.stream, bytes).await
    }

    async fn read_rpc(&mut self, operation: &mut Operation) -> Result<Response> {
        #[cfg(feature = "kerberos")]
        if let Some(layer) = &mut self.sasl {
            return crate::sasl::read_rpc(
                operation,
                &self.stream,
                layer,
                &self.client_id,
                self.next_call,
            )
            .await;
        }
        read_response(operation, &self.stream, &self.client_id, self.next_call).await
    }
}

async fn connect(
    operation: &mut Operation,
    addresses: &[SocketAddr],
    loan: Option<&NameNodeLoan>,
    has_alternative: bool,
) -> Result<(TcpStream, SocketAddr)> {
    let mut last_failure = Failure::Connect;
    let remaining = operation.remaining_request_attempts();
    let reserve = u32::from(has_alternative && remaining > 1);
    for &address in addresses.iter().take((remaining - reserve) as usize) {
        let (address, try_alternative) = match loan {
            Some(loan) => loan.dial_target(addresses)?,
            None => (address, true),
        };
        match operation.connect(address).await {
            Ok(stream) => {
                if let Some(loan) = loan {
                    loan.set_route(DialRoute::Pinned(address));
                }
                return Ok((stream, address));
            }
            Err(error) if try_alternative && error.is_transport_failure() => last_failure = error,
            Err(error) => return Err(error),
        }
    }
    Err(last_failure)
}

fn simple_user(config: &HdfsConnectionConfigV2) -> Result<&str> {
    let HdfsAuthenticationV2::Simple { user_name } = config.authentication() else {
        return Err(Failure::UnsupportedConfiguration);
    };
    Ok(user_name)
}

#[cfg(feature = "kerberos")]
fn kerberos_identity(
    config: &HdfsConnectionConfigV2,
    node: usize,
) -> Result<(
    &prisena_hdfs_contract::Principal,
    &prisena_hdfs_contract::Principal,
)> {
    let HdfsAuthenticationV2::Kerberos {
        client_principal, ..
    } = config.authentication()
    else {
        return Err(Failure::UnsupportedConfiguration);
    };
    let service = config.name_nodes()[node]
        .service_principal()
        .ok_or(Failure::UnsupportedConfiguration)?;
    Ok((client_principal, service))
}

fn require_plaintext(config: &HdfsConnectionConfigV2) -> Result<()> {
    if config.minimum_protection() != MinimumProtectionV2::FollowCluster {
        return Err(Failure::ProtectionInsufficient);
    }
    Ok(())
}

fn encode_call(
    user: Option<&str>,
    client: &[u8; 16],
    call: i32,
    method: &str,
    request: &[u8],
) -> Result<Vec<u8>> {
    let mut outgoing = Vec::new();
    if let Some(user) = user {
        outgoing.extend_from_slice(SIMPLE_PREAMBLE);
        append_context(&mut outgoing, user, client)?;
    }

    let mut header = Builder::new();
    header.text(1, method)?;
    header.text(2, PROTOCOL)?;
    header.uint(3, 1)?;
    let mut call_frame = Vec::new();
    proto::append_delimited(&mut call_frame, &request_header(call, 0, client)?)?;
    proto::append_delimited(&mut call_frame, &header.finish())?;
    proto::append_delimited(&mut call_frame, request)?;

    append_frame(&mut outgoing, &call_frame)?;
    Ok(outgoing)
}

fn append_context(outgoing: &mut Vec<u8>, user: &str, client: &[u8; 16]) -> Result<()> {
    let mut identity = Builder::new();
    identity.text(1, user)?;
    let mut context = Builder::new();
    context.bytes(2, &identity.finish())?;
    context.text(3, PROTOCOL)?;
    let mut frame = Vec::new();
    proto::append_delimited(
        &mut frame,
        &request_header(CONNECTION_CONTEXT_ID, -1, client)?,
    )?;
    proto::append_delimited(&mut frame, &context.finish())?;
    append_frame(outgoing, &frame)
}

pub(crate) fn append_frame(outgoing: &mut Vec<u8>, frame: &[u8]) -> Result<()> {
    outgoing
        .try_reserve_exact(4 + frame.len())
        .map_err(|_| Failure::Allocation)?;
    outgoing.extend_from_slice(&(frame.len() as u32).to_be_bytes());
    outgoing.extend_from_slice(frame);
    Ok(())
}

pub(crate) fn request_header(call: i32, retry: i32, client: &[u8]) -> Result<Vec<u8>> {
    let mut header = Builder::new();
    header.uint(1, 2)?;
    header.uint(2, 0)?;
    header.sint32(3, call)?;
    header.bytes(4, client)?;
    header.sint32(5, retry)?;
    Ok(header.finish())
}

#[cfg(feature = "kerberos")]
type ResponseBuffer = zeroize::Zeroizing<Vec<u8>>;
#[cfg(not(feature = "kerberos"))]
type ResponseBuffer = Vec<u8>;

pub(crate) struct Response {
    frame: ResponseBuffer,
    body_start: usize,
}

impl Response {
    pub(crate) fn body(&self) -> &[u8] {
        &self.frame[self.body_start..]
    }
}

async fn read_response(
    operation: &mut Operation,
    stream: &TcpStream,
    client: &[u8; 16],
    call: i32,
) -> Result<Response> {
    let frame = read_frame(operation, stream, proto::MAX_LOGICAL).await?;
    parse_response(frame, 0, client, call)
}

pub(crate) async fn read_frame(
    operation: &mut Operation,
    stream: &TcpStream,
    maximum: usize,
) -> Result<ResponseBuffer> {
    let mut prefix = [0; 4];
    operation.read_exact(stream, &mut prefix).await?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0 {
        return Err(Failure::Protocol);
    }
    if length > maximum {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    operation.check_wire_bytes(length)?;
    let mut frame = ResponseBuffer::default();
    frame
        .try_reserve_exact(length)
        .map_err(|_| Failure::Allocation)?;
    frame.resize(length, 0);
    operation.read_exact(stream, &mut frame).await?;
    Ok(frame)
}

pub(crate) fn parse_response(
    frame: ResponseBuffer,
    mut position: usize,
    client: &[u8],
    call: i32,
) -> Result<Response> {
    let header = proto::delimited(&frame, &mut position)?;
    response_header(header, client, call, position == frame.len())?;
    let body = proto::delimited(&frame, &mut position)?;
    if position != frame.len() {
        return Err(Failure::Protocol);
    }
    let body_start = frame.len() - body.len();
    Ok(Response { frame, body_start })
}

fn response_header(raw: &[u8], client: &[u8], expected_call: i32, header_only: bool) -> Result<()> {
    let header = Message(raw);
    let mut budget = Budget::default();
    header.verify(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[], false, &mut budget)?;
    let call = header.need_uint(1)?;
    let status = header.need_uint(2)?;
    let detail = header.uint(6)?;
    // Hadoop semantic errors belong to the authenticated inner RPC reply.
    if expected_call == SASL_CALL_ID && status != 0 {
        return Err(Failure::Protocol);
    }
    if status > 2
        || header.bytes(10)?.is_some()
        || header.uint(3)?.is_some_and(|value| value > u32::MAX as u64)
        || header.uint(9)?.is_some_and(|value| value > i64::MAX as u64)
        || detail.is_some_and(|value| value > u32::MAX as u64)
    {
        return Err(Failure::Protocol);
    }
    let class = header
        .bytes(4)?
        .map(|bytes| proto::text(bytes, MAX_SERVER_TEXT, &mut budget))
        .transpose()?;
    let message = header
        .bytes(5)?
        .map(|bytes| proto::text(bytes, MAX_SERVER_TEXT, &mut budget))
        .transpose()?;
    let reply_client = header.bytes(7)?;
    let retry = header.uint(8)?;
    if call == AUTHORIZATION_FAILED_ID {
        if status != 2
            || detail != Some(15)
            || !header_only
            || reply_client.is_some_and(|id| !id.is_empty())
            || retry.is_some_and(|retry| retry != 1)
        {
            return Err(Failure::Protocol);
        }
        return Err(
            if class.is_some_and(|name| name.ends_with("AccessControlException"))
                && message
                    .is_some_and(|text| text.starts_with("SIMPLE authentication is not enabled."))
            {
                Failure::AuthenticationMethod
            } else {
                Failure::PermissionDenied
            },
        );
    }
    let expected_retry = u64::from(expected_call == SASL_CALL_ID);
    if call != u64::from(expected_call as u32)
        || reply_client.is_some_and(|id| id != client)
        || retry.is_some_and(|retry| retry != expected_retry)
    {
        return Err(Failure::Protocol);
    }
    if status == 0 {
        return if header_only || class.is_some() || message.is_some() || detail.is_some() {
            Err(Failure::Protocol)
        } else {
            Ok(())
        };
    }
    if !header_only {
        return Err(Failure::Protocol);
    }
    let class = class.unwrap_or_default();
    Err(
        if status == 1 && detail == Some(1) && class == STANDBY_EXCEPTION {
            Failure::Standby
        } else if class.ends_with("AccessControlException") {
            Failure::PermissionDenied
        } else if class.ends_with("FileNotFoundException") {
            Failure::NotFound
        } else if class.ends_with("UnresolvedPathException")
            || class.ends_with("UnresolvedLinkException")
        {
            Failure::UnsupportedSource(UnsupportedSource::Symlink)
        } else {
            Failure::Remote
        },
    )
}
