//! Allocation-free, nonrecursive protobuf views. Each caller admits its fixed
//! schema before getters; unknown and duplicate singular fields are refused.
use crate::{Failure, Result};

// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Same SASL-envelope ceiling as NN; field walks are bounded by this byte cap.
pub(crate) const MAX_MESSAGE_BYTES: usize = 128 * 1024;

#[derive(Clone, Copy)]
pub(crate) enum Value<'a> {
    Uint(u64),
    Fixed64(u64),
    Fixed32(u32),
    Bytes(&'a [u8]),
}
pub(crate) fn take_varint(input: &[u8], position: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    for index in 0..10 {
        let byte = *input.get(*position).ok_or(Failure::Protocol)?;
        *position += 1;
        if index == 9 && byte > 1 {
            return Err(Failure::Protocol);
        }
        value |= u64::from(byte & 127) << (index * 7);
        if byte & 128 == 0 {
            if index > 0 && byte == 0 {
                return Err(Failure::Protocol);
            }
            return Ok(value);
        }
    }
    Err(Failure::Protocol)
}
pub(crate) struct Fields<'a>([Option<Value<'a>>; 32]);
impl<'a> Fields<'a> {
    pub fn parse(bytes: &'a [u8], allowed: &[u32]) -> Result<Self> {
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(Failure::Protocol);
        }
        let mut fields = [None; 32];
        let mut pos = 0;
        while pos < bytes.len() {
            let key = take_varint(bytes, &mut pos)?;
            let tag = u32::try_from(key >> 3).map_err(|_| Failure::Protocol)?;
            if tag == 0 || !allowed.contains(&tag) {
                return Err(Failure::Protocol);
            }
            let slot = fields.get_mut(tag as usize).ok_or(Failure::Protocol)?;
            if slot.is_some() {
                return Err(Failure::Protocol);
            }
            let value = match key & 7 {
                0 => Value::Uint(take_varint(bytes, &mut pos)?),
                1 => Value::Fixed64(u64::from_le_bytes(
                    take(bytes, &mut pos, 8)?
                        .try_into()
                        .map_err(|_| Failure::Protocol)?,
                )),
                5 => Value::Fixed32(u32::from_le_bytes(
                    take(bytes, &mut pos, 4)?
                        .try_into()
                        .map_err(|_| Failure::Protocol)?,
                )),
                2 => {
                    let len = usize::try_from(take_varint(bytes, &mut pos)?)
                        .map_err(|_| Failure::Protocol)?;
                    Value::Bytes(take(bytes, &mut pos, len)?)
                }
                _ => return Err(Failure::Protocol),
            };
            *slot = Some(value);
        }
        Ok(Self(fields))
    }
    pub fn uint(&self, tag: usize) -> Result<Option<u64>> {
        match self.0.get(tag).copied().flatten() {
            None => Ok(None),
            Some(Value::Uint(v)) => Ok(Some(v)),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn need_uint(&self, tag: usize) -> Result<u64> {
        self.uint(tag)?.ok_or(Failure::Protocol)
    }
    pub fn bytes(&self, tag: usize) -> Result<Option<&'a [u8]>> {
        match self.0.get(tag).copied().flatten() {
            None => Ok(None),
            Some(Value::Bytes(v)) => Ok(Some(v)),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn need_bytes(&self, tag: usize) -> Result<&'a [u8]> {
        self.bytes(tag)?.ok_or(Failure::Protocol)
    }
    pub fn fixed64(&self, tag: usize) -> Result<u64> {
        match self.0.get(tag).copied().flatten() {
            Some(Value::Fixed64(v)) => Ok(v),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn fixed32(&self, tag: usize) -> Result<u32> {
        match self.0.get(tag).copied().flatten() {
            Some(Value::Fixed32(v)) => Ok(v),
            _ => Err(Failure::Protocol),
        }
    }
}
fn take<'a>(bytes: &'a [u8], pos: &mut usize, count: usize) -> Result<&'a [u8]> {
    let end = pos.checked_add(count).ok_or(Failure::Protocol)?;
    let slice = bytes.get(*pos..end).ok_or(Failure::Protocol)?;
    *pos = end;
    Ok(slice)
}
pub(crate) fn push_varint(bytes: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        bytes.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
}
pub(crate) struct Builder(Vec<u8>);
impl Builder {
    pub fn new() -> Self {
        Self(Vec::new())
    }
    fn room(&mut self, count: usize) -> Result<()> {
        if self
            .0
            .len()
            .checked_add(count)
            .is_none_or(|n| n > MAX_MESSAGE_BYTES)
        {
            return Err(Failure::Protocol);
        }
        self.0
            .try_reserve_exact(count)
            .map_err(|_| Failure::Funding)
    }
    pub fn uint(&mut self, tag: u32, value: u64) -> Result<()> {
        self.room(20)?;
        push_varint(&mut self.0, u64::from(tag) << 3);
        push_varint(&mut self.0, value);
        Ok(())
    }
    pub fn bytes(&mut self, tag: u32, value: &[u8]) -> Result<()> {
        self.room(20usize.checked_add(value.len()).ok_or(Failure::Protocol)?)?;
        push_varint(&mut self.0, (u64::from(tag) << 3) | 2);
        push_varint(&mut self.0, value.len() as u64);
        self.0.extend_from_slice(value);
        Ok(())
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixed64(&mut self, tag: u32, value: u64) {
        push_varint(&mut self.0, (u64::from(tag) << 3) | 1);
        self.0.extend(value.to_le_bytes());
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixed32(&mut self, tag: u32, value: u32) {
        push_varint(&mut self.0, (u64::from(tag) << 3) | 5);
        self.0.extend(value.to_le_bytes());
    }
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}
pub(crate) fn delimited(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Failure::Protocol);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(10 + bytes.len())
        .map_err(|_| Failure::Funding)?;
    push_varint(&mut out, bytes.len() as u64);
    out.extend_from_slice(bytes);
    Ok(out)
}
