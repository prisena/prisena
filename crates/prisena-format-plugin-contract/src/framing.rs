use std::io::{self, Read, Write};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::OperationProtocolPolicyV1;

const MAGIC: [u8; 4] = *b"PFO1";
const VERSION: u16 = 1;

pub const OPERATION_FRAME_HEADER_BYTES: usize = 40;
pub const OPERATION_FRAME_FINAL: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationFrameContractV1 {
    pub magic_ascii: String,
    pub version: u16,
    pub header_bytes: u16,
    pub byte_order: String,
    pub header_fields: Vec<String>,
    pub final_flag: u32,
}

pub fn operation_frame_contract_v1() -> OperationFrameContractV1 {
    OperationFrameContractV1 {
        magic_ascii: String::from_utf8(MAGIC.to_vec()).expect("frame magic is ASCII"),
        version: VERSION,
        header_bytes: OPERATION_FRAME_HEADER_BYTES as u16,
        byte_order: "big-endian".into(),
        header_fields: [
            "magic:0..4",
            "version:4..6",
            "lane:6",
            "kind:7",
            "connection-epoch:8..16",
            "operation-id:16..24",
            "correlation-id:24..32",
            "flags:32..36",
            "payload-bytes:36..40",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        final_flag: OPERATION_FRAME_FINAL,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum OperationFrameLaneV1 {
    Control = 1,
    Data = 2,
}

impl TryFrom<u8> for OperationFrameLaneV1 {
    type Error = io::Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Control),
            2 => Ok(Self::Data),
            _ => Err(invalid("unknown operation frame lane")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum OperationFrameKindV1 {
    ControlJson = 1,
    RequestChunk = 2,
    ResultChunk = 3,
    PortRequestChunk = 4,
    PortResponseChunk = 5,
}

impl OperationFrameKindV1 {
    pub const fn lane(self) -> OperationFrameLaneV1 {
        match self {
            Self::ControlJson => OperationFrameLaneV1::Control,
            Self::RequestChunk
            | Self::ResultChunk
            | Self::PortRequestChunk
            | Self::PortResponseChunk => OperationFrameLaneV1::Data,
        }
    }
}

impl TryFrom<u8> for OperationFrameKindV1 {
    type Error = io::Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::ControlJson),
            2 => Ok(Self::RequestChunk),
            3 => Ok(Self::ResultChunk),
            4 => Ok(Self::PortRequestChunk),
            5 => Ok(Self::PortResponseChunk),
            _ => Err(invalid("unknown operation frame kind")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationFrameHeaderV1 {
    pub lane: OperationFrameLaneV1,
    pub kind: OperationFrameKindV1,
    pub connection_epoch: u64,
    pub operation_id: u64,
    pub correlation_id: u64,
    pub flags: u32,
    pub payload_bytes: u32,
}

impl OperationFrameHeaderV1 {
    pub fn control(connection_epoch: u64, operation_id: u64, correlation_id: u64) -> Self {
        Self {
            lane: OperationFrameLaneV1::Control,
            kind: OperationFrameKindV1::ControlJson,
            connection_epoch,
            operation_id,
            correlation_id,
            flags: 0,
            payload_bytes: 0,
        }
    }

    pub fn data(
        kind: OperationFrameKindV1,
        connection_epoch: u64,
        operation_id: u64,
        correlation_id: u64,
        final_chunk: bool,
    ) -> Self {
        Self {
            lane: OperationFrameLaneV1::Data,
            kind,
            connection_epoch,
            operation_id,
            correlation_id,
            flags: u32::from(final_chunk) * OPERATION_FRAME_FINAL,
            payload_bytes: 0,
        }
    }

    fn encode(self) -> [u8; OPERATION_FRAME_HEADER_BYTES] {
        let mut bytes = [0_u8; OPERATION_FRAME_HEADER_BYTES];
        bytes[..4].copy_from_slice(&MAGIC);
        bytes[4..6].copy_from_slice(&VERSION.to_be_bytes());
        bytes[6] = self.lane as u8;
        bytes[7] = self.kind as u8;
        bytes[8..16].copy_from_slice(&self.connection_epoch.to_be_bytes());
        bytes[16..24].copy_from_slice(&self.operation_id.to_be_bytes());
        bytes[24..32].copy_from_slice(&self.correlation_id.to_be_bytes());
        bytes[32..36].copy_from_slice(&self.flags.to_be_bytes());
        bytes[36..40].copy_from_slice(&self.payload_bytes.to_be_bytes());
        bytes
    }

    fn decode(bytes: [u8; OPERATION_FRAME_HEADER_BYTES]) -> io::Result<Self> {
        if bytes[..4] != MAGIC || u16::from_be_bytes([bytes[4], bytes[5]]) != VERSION {
            return Err(invalid("operation frame identity mismatch"));
        }
        let lane = OperationFrameLaneV1::try_from(bytes[6])?;
        let kind = OperationFrameKindV1::try_from(bytes[7])?;
        if kind.lane() != lane {
            return Err(invalid("operation frame kind is on the wrong lane"));
        }
        let header = Self {
            lane,
            kind,
            connection_epoch: u64::from_be_bytes(bytes[8..16].try_into().unwrap()),
            operation_id: u64::from_be_bytes(bytes[16..24].try_into().unwrap()),
            correlation_id: u64::from_be_bytes(bytes[24..32].try_into().unwrap()),
            flags: u32::from_be_bytes(bytes[32..36].try_into().unwrap()),
            payload_bytes: u32::from_be_bytes(bytes[36..40].try_into().unwrap()),
        };
        if header.connection_epoch == 0 || header.flags & !OPERATION_FRAME_FINAL != 0 {
            return Err(invalid("invalid operation frame correlation"));
        }
        if header.lane == OperationFrameLaneV1::Control && header.flags != 0 {
            return Err(invalid("control frames cannot carry data flags"));
        }
        Ok(header)
    }
}

pub fn read_operation_frame(
    reader: &mut impl Read,
    expected_lane: OperationFrameLaneV1,
    expected_epoch: u64,
    policy: &OperationProtocolPolicyV1,
) -> io::Result<(OperationFrameHeaderV1, Vec<u8>)> {
    let mut encoded = [0_u8; OPERATION_FRAME_HEADER_BYTES];
    reader.read_exact(&mut encoded)?;
    let header = OperationFrameHeaderV1::decode(encoded)?;
    if header.lane != expected_lane || header.connection_epoch != expected_epoch {
        return Err(invalid("operation frame lane or epoch mismatch"));
    }
    let maximum = match header.lane {
        OperationFrameLaneV1::Control => policy.max_control_frame_bytes,
        OperationFrameLaneV1::Data => policy.data_chunk_bytes,
    };
    let length = usize::try_from(header.payload_bytes)
        .map_err(|_| invalid("operation frame length does not fit memory"))?;
    if length == 0 || length > maximum as usize {
        return Err(invalid("operation frame length is outside policy"));
    }
    let mut payload = vec![0_u8; length];
    reader.read_exact(&mut payload)?;
    Ok((header, payload))
}

pub fn write_operation_frame(
    writer: &mut impl Write,
    mut header: OperationFrameHeaderV1,
    payload: &[u8],
    policy: &OperationProtocolPolicyV1,
) -> io::Result<()> {
    let maximum = match header.lane {
        OperationFrameLaneV1::Control => policy.max_control_frame_bytes,
        OperationFrameLaneV1::Data => policy.data_chunk_bytes,
    };
    if header.kind.lane() != header.lane
        || header.connection_epoch == 0
        || payload.is_empty()
        || payload.len() > maximum as usize
        || header.flags & !OPERATION_FRAME_FINAL != 0
        || (header.lane == OperationFrameLaneV1::Control && header.flags != 0)
    {
        return Err(invalid("invalid outbound operation frame"));
    }
    header.payload_bytes =
        u32::try_from(payload.len()).map_err(|_| invalid("operation frame length exceeds u32"))?;
    writer.write_all(&header.encode())?;
    writer.write_all(payload)?;
    writer.flush()
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed_operation_protocol_policy_v1;

    #[test]
    fn fixed_header_round_trips_and_rejects_lane_epoch_and_length_mismatch() {
        let policy = managed_operation_protocol_policy_v1();
        let contract = operation_frame_contract_v1();
        assert_eq!(contract.magic_ascii, "PFO1");
        assert_eq!(contract.header_bytes, OPERATION_FRAME_HEADER_BYTES as u16);
        let header =
            OperationFrameHeaderV1::data(OperationFrameKindV1::ResultChunk, 7, 11, 0, true);
        let mut bytes = Vec::new();
        write_operation_frame(&mut bytes, header, b"result", &policy).unwrap();
        assert_eq!(bytes.len(), OPERATION_FRAME_HEADER_BYTES + 6);
        let (decoded, payload) = read_operation_frame(
            &mut bytes.as_slice(),
            OperationFrameLaneV1::Data,
            7,
            &policy,
        )
        .unwrap();
        assert_eq!(decoded.operation_id, 11);
        assert_eq!(decoded.flags, OPERATION_FRAME_FINAL);
        assert_eq!(payload, b"result");

        assert!(
            read_operation_frame(
                &mut bytes.as_slice(),
                OperationFrameLaneV1::Control,
                7,
                &policy,
            )
            .is_err()
        );
        let mut oversized = header.encode();
        oversized[36..40].copy_from_slice(&(policy.data_chunk_bytes + 1).to_be_bytes());
        assert!(
            read_operation_frame(
                &mut oversized.as_slice(),
                OperationFrameLaneV1::Data,
                7,
                &policy,
            )
            .is_err()
        );
    }
}
