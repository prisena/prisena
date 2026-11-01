//! Hadoop packet/checksum preflight. No packet allocation precedes these checks.
use crate::checksum::Checksum;
use crate::proto::Fields;
use crate::{
    Failure, MAX_CHECKSUM_STRIDE, MAX_PACKET_BODY_BYTES, MIN_CHECKSUM_STRIDE, Result, Segment,
};

pub(crate) struct Packets {
    pub checksum: Checksum,
    pub stride: usize,
    pub next_offset: u64,
    pub expected_end: u64,
    next_sequence: u64,
}
pub(crate) struct Packet {
    pub offset: u64,
    pub end: u64,
    pub data_len: usize,
    pub checksum_len: usize,
    pub last: bool,
}
impl Packets {
    pub fn response(raw: &[u8], segment: Segment<'_>) -> Result<Self> {
        let response = Fields::parse(raw, &[1, 2, 4, 5])?;
        // Peer explanatory fields are bounded but never formatted or retained.
        for tag in [2, 5] {
            if let Some(text) = response.bytes(tag)?
                && (text.len() > 4096 || std::str::from_utf8(text).is_err())
            {
                return Err(Failure::Protocol);
            }
        }
        match response.need_uint(1)? {
            0 => {}
            5 => return Err(Failure::AccessToken),
            1..=13 => return Err(Failure::Remote),
            _ => return Err(Failure::Protocol),
        }
        if response.bytes(2)?.is_some() || response.bytes(5)?.is_some() {
            return Err(Failure::Protocol);
        }
        let info = Fields::parse(response.need_bytes(4)?, &[1, 2])?;
        let checksum = Fields::parse(info.need_bytes(1)?, &[1, 2])?;
        let algorithm = Checksum::from_wire(checksum.need_uint(1)?)?;
        let stride = usize::try_from(checksum.need_uint(2)?).map_err(|_| Failure::Protocol)?;
        if !(MIN_CHECKSUM_STRIDE..=MAX_CHECKSUM_STRIDE).contains(&stride) {
            return Err(Failure::Protocol);
        }
        let stride64 = stride as u64;
        let start = segment.offset / stride64 * stride64;
        if info.need_uint(2)? != start {
            return Err(Failure::Protocol);
        }
        let end = segment
            .offset
            .checked_add(segment.length)
            .ok_or(Failure::InvalidRequest)?;
        let end = end.checked_add(stride64 - 1).ok_or(Failure::Protocol)? / stride64 * stride64;
        Ok(Self {
            checksum: algorithm,
            stride,
            next_offset: start,
            expected_end: end.min(segment.block.length),
            next_sequence: 0,
        })
    }
    pub fn header(&self, raw: &[u8], payload_len: usize, block_len: u64) -> Result<Packet> {
        let header = Fields::parse(raw, &[1, 2, 3, 4, 5])?;
        let offset = header.fixed64(1)?;
        let sequence = header.fixed64(2)?;
        let data_len = header.fixed32(4)? as usize;
        let last = match header.need_uint(3)? {
            0 => false,
            1 => true,
            _ => return Err(Failure::Protocol),
        };
        if offset > i64::MAX as u64 || sequence > i64::MAX as u64 || data_len > i32::MAX as usize {
            return Err(Failure::Protocol);
        }
        if data_len > MAX_PACKET_BODY_BYTES {
            return Err(Failure::PacketBodyLimit);
        }
        if offset != self.next_offset
            || sequence != self.next_sequence
            || header.uint(5)?.unwrap_or(0) != 0
            || (last && data_len != 0)
            || (!last && data_len == 0)
            || (!last && offset % self.stride as u64 != 0)
        {
            return Err(Failure::Protocol);
        }
        let end = offset
            .checked_add(data_len as u64)
            .ok_or(Failure::Protocol)?;
        if end > self.expected_end
            || end > block_len
            || (last && end != self.expected_end)
            || (!last && !data_len.is_multiple_of(self.stride) && end != block_len)
        {
            return Err(Failure::Protocol);
        }
        let checksum_len = data_len
            .div_ceil(self.stride)
            .checked_mul(4)
            .ok_or(Failure::Protocol)?;
        let body_len = checksum_len
            .checked_add(data_len)
            .ok_or(Failure::Protocol)?;
        if body_len > MAX_PACKET_BODY_BYTES {
            return Err(Failure::PacketBodyLimit);
        }
        if payload_len != body_len + 4 {
            return Err(Failure::Protocol);
        }
        Ok(Packet {
            offset,
            end,
            data_len,
            checksum_len,
            last,
        })
    }
    pub fn advance(&mut self, packet: &Packet) -> Result<()> {
        self.next_offset = packet.end;
        self.next_sequence = self.next_sequence.checked_add(1).ok_or(Failure::Protocol)?;
        Ok(())
    }
}
