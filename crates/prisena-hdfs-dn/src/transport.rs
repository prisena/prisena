use std::{borrow::Cow, net::SocketAddr};

use prisena_hdfs_contract::{DataNodeAddressModeV2, Endpoint, HdfsConnectionConfigV2};
use prisena_hdfs_nn::{DataNodeAddress, LocatedBlock, LocatedFile, Operation, ServerDefaults};
use tokio::net::TcpStream;

#[cfg(feature = "kerberos")]
use crate::{DataNodeProtection, sasl};
#[cfg(feature = "kerberos")]
use prisena_hdfs_contract::MinimumProtectionV2;

#[cfg(all(test, feature = "kerberos"))]
#[path = "stock_token_tests.rs"]
mod stock_token_tests;
#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;

use crate::{
    Block, BlockToken, Failure, LimitReason, MAX_PACKET_BODY_BYTES, MAX_PACKET_HEADER_BYTES,
    MAX_RANGE_BYTES, Result, Segment,
    packet::Packets,
    proto::{self, Builder},
};

/// Read exactly the requested range of a fully decoded stock HDFS file.
/// Every attempt consumes the original operation's allowance, including retry
/// traffic and checksum-aligned bytes outside the requested range.
pub async fn read_range(
    operation: &mut Operation,
    defaults: &ServerDefaults,
    file: &LocatedFile,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>> {
    read_range_on(
        operation,
        defaults,
        file,
        offset,
        length,
        ReadTransport::Plaintext,
    )
    .await
}

/// Read a range on a mutually authenticated stock Kerberos cluster's
/// DataNode using the block token issued by the original NameNode operation.
#[cfg(feature = "kerberos")]
pub async fn read_token_range(
    operation: &mut Operation,
    defaults: &ServerDefaults,
    file: &LocatedFile,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>> {
    read_range_on(
        operation,
        defaults,
        file,
        offset,
        length,
        ReadTransport::BlockToken,
    )
    .await
}

#[derive(Clone, Copy)]
enum ReadTransport {
    Plaintext,
    #[cfg(feature = "kerberos")]
    BlockToken,
}

async fn read_range_on(
    operation: &mut Operation,
    defaults: &ServerDefaults,
    file: &LocatedFile,
    offset: u64,
    length: usize,
    transport: ReadTransport,
) -> Result<Vec<u8>> {
    operation.checkpoint()?;
    let config = match transport {
        ReadTransport::Plaintext => file.plaintext_configuration(defaults, operation)?,
        #[cfg(feature = "kerberos")]
        ReadTransport::BlockToken => file.block_token_configuration(defaults, operation)?,
    };
    if !(1..=MAX_RANGE_BYTES).contains(&length) {
        return Err(Failure::InvalidRequest);
    }
    let end = offset
        .checked_add(length as u64)
        .filter(|end| *end <= file.entry().length)
        .ok_or(Failure::InvalidRequest)?;
    operation.check_source_bytes(length as u64)?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(length)
        .map_err(|_| Failure::Allocation)?;
    output.resize(length, 0);
    let mut position = offset;
    for block in file.blocks() {
        let block_end = block
            .offset
            .checked_add(block.length)
            .ok_or(Failure::Protocol)?;
        if block_end <= position {
            continue;
        }
        if block.offset > position {
            return Err(Failure::Protocol);
        }
        let segment_end = block_end.min(end);
        let segment = segment_for(block, position, segment_end);
        let target = &mut output[(position - offset) as usize..(segment_end - offset) as usize];
        read_segment(
            operation,
            config,
            block.replicas(),
            segment,
            target,
            transport,
        )
        .await?;
        position = segment_end;
        if position == end {
            operation.checkpoint()?;
            return Ok(output);
        }
    }
    Err(Failure::Protocol)
}

fn segment_for(block: &LocatedBlock, start: u64, end: u64) -> Segment<'_> {
    let token = block.token();
    Segment {
        block: Block {
            pool: &block.pool,
            id: block.id,
            generation: block.generation,
            length: block.length,
        },
        token: BlockToken {
            identifier: &token.identifier,
            password: &token.password,
            kind: &token.kind,
            service: &token.service,
        },
        offset: start - block.offset,
        length: end - start,
    }
}

async fn read_segment(
    operation: &mut Operation,
    config: &HdfsConnectionConfigV2,
    replicas: &[DataNodeAddress],
    segment: Segment<'_>,
    output: &mut [u8],
    transport: ReadTransport,
) -> Result<()> {
    operation.begin_logical_request()?;
    let request = read_request(segment)?;
    #[cfg(feature = "kerberos")]
    let request = zeroize::Zeroizing::new(request);
    let replicas = freeze_replicas(operation, config, replicas).await?;
    let mut last_failure = Failure::Connect;
    #[cfg(feature = "kerberos")]
    let mut established = None;
    for addresses in replicas {
        for address in addresses {
            operation.check_source_bytes(segment.length)?;
            operation.check_wire_bytes(request.len())?;
            let stream = match operation.connect(address).await {
                Ok(stream) => stream,
                Err(error) if error.is_transport_failure() => {
                    last_failure = error;
                    continue;
                }
                Err(error) => return Err(error),
            };

            let mut records = BlockStream {
                stream,
                operation,
                #[cfg(feature = "kerberos")]
                protection: None,
            };
            let result = async {
                match transport {
                    ReadTransport::Plaintext => {}
                    #[cfg(feature = "kerberos")]
                    ReadTransport::BlockToken => {
                        let (observed, layer) =
                            sasl::negotiate(&mut records, segment.token).await?;
                        records.operation.observe_data_node_protection(observed);
                        require_protection(config.minimum_protection(), established, observed)?;
                        established = Some(observed);
                        records.protection = layer;
                    }
                }
                records.write(&request).await?;
                read_packets(&mut records, segment, output).await
            }
            .await;
            match result {
                Ok(()) => return Ok(()),
                Err(error)
                    if error.is_transport_failure() || error == Failure::ReplicaUnavailable =>
                {
                    // The endpoint connected. Continue with the next replica,
                    // keeping this endpoint's other IPs for connect failures.
                    last_failure = error;
                    break;
                }
                Err(error) => return Err(error),
            }
        }
    }
    Err(last_failure)
}

async fn freeze_replicas(
    operation: &mut Operation,
    config: &HdfsConnectionConfigV2,
    replicas: &[DataNodeAddress],
) -> Result<Vec<Vec<SocketAddr>>> {
    let mut frozen: Vec<Vec<SocketAddr>> = Vec::new();
    for replica in replicas {
        let host = match config.data_node_address_mode() {
            DataNodeAddressModeV2::Ip => Cow::Owned(replica.ip.to_string()),
            DataNodeAddressModeV2::Hostname => Cow::Borrowed(replica.hostname.as_str()),
        };
        let reported = Endpoint::new(&host, replica.port).map_err(|_| Failure::Protocol)?;
        let connect = config
            .data_node_mappings()
            .iter()
            .find(|mapping| mapping.advertised_endpoint() == &reported)
            .map_or(&reported, |mapping| mapping.connect_endpoint());
        if config
            .data_node_allowlist()
            .is_some_and(|allowed| !allowed.contains(connect))
        {
            continue;
        }
        match operation.freeze_endpoint(connect).await {
            Ok(mut addresses) => {
                addresses.retain(|address| !frozen.iter().any(|replica| replica.contains(address)));
                if !addresses.is_empty() {
                    frozen.push(addresses);
                }
            }
            Err(Failure::Connect) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(frozen)
}

pub(crate) trait Records {
    async fn read(&mut self, bytes: &mut [u8]) -> Result<()>;
    async fn read_packet_body(&mut self, bytes: &mut [u8], checksum_bytes: usize) -> Result<()>;
    async fn write(&mut self, bytes: &[u8]) -> Result<()>;
    fn admit_wire(&self, bytes: usize) -> Result<()>;
    fn admit_source(&self, bytes: u64) -> Result<()>;
}

struct BlockStream<'a> {
    stream: TcpStream,
    operation: &'a mut Operation,
    #[cfg(feature = "kerberos")]
    protection: Option<sasl::RecordLayer>,
}

impl Records for BlockStream<'_> {
    async fn read(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.read_packet_body(bytes, bytes.len()).await
    }

    async fn read_packet_body(&mut self, bytes: &mut [u8], checksum_bytes: usize) -> Result<()> {
        #[cfg(feature = "kerberos")]
        if let Some(protection) = &mut self.protection {
            return protection
                .read_exact(self.operation, &self.stream, bytes, checksum_bytes)
                .await;
        }
        self.operation
            .read_frame(&self.stream, bytes, checksum_bytes)
            .await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        #[cfg(feature = "kerberos")]
        if let Some(protection) = &mut self.protection {
            return protection
                .write_all(self.operation, &self.stream, bytes)
                .await;
        }
        self.operation.write_all(&self.stream, bytes).await
    }

    fn admit_wire(&self, bytes: usize) -> Result<()> {
        #[cfg(feature = "kerberos")]
        let bytes = self
            .protection
            .as_ref()
            .map_or(bytes, |layer| layer.unbuffered(bytes));
        self.operation.check_wire_bytes(bytes)
    }

    fn admit_source(&self, bytes: u64) -> Result<()> {
        self.operation.check_source_bytes(bytes)
    }
}

#[cfg(feature = "kerberos")]
fn require_protection(
    minimum: MinimumProtectionV2,
    established: Option<DataNodeProtection>,
    observed: DataNodeProtection,
) -> Result<()> {
    let acceptable = match minimum {
        MinimumProtectionV2::FollowCluster => true,
        MinimumProtectionV2::IntegrityRequired => observed >= DataNodeProtection::Integrity,
        MinimumProtectionV2::PrivacyRequired => observed == DataNodeProtection::TripleDesPrivacy,
    };
    if acceptable && established.is_none_or(|earlier| observed >= earlier) {
        Ok(())
    } else {
        Err(Failure::ProtectionInsufficient)
    }
}

#[cfg(all(test, feature = "kerberos"))]
#[test]
fn a_replica_retry_cannot_lower_established_protection() {
    assert_eq!(
        require_protection(
            MinimumProtectionV2::FollowCluster,
            Some(DataNodeProtection::TripleDesPrivacy),
            DataNodeProtection::Integrity,
        ),
        Err(Failure::ProtectionInsufficient)
    );
    assert_eq!(
        require_protection(
            MinimumProtectionV2::FollowCluster,
            Some(DataNodeProtection::Integrity),
            DataNodeProtection::TripleDesPrivacy,
        ),
        Ok(())
    );
}

async fn read_packets(
    records: &mut impl Records,
    segment: Segment<'_>,
    output: &mut [u8],
) -> Result<()> {
    let response = read_message(records, proto::MAX_MESSAGE_BYTES).await?;
    let mut packets = Packets::response(&response, segment)?;
    let mut body = Vec::new();
    let mut written = 0;
    loop {
        let mut prefix = [0; 6];
        records.read(&mut prefix).await?;
        let body_length = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize;
        let header_length = u16::from_be_bytes([prefix[4], prefix[5]]) as usize;
        if header_length == 0 || body_length < 4 {
            return Err(Failure::Protocol);
        }
        if header_length > MAX_PACKET_HEADER_BYTES || body_length > MAX_PACKET_BODY_BYTES + 4 {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let mut header = [0; MAX_PACKET_HEADER_BYTES];
        records.read(&mut header[..header_length]).await?;
        let packet = packets.header(&header[..header_length], body_length, segment.block.length)?;
        if packet.last {
            if written != output.len() {
                return Err(Failure::Protocol);
            }
            let mut ack = Builder::new();
            ack.uint(1, 6)?; // CHECKSUM_OK
            return records.write(&proto::delimited(&ack.finish())?).await;
        }
        records.admit_source(packet.data_len as u64)?;
        let wire_length = packet.checksum_len + packet.data_len;
        records.admit_wire(wire_length)?;
        if body.len() < wire_length {
            body.try_reserve_exact(wire_length - body.len())
                .map_err(|_| Failure::Allocation)?;
            body.resize(wire_length, 0);
        }
        records
            .read_packet_body(&mut body[..wire_length], packet.checksum_len)
            .await?;
        let (checksum, bytes) = body[..wire_length].split_at(packet.checksum_len);
        for (expected, chunk) in checksum
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bytes.chunks(packets.stride))
        {
            if packets.checksum.compute(chunk).to_be_bytes() != *expected {
                return Err(Failure::Checksum);
            }
        }
        let start = packet.offset.max(segment.offset);
        let end = packet.end.min(segment.offset + segment.length);
        if start < end {
            let data = &bytes[(start - packet.offset) as usize..(end - packet.offset) as usize];
            output[written..written + data.len()].copy_from_slice(data);
            written += data.len();
        }
        packets.advance(&packet)?;
    }
}

pub(crate) async fn read_message(records: &mut impl Records, maximum: usize) -> Result<Vec<u8>> {
    let mut length = 0;
    for index in 0..3 {
        let mut encoded = [0];
        records.read(&mut encoded).await?;
        length |= usize::from(encoded[0] & 127) << (7 * index);
        if encoded[0] & 128 == 0 {
            if length == 0 || (index > 0 && encoded[0] == 0) {
                return Err(Failure::Protocol);
            }
            if length > maximum {
                return Err(Failure::Limit(LimitReason::ProtocolInput));
            }
            records.admit_wire(length)?;
            let mut message = Vec::new();
            message
                .try_reserve_exact(length)
                .map_err(|_| Failure::Allocation)?;
            message.resize(length, 0);
            records.read(&mut message).await?;
            return Ok(message);
        }
    }
    Err(Failure::Protocol)
}

fn read_request(segment: Segment<'_>) -> Result<Vec<u8>> {
    let mut extended = Builder::new();
    extended.bytes(1, segment.block.pool.as_bytes())?;
    extended.uint(2, segment.block.id)?;
    extended.uint(3, segment.block.generation)?;
    extended.uint(4, segment.block.length)?;
    let mut token = Builder::new();
    token.bytes(1, segment.token.identifier)?;
    token.bytes(2, segment.token.password)?;
    token.bytes(3, segment.token.kind.as_bytes())?;
    token.bytes(4, segment.token.service.as_bytes())?;
    let mut base = Builder::new();
    base.bytes(1, &extended.finish())?;
    base.bytes(2, &token.finish())?;
    let mut client = Builder::new();
    client.bytes(1, &base.finish())?;
    client.bytes(2, b"prisena")?;
    let mut operation = Builder::new();
    operation.bytes(1, &client.finish())?;
    operation.uint(2, segment.offset)?;
    operation.uint(3, segment.length)?;
    operation.uint(4, 1)?; // sendChecksums
    let message = proto::delimited(&operation.finish())?;
    let mut request = Vec::new();
    request
        .try_reserve_exact(3 + message.len())
        .map_err(|_| Failure::Allocation)?;
    request.extend_from_slice(&[0, 28, 81]);
    request.extend_from_slice(&message);
    Ok(request)
}
