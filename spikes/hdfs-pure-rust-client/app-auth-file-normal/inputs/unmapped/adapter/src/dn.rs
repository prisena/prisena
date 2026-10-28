//! Normal-only native DataNode READ_BLOCK over the controlled GSS listener.
//!
//! Every invocation owns a fresh connection and consumes it once. This finite
//! interoperability probe provides no application source authority, retry,
//! connection cache, credential erasure, or production Reader isolation.

use crate::auth::now;
use crate::error::{Error, Result};
use crate::host_io::Permit;
use crate::nn::Block;
use crate::wire::{self, Builder, Fields};
use krb5::Principal;
use krb5::checked::CheckedServiceCredential;
use mechanism::{ContextObservation, Mechanism};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const MAX_WIRE_BYTES: usize = 1024 * 1024;
const MAX_TOTAL_DATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_RECORDS: usize = 512;
const MAX_PACKETS: usize = 64;
const MAX_MESSAGE: usize = 65_536;
const MAX_PACKET_DATA: usize = 65_536;
const MAX_PACKET_HEADER: usize = 64;
const CHECKSUM_BYTES: usize = 512;
const SEALED_OVERHEAD: usize = 72;
const EXPECTED_FLAGS: u32 = 62;

/// Counts are committed only for a completely consumed, acknowledged operation
/// whose fresh socket reached actual EOF. Data bytes include checksum-aligned
/// prefix/suffix bytes, whereas the returned Vec contains only the request.
pub struct Stats {
    pub ops: usize,
    pub packets: usize,
    pub data_bytes: usize,
    pub crc_chunks: usize,
    pub privacy_records: usize,
    pub eof: usize,
    pub message_key_enctype: i32,
    pub expected_key_bytes: usize,
    pub requested_flags: u32,
}

impl Stats {
    pub fn new() -> Self {
        Self {
            ops: 0,
            packets: 0,
            data_bytes: 0,
            crc_chunks: 0,
            privacy_records: 0,
            eof: 0,
            message_key_enctype: 0,
            expected_key_bytes: 0,
            requested_flags: 0,
        }
    }

    fn append(&mut self, next: &Self) -> Result<()> {
        if next.ops != 1
            || next.eof != 1
            || next.message_key_enctype != 20
            || next.expected_key_bytes != 32
            || next.requested_flags != EXPECTED_FLAGS
            || (self.ops != 0
                && (self.message_key_enctype != next.message_key_enctype
                    || self.expected_key_bytes != next.expected_key_bytes
                    || self.requested_flags != next.requested_flags))
        {
            return Err(Error("dn-stats-context"));
        }
        let add =
            |left: usize, right: usize| left.checked_add(right).ok_or(Error("dn-stats-overflow"));
        let combined = Self {
            ops: add(self.ops, next.ops)?,
            packets: add(self.packets, next.packets)?,
            data_bytes: add(self.data_bytes, next.data_bytes)?,
            crc_chunks: add(self.crc_chunks, next.crc_chunks)?,
            privacy_records: add(self.privacy_records, next.privacy_records)?,
            eof: add(self.eof, next.eof)?,
            message_key_enctype: next.message_key_enctype,
            expected_key_bytes: next.expected_key_bytes,
            requested_flags: next.requested_flags,
        };
        if combined.data_bytes > MAX_TOTAL_DATA_BYTES {
            return Err(Error("dn-total-data-bound"));
        }
        *self = combined;
        Ok(())
    }
}

impl Default for Stats {
    fn default() -> Self {
        Self::new()
    }
}

fn principal_matches(principal: &Principal, components: &[&str]) -> bool {
    principal.realm == crate::auth::REALM
        && principal.components.len() == components.len()
        && principal
            .components
            .iter()
            .zip(components)
            .all(|(actual, expected)| actual.as_str() == *expected)
}

/// offset is relative to this block, not to the containing file.
pub fn read(
    block: &Block<'_>,
    offset: u64,
    length: u64,
    credential: &CheckedServiceCredential,
    stats: &mut Stats,
    payment: Permit,
) -> Result<Vec<u8>> {
    let end = offset.checked_add(length).ok_or(Error("dn-range"))?;
    if block.dn_ip != "127.0.0.1"
        || block.dn_port != 19966
        || length == 0
        || block.length == 0
        || block.length > MAX_TOTAL_DATA_BYTES as u64
        || end > block.length
        || length > MAX_TOTAL_DATA_BYTES as u64
        || block.pool.is_empty()
        || block.pool.len() > 255
        || block.token.identifier.is_empty()
        || block.token.identifier.len() > 16_384
        || block.token.password.is_empty()
        || block.token.password.len() > 16_384
        || block.token.kind != "HDFS_BLOCK_TOKEN"
        || block.token.service.len() > 1024
    {
        return Err(Error("dn-source-or-range"));
    }
    if !principal_matches(credential.client(), &["coexist"])
        || !principal_matches(credential.service(), &["dn", "localhost"])
    {
        return Err(Error("dn-credential-identity"));
    }
    let mut connection = Connection::connect(credential, payment)?;
    let result = connection.read_block(block, offset, length, stats.data_bytes);
    match result {
        Ok(bytes) => {
            stats.append(&connection.stats)?;
            connection.complete = true;
            Ok(bytes)
        }
        Err(error) => {
            connection.poison();
            Err(error)
        }
    }
}

struct Connection {
    stream: TcpStream,
    mechanism: Mechanism,
    deadline: Instant,
    wire_bytes: usize,
    protected_records: usize,
    pending: Vec<u8>,
    pending_position: usize,
    stats: Stats,
    failed: bool,
    complete: bool,
    // Last field: release only after the context and retained buffers.
    _payment: Permit,
}

impl Connection {
    fn connect(credential: &CheckedServiceCredential, payment: Permit) -> Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let (mut mechanism, initial) = Mechanism::start_pre_authorized(credential, now()?)
            .map_err(|_| Error("dn-gss-start"))?;
        // The only mapping admitted by this prototype is stock 19966 -> GSS
        // 19968 on the exact loopback DataNode advertised by the NameNode.
        let address = SocketAddr::from(([127, 0, 0, 1], 19968));
        let stream = match TcpStream::connect_timeout(&address, Duration::from_secs(3)) {
            Ok(stream) => stream,
            Err(_) => {
                mechanism.transport_failed();
                return Err(Error("dn-connect"));
            }
        };
        let mut connection = Self {
            stream,
            mechanism,
            deadline,
            wire_bytes: 0,
            protected_records: 0,
            pending: Vec::new(),
            pending_position: 0,
            stats: Stats::new(),
            failed: false,
            complete: false,
            _payment: payment,
        };
        let result = (|| {
            if connection
                .stream
                .peer_addr()
                .map_err(|_| Error("dn-peer"))?
                != address
            {
                return Err(Error("dn-peer"));
            }
            connection
                .stream
                .set_nodelay(true)
                .map_err(|_| Error("dn-socket-option"))?;
            connection.handshake(initial.as_bytes())
        })();
        // On handshake failure, retire this local token before Self/payment.
        drop(initial);
        if result.is_err() {
            connection.poison();
        }
        result?;
        Ok(connection)
    }

    fn poison(&mut self) {
        self.failed = true;
        self.mechanism.transport_failed();
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn check_deadline(&self) -> Result<()> {
        if self.failed || self.complete {
            return Err(Error("dn-terminal"));
        }
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or(Error("dn-deadline"))?;
        let timeout = remaining.min(Duration::from_secs(10));
        self.stream
            .set_read_timeout(Some(timeout))
            .map_err(|_| Error("dn-read-timeout"))?;
        self.stream
            .set_write_timeout(Some(timeout))
            .map_err(|_| Error("dn-write-timeout"))?;
        Ok(())
    }

    fn admit_wire(&self, count: usize) -> Result<()> {
        self.check_deadline()?;
        if self
            .wire_bytes
            .checked_add(count)
            .filter(|total| *total <= MAX_WIRE_BYTES)
            .is_none()
        {
            return Err(Error("dn-wire-bound"));
        }
        Ok(())
    }

    fn write_raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.admit_wire(bytes.len())?;
        let mut position = 0;
        while position < bytes.len() {
            self.check_deadline()?;
            match self.stream.write(&bytes[position..]) {
                Ok(0) => return Err(Error("dn-write-zero")),
                Ok(count) => {
                    position += count;
                    self.wire_bytes += count;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error("dn-write")),
            }
        }
        Ok(())
    }

    fn read_raw(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.admit_wire(bytes.len())?;
        let mut position = 0;
        while position < bytes.len() {
            self.check_deadline()?;
            match self.stream.read(&mut bytes[position..]) {
                Ok(0) => return Err(Error("dn-read-eof")),
                Ok(count) => {
                    position += count;
                    self.wire_bytes += count;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error("dn-read")),
            }
        }
        Ok(())
    }

    fn read_length(&mut self, protected: bool) -> Result<usize> {
        let mut length = 0usize;
        for index in 0..3 {
            let mut byte = [0u8; 1];
            if protected {
                self.read_plain(&mut byte)?;
            } else {
                self.read_raw(&mut byte)?;
            }
            length |= usize::from(byte[0] & 0x7f) << (index * 7);
            if byte[0] & 0x80 == 0 {
                if (index != 0 && byte[0] == 0) || length > MAX_MESSAGE {
                    return Err(Error("dn-delimited-length"));
                }
                return Ok(length);
            }
        }
        Err(Error("dn-delimited-length"))
    }

    fn receive_delimited(&mut self, protected: bool) -> Result<Vec<u8>> {
        let length = self.read_length(protected)?;
        if length == 0 {
            return Err(Error("dn-delimited-empty"));
        }
        let mut bytes = vec![0u8; length];
        if protected {
            self.read_plain(&mut bytes)?;
        } else {
            self.read_raw(&mut bytes)?;
        }
        Ok(bytes)
    }

    fn send_handshake(&mut self, payload: &[u8]) -> Result<()> {
        let mut message = Builder::new();
        message.uint(1, 0)?;
        message.bytes(2, payload)?;
        let bytes = message.finish();
        self.write_raw(&wire::varint(bytes.len() as u64))?;
        self.write_raw(&bytes)
    }

    fn receive_handshake(&mut self) -> Result<Vec<u8>> {
        let bytes = self.receive_delimited(false)?;
        let message = Fields::parse(&bytes)?;
        // Refuse message, cipher negotiation, handshake secret and token-error
        // fields, even when the outer status says SUCCESS.
        message.only(&[1, 2]).map_err(|_| Error("dn-field-set-1"))?;
        if message.uint(1)? != Some(0) {
            return Err(Error("dn-sasl-status"));
        }
        Ok(message.bytes(2)?.ok_or(Error("dn-sasl-payload"))?.to_vec())
    }

    fn handshake(&mut self, initial: &[u8]) -> Result<()> {
        self.write_raw(&0xdead_beefu32.to_be_bytes())?;
        self.send_handshake(initial)?;
        let reply = self.receive_handshake()?;
        let empty = self
            .mechanism
            .receive_ap_rep(&reply, now()?)
            .map_err(|_| Error("dn-gss-reply"))?;
        self.send_handshake(empty.as_bytes())?;
        let offer = self.receive_handshake()?;
        let selection = self
            .mechanism
            .receive_layer_offer(&offer, now()?)
            .map_err(|_| Error("dn-gss-offer"))?;
        self.send_handshake(selection.as_bytes())?;
        let terminal = self.receive_handshake()?;
        if !terminal.is_empty() {
            return Err(Error("dn-sasl-terminal-payload"));
        }
        self.mechanism
            .confirm_server_success(now()?)
            .map_err(|_| Error("dn-gss-success"))?;
        let observation = self
            .mechanism
            .context_observation()
            .ok_or(Error("dn-gss-observation"))?;
        self.admit_context(observation)
    }

    fn admit_context(&mut self, observation: ContextObservation) -> Result<()> {
        if observation.message_key_enctype != 20
            || observation.expected_encryption_key_bytes != 32
            || observation.requested_flags != EXPECTED_FLAGS
        {
            return Err(Error("dn-gss-context-policy"));
        }
        self.stats.message_key_enctype = observation.message_key_enctype;
        self.stats.expected_key_bytes = observation.expected_encryption_key_bytes;
        self.stats.requested_flags = observation.requested_flags;
        Ok(())
    }

    fn record_slot(&mut self) -> Result<()> {
        self.check_deadline()?;
        if self.protected_records >= MAX_RECORDS {
            return Err(Error("dn-record-bound"));
        }
        self.protected_records += 1;
        Ok(())
    }

    fn send_plain(&mut self, bytes: &[u8]) -> Result<()> {
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Error("dn-gss-limits"))?
            .effective_send_plaintext_max;
        if maximum == 0 || maximum > mechanism::MAX_PLAINTEXT_BYTES {
            return Err(Error("dn-gss-send-limit"));
        }
        for plaintext in bytes.chunks(maximum) {
            self.record_slot()?;
            let token = self
                .mechanism
                .seal_application(plaintext, now()?)
                .map_err(|_| Error("dn-gss-seal"))?;
            let length =
                u32::try_from(token.as_bytes().len()).map_err(|_| Error("dn-record-length"))?;
            self.write_raw(&length.to_be_bytes())?;
            self.write_raw(token.as_bytes())?;
            self.stats.privacy_records += 1;
        }
        Ok(())
    }

    fn refill_plain(&mut self) -> Result<()> {
        if self.pending_position != self.pending.len() {
            return Err(Error("dn-pending-state"));
        }
        self.pending.clear();
        self.pending_position = 0;
        self.record_slot()?;
        let mut prefix = [0u8; 4];
        self.read_raw(&mut prefix)?;
        let length = u32::from_be_bytes(prefix) as usize;
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Error("dn-gss-limits"))?
            .local_advertised_receive_token_max;
        if length < SEALED_OVERHEAD
            || length > maximum
            || length > mechanism::MAX_PROTECTED_TOKEN_BYTES
        {
            return Err(Error("dn-record-length"));
        }
        self.admit_wire(length)?;
        let mut token = vec![0u8; length];
        self.read_raw(&mut token)?;
        let plaintext = self
            .mechanism
            .open_application(&token, now()?)
            .map_err(|_| Error("dn-gss-open"))?;
        if plaintext.as_bytes().is_empty()
            || plaintext.as_bytes().len() > mechanism::MAX_PLAINTEXT_BYTES
        {
            return Err(Error("dn-plaintext-bound"));
        }
        self.pending.extend_from_slice(plaintext.as_bytes());
        self.stats.privacy_records += 1;
        Ok(())
    }

    fn read_plain(&mut self, output: &mut [u8]) -> Result<()> {
        let mut position = 0;
        while position < output.len() {
            if self.pending_position == self.pending.len() {
                self.refill_plain()?;
            }
            let count = (output.len() - position).min(self.pending.len() - self.pending_position);
            output[position..position + count].copy_from_slice(
                &self.pending[self.pending_position..self.pending_position + count],
            );
            self.pending_position += count;
            position += count;
        }
        Ok(())
    }

    fn read_block(
        &mut self,
        block: &Block<'_>,
        offset: u64,
        length: u64,
        previous_data: usize,
    ) -> Result<Vec<u8>> {
        let request = read_request(block, offset, length)?;
        self.send_plain(&request)?;
        let response = self.receive_delimited(true)?;
        let response = Fields::parse(&response)?;
        response
            .only(&[1, 4])
            .map_err(|_| Error("dn-field-set-2"))?;
        if response.uint(1)? != Some(0) {
            return Err(Error("dn-read-status"));
        }
        let checksum_info =
            Fields::parse(response.bytes(4)?.ok_or(Error("dn-read-checksum-info"))?)?;
        checksum_info
            .only(&[1, 2])
            .map_err(|_| Error("dn-field-set-3"))?;
        let checksum = Fields::parse(checksum_info.bytes(1)?.ok_or(Error("dn-read-checksum"))?)?;
        checksum
            .only(&[1, 2])
            .map_err(|_| Error("dn-field-set-4"))?;
        if checksum.uint(1)? != Some(2) || checksum.uint(2)? != Some(CHECKSUM_BYTES as u64) {
            return Err(Error("dn-checksum-policy"));
        }
        let chunk_offset = checksum_info.uint(2)?.ok_or(Error("dn-checksum-offset"))?;
        let expected_start = offset / CHECKSUM_BYTES as u64 * CHECKSUM_BYTES as u64;
        if chunk_offset != expected_start {
            return Err(Error("dn-checksum-offset"));
        }
        let requested_end = offset.checked_add(length).ok_or(Error("dn-range"))?;
        let expected_end = requested_end
            .checked_add(CHECKSUM_BYTES as u64 - 1)
            .ok_or(Error("dn-range"))?
            / CHECKSUM_BYTES as u64
            * CHECKSUM_BYTES as u64;
        let expected_end = expected_end.min(block.length);
        let output_length = usize::try_from(length).map_err(|_| Error("dn-range"))?;
        let mut output = Vec::with_capacity(output_length);
        let mut next_offset = chunk_offset;
        let mut next_sequence = 0u64;
        loop {
            if self.stats.packets >= MAX_PACKETS {
                return Err(Error("dn-packet-bound"));
            }
            let mut packet_prefix = [0u8; 6];
            self.read_plain(&mut packet_prefix)?;
            let packet_length = u32::from_be_bytes(
                packet_prefix[..4]
                    .try_into()
                    .map_err(|_| Error("dn-packet-prefix"))?,
            ) as usize;
            let header_length = u16::from_be_bytes(
                packet_prefix[4..]
                    .try_into()
                    .map_err(|_| Error("dn-packet-prefix"))?,
            ) as usize;
            if header_length == 0 || header_length > MAX_PACKET_HEADER {
                return Err(Error("dn-packet-header-bound"));
            }
            let mut header_bytes = vec![0u8; header_length];
            self.read_plain(&mut header_bytes)?;
            let header = Fields::parse(&header_bytes)?;
            header
                .only(&[1, 2, 3, 4, 5])
                .map_err(|_| Error("dn-field-set-5"))?;
            let packet_offset = header.fixed64(1)?.ok_or(Error("dn-packet-offset"))?;
            let sequence = header.fixed64(2)?.ok_or(Error("dn-packet-sequence"))?;
            let last = match header.uint(3)? {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(Error("dn-packet-last")),
            };
            let data_length = header.fixed32(4)?.ok_or(Error("dn-packet-data-length"))? as usize;
            if packet_offset != next_offset
                || sequence != next_sequence
                || data_length > MAX_PACKET_DATA
                || header.uint(5)?.unwrap_or(0) != 0
                || (last && data_length != 0)
                || (!last && data_length == 0)
                || (data_length != 0 && packet_offset % CHECKSUM_BYTES as u64 != 0)
            {
                return Err(Error("dn-packet-shape"));
            }
            let packet_end = packet_offset
                .checked_add(data_length as u64)
                .ok_or(Error("dn-packet-range"))?;
            if packet_end > expected_end || packet_end > block.length {
                return Err(Error("dn-packet-range"));
            }
            let chunks = data_length.div_ceil(CHECKSUM_BYTES);
            let checksum_length = chunks.checked_mul(4).ok_or(Error("dn-packet-length"))?;
            let expected_packet_length = 4usize
                .checked_add(checksum_length)
                .and_then(|count| count.checked_add(data_length))
                .ok_or(Error("dn-packet-length"))?;
            if packet_length != expected_packet_length {
                return Err(Error("dn-packet-length"));
            }
            let next_data_bytes = self
                .stats
                .data_bytes
                .checked_add(data_length)
                .ok_or(Error("dn-total-data-bound"))?;
            if previous_data
                .checked_add(next_data_bytes)
                .filter(|total| *total <= MAX_TOTAL_DATA_BYTES)
                .is_none()
            {
                return Err(Error("dn-total-data-bound"));
            }
            let mut checksums = vec![0u8; checksum_length];
            let mut data = vec![0u8; data_length];
            self.read_plain(&mut checksums)?;
            self.read_plain(&mut data)?;
            for (index, chunk) in data.chunks(CHECKSUM_BYTES).enumerate() {
                let start = index * 4;
                let expected = u32::from_be_bytes(
                    checksums[start..start + 4]
                        .try_into()
                        .map_err(|_| Error("dn-crc-shape"))?,
                );
                if crc32c(chunk) != expected {
                    return Err(Error("dn-crc-mismatch"));
                }
                self.stats.crc_chunks += 1;
            }
            self.stats.data_bytes = next_data_bytes;
            self.stats.packets += 1;
            let copy_start = packet_offset.max(offset);
            let copy_end = packet_end.min(requested_end);
            if copy_start < copy_end {
                let from = usize::try_from(copy_start - packet_offset)
                    .map_err(|_| Error("dn-copy-range"))?;
                let to = usize::try_from(copy_end - packet_offset)
                    .map_err(|_| Error("dn-copy-range"))?;
                let projected = output
                    .len()
                    .checked_add(to - from)
                    .ok_or(Error("dn-copy-bound"))?;
                if projected > output_length {
                    return Err(Error("dn-copy-bound"));
                }
                output.extend_from_slice(&data[from..to]);
            }
            next_offset = packet_end;
            next_sequence = next_sequence
                .checked_add(1)
                .ok_or(Error("dn-packet-sequence"))?;
            if last {
                if next_offset != expected_end || output.len() != output_length {
                    return Err(Error("dn-read-short"));
                }
                break;
            }
        }

        let mut status = Builder::new();
        status.uint(1, 6)?;
        let status = status.finish();
        let mut acknowledgement = wire::varint(status.len() as u64);
        acknowledgement.extend_from_slice(&status);
        self.send_plain(&acknowledgement)?;
        if self.pending_position != self.pending.len() {
            return Err(Error("dn-trailing-plaintext"));
        }
        self.check_deadline()?;
        self.stream
            .shutdown(Shutdown::Write)
            .map_err(|_| Error("dn-shutdown-write"))?;
        self.admit_wire(1)?;
        let mut trailing = [0u8; 1];
        loop {
            self.check_deadline()?;
            match self.stream.read(&mut trailing) {
                Ok(0) => {
                    self.stats.eof += 1;
                    break;
                }
                Ok(count) => {
                    self.wire_bytes += count;
                    return Err(Error("dn-trailing-wire"));
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error("dn-final-eof-read")),
            }
        }
        self.stats.ops += 1;
        Ok(output)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if !self.complete {
            self.mechanism.transport_failed();
        }
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

fn read_request(block: &Block<'_>, offset: u64, length: u64) -> Result<Vec<u8>> {
    let mut extended = Builder::new();
    extended.text(1, block.pool)?;
    extended.uint(2, block.id)?;
    extended.uint(3, block.generation)?;
    extended.uint(4, block.length)?;
    let mut token = Builder::new();
    token.bytes(1, block.token.identifier)?;
    token.bytes(2, block.token.password)?;
    token.text(3, block.token.kind)?;
    token.text(4, block.token.service)?;
    let mut base = Builder::new();
    base.bytes(1, &extended.finish())?;
    base.bytes(2, &token.finish())?;
    let mut client = Builder::new();
    client.bytes(1, &base.finish())?;
    client.text(2, "prisena-pure-rust-normal")?;
    let mut operation = Builder::new();
    operation.bytes(1, &client.finish())?;
    operation.uint(2, offset)?;
    operation.uint(3, length)?;
    operation.uint(4, 1)?;
    let operation = operation.finish();
    let mut request = vec![0, 28, 81];
    request.extend_from_slice(&wire::varint(operation.len() as u64));
    request.extend_from_slice(&operation);
    if request.len() > MAX_MESSAGE {
        return Err(Error("dn-read-request-bound"));
    }
    Ok(request)
}

fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x82f6_3b78 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}
