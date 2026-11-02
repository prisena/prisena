//! Bounded non-secret startup for the selected one-Job HDFS Reader role.
//!
//! This module owns bytes and correlation only. A decoded bootstrap grants no
//! network/source/credential authority. The native supervisor must freeze it
//! from original live owners, and the Reader must actually enter confinement
//! before constructing its Hello. No secret-bearing message is defined here.

use std::fmt::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use sha2::{Digest, Sha256};

/// Complete frame, including the four-byte length prefix.
pub const MAX_BOOTSTRAP_FRAME_BYTES: usize = 64 * 1024;
pub const MAX_ENDPOINTS: usize = 65;
/// Fixed private native lanes, never a renderer-selected descriptor number.
pub const READER_BOOTSTRAP_FD: i32 = 204;
pub const READER_PRIVATE_FD: i32 = 205;
pub const READER_RANGE_FD: i32 = 206;
pub const MAX_PROFILE_BYTES: usize = 16 * 1024;
pub const READER_PROTOCOL_VERSION: u16 = 1;
const MAGIC: &[u8; 8] = b"PRHDFSR1";
const BOOTSTRAP_KIND: u8 = 1;
const HELLO_KIND: u8 = 2;
const STOP_KIND: u8 = 3;
const STOPPED_KIND: u8 = 4;
const START_KIND: u8 = 5;
const HEADER_BYTES: usize = 8 + 1 + 1 + 2 + 16;
const CORRELATION_BYTES: usize = 12 * 32 + 8;
const BUDGET_BYTES: usize = 6 * 8 + 2 * 4 + 6 + 2;
const ENDPOINT_BYTES: usize = 1 + 1 + 2 + 2 + 16 + 32;
const FIXED_BODY_BYTES: usize = HEADER_BYTES + CORRELATION_BYTES + 2 * 8 + BUDGET_BYTES + 2;
pub const HELLO_FRAME_BYTES: usize = 4 + HEADER_BYTES + 3 * 32;
pub const STARTUP_STOP_FRAME_BYTES: usize = HELLO_FRAME_BYTES + 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Correlation,
    Deadline,
    Budget,
    Endpoint,
    Capacity,
}

/// Full startup correlation, frozen by the native Host from original owners.
///
/// The 32-byte opaque members are native identifiers or domain-separated
/// fingerprints of existing identifiers. They are not caller-selected authority,
/// witness equality, peer identity or an attestation. Connection Revision remains
/// the original positive registry revision. The native adapter must retain and
/// compare its original complete content witness separately from this fingerprint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Correlation {
    pub launch_nonce: [u8; 32],
    pub reader_epoch: [u8; 32],
    pub format_worker_epoch: [u8; 32],
    pub format_worker_readiness: [u8; 32],
    pub job: [u8; 32],
    pub connection: [u8; 32],
    pub binding: [u8; 32],
    pub source: [u8; 32],
    pub source_readiness: [u8; 32],
    pub witness_fingerprint: [u8; 32],
    pub credential_generation: [u8; 32],
    pub funding_partition: [u8; 32],
    pub connection_revision: u64,
}

impl Correlation {
    fn fields(&self) -> [&[u8; 32]; 12] {
        [
            &self.launch_nonce,
            &self.reader_epoch,
            &self.format_worker_epoch,
            &self.format_worker_readiness,
            &self.job,
            &self.connection,
            &self.binding,
            &self.source,
            &self.source_readiness,
            &self.witness_fingerprint,
            &self.credential_generation,
            &self.funding_partition,
        ]
    }

    fn validate(&self) -> Result<(), Error> {
        if self.connection_revision == 0
            || self
                .fields()
                .iter()
                .any(|field| field.iter().all(|byte| *byte == 0))
        {
            return Err(Error::Correlation);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Operation {
    Open = 1,
    Preview = 2,
    Query = 3,
    Detail = 4,
}

impl Operation {
    /// Existing selected maximum wall time, measured from the original start.
    pub fn wall_nanos(self) -> u64 {
        match self {
            Self::Open | Self::Preview => 60_000_000_000,
            Self::Query => 300_000_000_000,
            Self::Detail => 15_000_000_000,
        }
    }

    /// Existing cumulative NN-RPC/DN-segment class limits. Pure policy values;
    /// this does not assign a share or resolve Host KDC unit semantics.
    pub fn ceilings(self) -> (u32, u32, u64, u64) {
        match self {
            Self::Open => (8192, 12288, 512 * 1024 * 1024, 768 * 1024 * 1024),
            Self::Preview => (2048, 3072, 256 * 1024 * 1024, 384 * 1024 * 1024),
            Self::Query => (20000, 30000, 2 * 1024 * 1024 * 1024, 3 * 1024 * 1024 * 1024),
            Self::Detail => (64, 96, 4 * 1024 * 1024, 16 * 1024 * 1024),
        }
    }
}

/// A disjoint, already-reserved partition of original remaining funding.
///
/// These values are ceilings, never proof of an account payment or a fresh
/// allowance. Reader/Host/Worker allocation and spending must debit the same
/// concrete Host-controlled original partition; this wire value alone does not
/// implement cross-process accounting or release any payment after exit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    pub operation: Operation,
    pub live_bytes: u64,
    pub kerberos_bytes: u64,
    pub decoded_dn_bytes: u64,
    /// Combined received plus sent actual HDFS socket-stream bytes.
    pub socket_stream_bytes: u64,
    pub final_control_stream_bytes: u64,
    /// Independently paid IPC bytes, included in live ownership when retained.
    pub ipc_live_bytes: u64,
    pub logical_calls_and_segments: u32,
    pub physical_attempts: u32,
    pub namenode_channels: u8,
    pub datanode_attempts: u8,
    pub queued_operations: u8,
    pub owned_tasks: u8,
    pub final_control_calls: u8,
    pub final_control_attempts: u8,
}

impl Budget {
    /// Validate the existing selected class and count/byte ceilings only.
    /// This is not a payment, current authority or native admission.
    pub fn validate(&self) -> Result<(), Error> {
        let (calls, attempts, decoded, stream) = self.operation.ceilings();
        if self.live_bytes == 0
            || self.live_bytes > 128 * 1024 * 1024
            || self.kerberos_bytes == 0
            || self.kerberos_bytes > 16 * 1024 * 1024
            || self.kerberos_bytes > self.live_bytes
            || self.decoded_dn_bytes > decoded
            || self.socket_stream_bytes == 0
            || self.socket_stream_bytes > stream
            || self.final_control_stream_bytes == 0
            || self.final_control_stream_bytes > self.socket_stream_bytes
            || self.ipc_live_bytes == 0
            || self.ipc_live_bytes > self.live_bytes
            || self.logical_calls_and_segments == 0
            || self.logical_calls_and_segments > calls
            || self.physical_attempts == 0
            || self.physical_attempts > attempts
            || self.namenode_channels != 1
            || self.datanode_attempts > 2
            || self.queued_operations == 0
            || self.queued_operations > 8
            || self.owned_tasks == 0
            || self.owned_tasks > 16
            || self.final_control_calls == 0
            || u32::from(self.final_control_calls) > self.logical_calls_and_segments
            || self.final_control_attempts == 0
            || u32::from(self.final_control_attempts) > self.physical_attempts
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndpointRole {
    NameNode,
    DataNode,
}

/// Already frozen numeric GSS connect tuple and its original service binding.
///
/// `service_binding` is `service_binding_fingerprint` of the exact canonical
/// principal and endpoint association. It
/// contains no ticket/key. Supply must still compare the original complete
/// principal/configuration; fingerprints never replace member completeness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Endpoint {
    pub role: EndpointRole,
    /// Zero for NameNode; original configured mapping ordinal 0..63 for DN.
    pub ordinal: u8,
    pub address: SocketAddr,
    pub service_binding: [u8; 32],
}

/// Fixed non-secret service-association encoding used on both sides of supply.
/// The native caller passes its already-validated exact canonical service name;
/// the existing HDFS configuration owns name/realm semantics. This helper adds
/// byte/work bounds, not name/credential authority. Original DN ordinals remain
/// separately frozen, so several advertised mappings may share one service.
pub fn service_binding_fingerprint(
    role: EndpointRole,
    address: SocketAddr,
    canonical_principal: &str,
) -> Result<[u8; 32], Error> {
    if canonical_principal.is_empty()
        || canonical_principal.len() > 1024
        || canonical_principal.chars().any(char::is_control)
    {
        return Err(Error::Endpoint);
    }
    Endpoint {
        role,
        ordinal: 0,
        address,
        service_binding: [1; 32],
    }
    .validate()?;
    let mut hash = Sha256::new();
    hash.update(b"prisena-hdfs-reader-service-binding-v1\0");
    hash.update([match role {
        EndpointRole::NameNode => 1,
        EndpointRole::DataNode => 2,
    }]);
    match address.ip() {
        IpAddr::V4(ip) => {
            hash.update([4]);
            hash.update([0; 12]);
            hash.update(ip.octets());
        }
        IpAddr::V6(ip) => {
            hash.update([6]);
            hash.update(ip.octets());
        }
    }
    hash.update(address.port().to_be_bytes());
    hash.update((canonical_principal.len() as u16).to_be_bytes());
    hash.update(canonical_principal.as_bytes());
    Ok(hash.finalize().into())
}

impl Endpoint {
    fn validate(&self) -> Result<(), Error> {
        let valid_ip = match self.address {
            SocketAddr::V4(address) => {
                !address.ip().is_unspecified()
                    && !address.ip().is_multicast()
                    && !address.ip().is_broadcast()
            }
            SocketAddr::V6(address) => {
                address.scope_id() == 0
                    && address.flowinfo() == 0
                    && !address.ip().is_unspecified()
                    && !address.ip().is_multicast()
                    && !address.ip().is_unicast_link_local()
                    && address.ip().to_ipv4_mapped().is_none()
            }
        };
        if !valid_ip
            || self.address.port() == 0
            || self.service_binding.iter().all(|byte| *byte == 0)
            || match self.role {
                EndpointRole::NameNode => self.ordinal != 0,
                EndpointRole::DataNode => self.ordinal >= 64,
            }
        {
            return Err(Error::Endpoint);
        }
        Ok(())
    }
}

/// Input owns no storage. Encoding writes into an existing paid caller buffer.
pub struct BootstrapSpec<'a> {
    pub correlation: Correlation,
    /// Absolute CLOCK_MONOTONIC nanoseconds on this same host, never a reset TTL.
    pub operation_deadline_ns: u64,
    pub generation_deadline_ns: u64,
    pub budget: Budget,
    /// NN first, then DN mappings in strictly increasing original ordinal order.
    pub endpoints: &'a [Endpoint],
}

impl BootstrapSpec<'_> {
    pub fn encode<'a>(&self, output: &'a mut [u8]) -> Result<&'a [u8], Error> {
        self.correlation.validate()?;
        self.budget.validate()?;
        if self.operation_deadline_ns == 0 || self.generation_deadline_ns == 0 {
            return Err(Error::Deadline);
        }
        validate_endpoints(self.endpoints)?;
        let length = FIXED_BODY_BYTES + self.endpoints.len() * ENDPOINT_BYTES;
        let frame_length = length + 4;
        if frame_length > MAX_BOOTSTRAP_FRAME_BYTES || output.len() < frame_length {
            return Err(Error::Capacity);
        }
        let mut writer = Writer::new(&mut output[..frame_length]);
        writer.u32(length as u32)?;
        writer.header(BOOTSTRAP_KIND)?;
        for field in self.correlation.fields() {
            writer.bytes(field)?;
        }
        writer.u64(self.correlation.connection_revision)?;
        writer.u64(self.operation_deadline_ns)?;
        writer.u64(self.generation_deadline_ns)?;
        writer.budget(self.budget)?;
        writer.u16(self.endpoints.len() as u16)?;
        for endpoint in self.endpoints {
            writer.endpoint(*endpoint)?;
        }
        if writer.position != frame_length {
            return Err(Error::Frame);
        }
        Ok(&output[..frame_length])
    }
}

/// Fully parsed fixed-size state. It owns no raw frame or heap allocation.
pub struct Bootstrap {
    correlation: Correlation,
    operation_deadline_ns: u64,
    generation_deadline_ns: u64,
    budget: Budget,
    endpoints: [Endpoint; MAX_ENDPOINTS],
    endpoint_count: usize,
    digest: [u8; 32],
}

impl Bootstrap {
    /// Preflight the complete paid frame before profile construction. `now_ns`
    /// comes from the native same-host CLOCK_MONOTONIC clock. No DNS, auth, file
    /// lookup or other caller callback occurs here.
    pub fn decode(frame: &[u8], now_ns: u64) -> Result<Self, Error> {
        if frame.len() < 4 + FIXED_BODY_BYTES || frame.len() > MAX_BOOTSTRAP_FRAME_BYTES {
            return Err(Error::Frame);
        }
        let mut reader = Reader::new(frame);
        if reader.u32()? as usize != frame.len() - 4 {
            return Err(Error::Frame);
        }
        reader.header(BOOTSTRAP_KIND)?;
        let correlation = Correlation {
            launch_nonce: reader.array()?,
            reader_epoch: reader.array()?,
            format_worker_epoch: reader.array()?,
            format_worker_readiness: reader.array()?,
            job: reader.array()?,
            connection: reader.array()?,
            binding: reader.array()?,
            source: reader.array()?,
            source_readiness: reader.array()?,
            witness_fingerprint: reader.array()?,
            credential_generation: reader.array()?,
            funding_partition: reader.array()?,
            connection_revision: reader.u64()?,
        };
        correlation.validate()?;
        let operation_deadline_ns = reader.u64()?;
        let generation_deadline_ns = reader.u64()?;
        if now_ns == 0 || operation_deadline_ns <= now_ns || generation_deadline_ns <= now_ns {
            return Err(Error::Deadline);
        }
        let budget = reader.budget()?;
        budget.validate()?;
        if operation_deadline_ns - now_ns > budget.operation.wall_nanos() {
            return Err(Error::Deadline);
        }
        let endpoint_count = usize::from(reader.u16()?);
        if endpoint_count == 0
            || endpoint_count > MAX_ENDPOINTS
            || frame.len() != 4 + FIXED_BODY_BYTES + endpoint_count * ENDPOINT_BYTES
        {
            return Err(Error::Endpoint);
        }
        let mut endpoints = [Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: SocketAddr::from(([127, 0, 0, 1], 1)),
            service_binding: [1; 32],
        }; MAX_ENDPOINTS];
        for slot in &mut endpoints[..endpoint_count] {
            *slot = reader.endpoint()?;
        }
        if reader.position != frame.len() {
            return Err(Error::Frame);
        }
        validate_endpoints(&endpoints[..endpoint_count])?;
        Ok(Self {
            correlation,
            operation_deadline_ns,
            generation_deadline_ns,
            budget,
            endpoints,
            endpoint_count,
            digest: Sha256::digest(frame).into(),
        })
    }

    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
    pub fn operation_deadline_ns(&self) -> u64 {
        self.operation_deadline_ns
    }
    pub fn generation_deadline_ns(&self) -> u64 {
        self.generation_deadline_ns
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }

    pub fn endpoints(&self) -> impl ExactSizeIterator<Item = &Endpoint> {
        self.endpoints[..self.endpoint_count].iter()
    }

    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Render only validated numeric endpoints into caller-paid storage.
    ///
    /// The native role must still call sandbox_init and check actual success.
    /// This is not a no-KDC/DNS/auth-file guarantee: the exact macOS runtime and
    /// actual policy enforcement require real qualification. There is no base
    /// import, agent grant, system-network, mDNS, hosts file, extension, scratch,
    /// free-form rule or credential filename. The already-connected inherited
    /// private FDs must be qualified without a broad AF_UNIX/path grant.
    pub fn write_seatbelt_profile<'a>(&self, output: &'a mut [u8]) -> Result<&'a [u8], Error> {
        let mut writer = ProfileWriter::new(output);
        writer
            .write_str("(version 1)\n(deny default)\n")
            .map_err(|_| Error::Capacity)?;
        for (index, endpoint) in self.endpoints().enumerate() {
            if self
                .endpoints()
                .take(index)
                .any(|old| old.address == endpoint.address)
            {
                continue;
            }
            match endpoint.address.ip() {
                IpAddr::V4(address) => writeln!(
                    writer,
                    "(allow network-outbound (remote tcp \"{address}:{}\"))",
                    endpoint.address.port()
                ),
                IpAddr::V6(address) => writeln!(
                    writer,
                    "(allow network-outbound (remote tcp \"[{address}]:{}\"))",
                    endpoint.address.port()
                ),
            }
            .map_err(|_| Error::Capacity)?;
        }
        let length = writer.position;
        if length > MAX_PROFILE_BYTES {
            return Err(Error::Capacity);
        }
        Ok(&output[..length])
    }

    /// Call only after actual native confinement succeeds. This encoding has no
    /// OS-observation power; Host requires the private channel, exact frozen
    /// correlation and independently live original owners before secret supply.
    pub fn encode_confined_hello<'a>(&self, output: &'a mut [u8]) -> Result<&'a [u8], Error> {
        self.encode_control(HELLO_KIND, None, output)
    }

    /// The only control accepted by the startup-only role. The Host generates a
    /// fresh shutdown nonce after its exact Hello/liveness check. This supplies
    /// no secret or source operation and is never a read-completion receipt.
    pub fn encode_startup_stop<'a>(
        &self,
        shutdown_nonce: &[u8; 32],
        output: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        self.encode_control(STOP_KIND, Some(shutdown_nonce), output)
    }

    pub fn verify_startup_stop(&self, frame: &[u8]) -> Result<[u8; 32], Error> {
        self.decode_control(STOP_KIND, frame)?
            .ok_or(Error::Correlation)
    }

    /// Post-Hello private control command. Its fresh nonce must also match the
    /// explicit original predebit and source/credential supply on the other lane.
    /// Encoding this command is not payment or current native source authority.
    pub fn encode_start<'a>(
        &self,
        supply_nonce: &[u8; 32],
        output: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        self.encode_control(START_KIND, Some(supply_nonce), output)
    }

    pub fn verify_start(&self, frame: &[u8]) -> Result<[u8; 32], Error> {
        self.decode_control(START_KIND, frame)?
            .ok_or(Error::Correlation)
    }

    pub fn encode_startup_stopped<'a>(
        &self,
        shutdown_nonce: &[u8; 32],
        output: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        self.encode_control(STOPPED_KIND, Some(shutdown_nonce), output)
    }

    pub fn verify_startup_stopped(
        &self,
        shutdown_nonce: &[u8; 32],
        frame: &[u8],
    ) -> Result<(), Error> {
        if self.decode_control(STOPPED_KIND, frame)? == Some(*shutdown_nonce) {
            Ok(())
        } else {
            Err(Error::Correlation)
        }
    }

    fn encode_control<'a>(
        &self,
        kind: u8,
        shutdown_nonce: Option<&[u8; 32]>,
        output: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        let length = if shutdown_nonce.is_some() {
            STARTUP_STOP_FRAME_BYTES
        } else {
            HELLO_FRAME_BYTES
        };
        if output.len() < length {
            return Err(Error::Capacity);
        }
        if shutdown_nonce.is_some_and(|nonce| nonce.iter().all(|byte| *byte == 0)) {
            return Err(Error::Correlation);
        }
        let mut writer = Writer::new(&mut output[..length]);
        writer.u32((length - 4) as u32)?;
        writer.header(kind)?;
        writer.bytes(&self.correlation.launch_nonce)?;
        writer.bytes(&self.correlation.reader_epoch)?;
        writer.bytes(&self.digest)?;
        if let Some(nonce) = shutdown_nonce {
            writer.bytes(nonce)?;
        }
        Ok(&output[..length])
    }

    /// Compare this exact originally frozen bootstrap. The native supervisor
    /// separately checks current Job/Binding/Generation/readiness and actual
    /// process state; Hello alone is never a source-completion receipt.
    pub fn verify_confined_hello(&self, frame: &[u8]) -> Result<(), Error> {
        self.decode_control(HELLO_KIND, frame).map(|_| ())
    }

    fn decode_control(&self, kind: u8, frame: &[u8]) -> Result<Option<[u8; 32]>, Error> {
        let length = if kind == HELLO_KIND {
            HELLO_FRAME_BYTES
        } else {
            STARTUP_STOP_FRAME_BYTES
        };
        if frame.len() != length {
            return Err(Error::Frame);
        }
        let mut reader = Reader::new(frame);
        if reader.u32()? as usize != length - 4 {
            return Err(Error::Frame);
        }
        reader.header(kind)?;
        if reader.array::<32>()? != self.correlation.launch_nonce
            || reader.array::<32>()? != self.correlation.reader_epoch
            || reader.array::<32>()? != self.digest
        {
            return Err(Error::Correlation);
        }
        let nonce = if kind == HELLO_KIND {
            None
        } else {
            let nonce = reader.array::<32>()?;
            if nonce.iter().all(|byte| *byte == 0) {
                return Err(Error::Correlation);
            }
            Some(nonce)
        };
        if reader.position != frame.len() {
            return Err(Error::Frame);
        }
        Ok(nonce)
    }
}

fn validate_endpoints(endpoints: &[Endpoint]) -> Result<(), Error> {
    if endpoints.is_empty()
        || endpoints.len() > MAX_ENDPOINTS
        || endpoints[0].role != EndpointRole::NameNode
    {
        return Err(Error::Endpoint);
    }
    for (index, endpoint) in endpoints.iter().enumerate() {
        endpoint.validate()?;
        if index != 0
            && (endpoint.role != EndpointRole::DataNode
                || (index > 1 && endpoint.ordinal <= endpoints[index - 1].ordinal))
        {
            return Err(Error::Endpoint);
        }
        for earlier in &endpoints[..index] {
            if earlier.address == endpoint.address
                && (earlier.role != endpoint.role
                    || earlier.service_binding != endpoint.service_binding)
            {
                return Err(Error::Endpoint);
            }
        }
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let end = self.position.checked_add(length).ok_or(Error::Frame)?;
        let result = self.bytes.get(self.position..end).ok_or(Error::Frame)?;
        self.position = end;
        Ok(result)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Frame)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn header(&mut self, kind: u8) -> Result<(), Error> {
        if self.take(8)? != MAGIC
            || self.u8()? != kind
            || self.u8()? != 0
            || self.u16()? != READER_PROTOCOL_VERSION
        {
            return Err(Error::Version);
        }
        if self.take(16)? != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        Ok(())
    }
    fn budget(&mut self) -> Result<Budget, Error> {
        let live_bytes = self.u64()?;
        let kerberos_bytes = self.u64()?;
        let decoded_dn_bytes = self.u64()?;
        let socket_stream_bytes = self.u64()?;
        let final_control_stream_bytes = self.u64()?;
        let ipc_live_bytes = self.u64()?;
        let logical_calls_and_segments = self.u32()?;
        let physical_attempts = self.u32()?;
        let namenode_channels = self.u8()?;
        let datanode_attempts = self.u8()?;
        let queued_operations = self.u8()?;
        let owned_tasks = self.u8()?;
        let final_control_calls = self.u8()?;
        let final_control_attempts = self.u8()?;
        let operation = match self.u8()? {
            1 => Operation::Open,
            2 => Operation::Preview,
            3 => Operation::Query,
            4 => Operation::Detail,
            _ => return Err(Error::Budget),
        };
        if self.u8()? != 0 {
            return Err(Error::Budget);
        }
        Ok(Budget {
            operation,
            live_bytes,
            kerberos_bytes,
            decoded_dn_bytes,
            socket_stream_bytes,
            final_control_stream_bytes,
            ipc_live_bytes,
            logical_calls_and_segments,
            physical_attempts,
            namenode_channels,
            datanode_attempts,
            queued_operations,
            owned_tasks,
            final_control_calls,
            final_control_attempts,
        })
    }
    fn endpoint(&mut self) -> Result<Endpoint, Error> {
        let role = match self.u8()? {
            1 => EndpointRole::NameNode,
            2 => EndpointRole::DataNode,
            _ => return Err(Error::Endpoint),
        };
        let ordinal = self.u8()?;
        let family = self.u8()?;
        if self.u8()? != 0 {
            return Err(Error::Endpoint);
        }
        let port = self.u16()?;
        let address = self.array::<16>()?;
        let ip = match family {
            4 if address[..12] == [0; 12] => IpAddr::V4(Ipv4Addr::new(
                address[12],
                address[13],
                address[14],
                address[15],
            )),
            6 => IpAddr::V6(Ipv6Addr::from(address)),
            _ => return Err(Error::Endpoint),
        };
        Ok(Endpoint {
            role,
            ordinal,
            address: SocketAddr::new(ip, port),
            service_binding: self.array()?,
        })
    }
}

struct Writer<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl<'a> Writer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn bytes(&mut self, value: &[u8]) -> Result<(), Error> {
        let end = self
            .position
            .checked_add(value.len())
            .ok_or(Error::Capacity)?;
        self.bytes
            .get_mut(self.position..end)
            .ok_or(Error::Capacity)?
            .copy_from_slice(value);
        self.position = end;
        Ok(())
    }
    fn u8(&mut self, value: u8) -> Result<(), Error> {
        self.bytes(&[value])
    }
    fn u16(&mut self, value: u16) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn u32(&mut self, value: u32) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn u64(&mut self, value: u64) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn header(&mut self, kind: u8) -> Result<(), Error> {
        self.bytes(MAGIC)?;
        self.u8(kind)?;
        self.u8(0)?;
        self.u16(READER_PROTOCOL_VERSION)?;
        self.bytes(crate::BUILD_ID.as_bytes())
    }
    fn budget(&mut self, value: Budget) -> Result<(), Error> {
        for item in [
            value.live_bytes,
            value.kerberos_bytes,
            value.decoded_dn_bytes,
            value.socket_stream_bytes,
            value.final_control_stream_bytes,
            value.ipc_live_bytes,
        ] {
            self.u64(item)?;
        }
        self.u32(value.logical_calls_and_segments)?;
        self.u32(value.physical_attempts)?;
        for item in [
            value.namenode_channels,
            value.datanode_attempts,
            value.queued_operations,
            value.owned_tasks,
            value.final_control_calls,
            value.final_control_attempts,
            value.operation as u8,
            0,
        ] {
            self.u8(item)?;
        }
        Ok(())
    }
    fn endpoint(&mut self, value: Endpoint) -> Result<(), Error> {
        self.u8(match value.role {
            EndpointRole::NameNode => 1,
            EndpointRole::DataNode => 2,
        })?;
        self.u8(value.ordinal)?;
        self.u8(if value.address.is_ipv4() { 4 } else { 6 })?;
        self.u8(0)?;
        self.u16(value.address.port())?;
        match value.address.ip() {
            IpAddr::V4(address) => {
                self.bytes(&[0; 12])?;
                self.bytes(&address.octets())?;
            }
            IpAddr::V6(address) => self.bytes(&address.octets())?,
        }
        self.bytes(&value.service_binding)
    }
}

struct ProfileWriter<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl<'a> ProfileWriter<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, position: 0 }
    }
}
impl Write for ProfileWriter<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let end = self.position.checked_add(value.len()).ok_or(fmt::Error)?;
        if end > MAX_PROFILE_BYTES {
            return Err(fmt::Error);
        }
        self.bytes
            .get_mut(self.position..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(value.as_bytes());
        self.position = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn correlation() -> Correlation {
        Correlation {
            launch_nonce: [1; 32],
            reader_epoch: [2; 32],
            format_worker_epoch: [3; 32],
            format_worker_readiness: [4; 32],
            job: [5; 32],
            connection: [6; 32],
            binding: [7; 32],
            source: [8; 32],
            source_readiness: [9; 32],
            witness_fingerprint: [10; 32],
            credential_generation: [11; 32],
            funding_partition: [12; 32],
            connection_revision: 17,
        }
    }

    fn budget() -> Budget {
        Budget {
            operation: Operation::Query,
            live_bytes: 128 * 1024 * 1024,
            kerberos_bytes: 16 * 1024 * 1024,
            decoded_dn_bytes: 2 * 1024 * 1024 * 1024,
            socket_stream_bytes: 3 * 1024 * 1024 * 1024,
            final_control_stream_bytes: 16 * 1024 * 1024,
            ipc_live_bytes: 8 * 1024 * 1024,
            logical_calls_and_segments: 20000,
            physical_attempts: 30000,
            namenode_channels: 1,
            datanode_attempts: 2,
            queued_operations: 8,
            owned_tasks: 16,
            final_control_calls: 1,
            final_control_attempts: 1,
        }
    }

    fn endpoint(role: EndpointRole, ordinal: u8, port: u16) -> Endpoint {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        Endpoint {
            role,
            ordinal,
            address,
            service_binding: service_binding_fingerprint(role, address, "dn/localhost@EXAMPLE.COM")
                .unwrap(),
        }
    }

    fn spec(endpoints: &[Endpoint]) -> BootstrapSpec<'_> {
        BootstrapSpec {
            correlation: correlation(),
            operation_deadline_ns: 301_000_000_000,
            generation_deadline_ns: 601_000_000_000,
            budget: budget(),
            endpoints,
        }
    }

    #[test]
    fn nonsecret_bootstrap_round_trips_frozen_original_state() {
        let endpoints = [
            endpoint(EndpointRole::NameNode, 0, 8020),
            endpoint(EndpointRole::DataNode, 7, 19968),
        ];
        let spec = spec(&endpoints);
        let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let frame = spec.encode(&mut bytes).unwrap();
        assert_eq!(frame.len(), 614);
        let actual = Bootstrap::decode(frame, 1_000_000_000).unwrap();
        assert_eq!(actual.correlation(), &spec.correlation);
        assert_eq!(actual.budget(), spec.budget);
        assert_eq!(actual.operation_deadline_ns(), spec.operation_deadline_ns);
        assert_eq!(actual.generation_deadline_ns(), spec.generation_deadline_ns);
        assert!(actual.endpoints().copied().eq(endpoints));
        assert_eq!(actual.digest(), <[u8; 32]>::from(Sha256::digest(frame)));
    }

    #[test]
    fn complete_maximum_mapping_set_retains_every_original_ordinal() {
        let mut endpoints = [endpoint(EndpointRole::NameNode, 0, 8020); MAX_ENDPOINTS];
        for (ordinal, slot) in endpoints[1..].iter_mut().enumerate() {
            *slot = endpoint(
                EndpointRole::DataNode,
                ordinal as u8,
                20000 + ordinal as u16,
            );
        }
        let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let frame = spec(&endpoints).encode(&mut bytes).unwrap();
        assert_eq!(frame.len(), 4016);
        let actual = Bootstrap::decode(frame, 1_000_000_000).unwrap();
        assert!(actual.endpoints().copied().eq(endpoints));
        let mut profile = [0; MAX_PROFILE_BYTES];
        let profile =
            std::str::from_utf8(actual.write_seatbelt_profile(&mut profile).unwrap()).unwrap();
        assert_eq!(
            profile
                .matches("(allow network-outbound (remote tcp ")
                .count(),
            65
        );
        assert!(!profile.contains("import"));
        assert!(!profile.contains("mach-lookup"));
        assert!(!profile.contains("system-network"));
        assert!(!profile.contains("extension"));
    }

    #[test]
    fn hello_and_normal_stop_keep_exact_frozen_bootstrap() {
        let endpoints = [endpoint(EndpointRole::NameNode, 0, 8020)];
        let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let frame = spec(&endpoints).encode(&mut bytes).unwrap();
        let actual = Bootstrap::decode(frame, 1_000_000_000).unwrap();
        let mut handshake = [0; STARTUP_STOP_FRAME_BYTES];
        let hello = actual.encode_confined_hello(&mut handshake).unwrap();
        assert_eq!(hello.len(), 128);
        actual.verify_confined_hello(hello).unwrap();
        let stop = actual
            .encode_startup_stop(&[44; 32], &mut handshake)
            .unwrap();
        assert_eq!(actual.verify_startup_stop(stop).unwrap(), [44; 32]);
        let stopped = actual
            .encode_startup_stopped(&[44; 32], &mut handshake)
            .unwrap();
        actual.verify_startup_stopped(&[44; 32], stopped).unwrap();
    }

    #[test]
    fn shared_numeric_service_deduplicates_only_the_profile_rule() {
        let endpoints = [
            endpoint(EndpointRole::NameNode, 0, 8020),
            endpoint(EndpointRole::DataNode, 3, 19968),
            endpoint(EndpointRole::DataNode, 11, 19968),
        ];
        let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let frame = spec(&endpoints).encode(&mut bytes).unwrap();
        let actual = Bootstrap::decode(frame, 1_000_000_000).unwrap();
        assert_eq!(actual.endpoints().len(), 3);
        let mut profile = [0; MAX_PROFILE_BYTES];
        let profile =
            std::str::from_utf8(actual.write_seatbelt_profile(&mut profile).unwrap()).unwrap();
        assert_eq!(
            profile
                .matches("(allow network-outbound (remote tcp ")
                .count(),
            2
        );
    }
}
