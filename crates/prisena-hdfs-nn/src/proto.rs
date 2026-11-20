//! Allocation-free bounded protobuf views; owning construction follows preflight.
use crate::{Failure, LimitReason, Result};
pub(crate) const MAX_REQUEST: usize = 256 * 1024;
pub(crate) const MAX_LOGICAL: usize = 8 * 1024 * 1024;

pub(crate) fn located_file_info_request(path: &str, need_block_token: bool) -> Result<Vec<u8>> {
    let mut request = Builder::new();
    request.text(1, path)?;
    request.uint(2, u64::from(need_block_token))?;
    Ok(request.finish())
}
#[derive(Clone, Copy)]
pub(crate) enum Value<'a> {
    UInt(u64),
    Bytes(&'a [u8]),
    Fixed,
}
#[derive(Clone, Copy)]
pub(crate) struct Field<'a> {
    pub tag: u32,
    pub value: Value<'a>,
}
pub(crate) struct Iter<'a> {
    input: &'a [u8],
    position: usize,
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
impl<'a> Iterator for Iter<'a> {
    type Item = Result<Field<'a>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.position == self.input.len() {
            return None;
        }
        let result = (|| {
            let key = take_varint(self.input, &mut self.position)?;
            let tag = u32::try_from(key >> 3).map_err(|_| Failure::Protocol)?;
            if tag == 0 || tag >= 1 << 29 {
                return Err(Failure::Protocol);
            }
            let value = match key & 7 {
                0 => Value::UInt(take_varint(self.input, &mut self.position)?),
                1 | 5 => {
                    let count = if key & 7 == 1 { 8 } else { 4 };
                    self.position = self
                        .position
                        .checked_add(count)
                        .filter(|v| *v <= self.input.len())
                        .ok_or(Failure::Protocol)?;
                    Value::Fixed
                }
                2 => {
                    let n = usize::try_from(take_varint(self.input, &mut self.position)?)
                        .map_err(|_| Failure::Limit(LimitReason::ProtocolInput))?;
                    let end = self
                        .position
                        .checked_add(n)
                        .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
                    let bytes = self
                        .input
                        .get(self.position..end)
                        .ok_or(Failure::Protocol)?;
                    self.position = end;
                    Value::Bytes(bytes)
                }
                _ => return Err(Failure::Protocol),
            };
            Ok(Field { tag, value })
        })();
        if result.is_err() {
            self.position = self.input.len();
        }
        Some(result)
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Message<'a>(pub &'a [u8]);
impl<'a> Message<'a> {
    pub fn iter(self) -> Iter<'a> {
        Iter {
            input: self.0,
            position: 0,
        }
    }
    fn singular(self, tag: u32) -> Result<Option<Value<'a>>> {
        let mut value = None;
        for f in self.iter() {
            let f = f?;
            if f.tag == tag {
                if value.is_some() {
                    return Err(Failure::Protocol);
                }
                value = Some(f.value);
            }
        }
        Ok(value)
    }
    pub fn uint(self, tag: u32) -> Result<Option<u64>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::UInt(v)) => Ok(Some(v)),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn bytes(self, tag: u32) -> Result<Option<&'a [u8]>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::Bytes(v)) => Ok(Some(v)),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn need_uint(self, tag: u32) -> Result<u64> {
        self.uint(tag)?.ok_or(Failure::Protocol)
    }
    pub fn need_bytes(self, tag: u32) -> Result<&'a [u8]> {
        self.bytes(tag)?.ok_or(Failure::Protocol)
    }
    pub fn verify(
        self,
        known: &[u32],
        repeated: &[u32],
        allow_unknown: bool,
        budget: &mut Budget,
    ) -> Result<()> {
        let mut seen = [false; 32];
        for f in self.iter() {
            let f = f?;
            budget.fields = budget
                .fields
                .checked_add(1)
                .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
            if budget.fields > 262_144 {
                return Err(Failure::Limit(LimitReason::ProtocolInput));
            }
            if known.contains(&f.tag) {
                if repeated.contains(&f.tag) {
                    budget.repeated += 1;
                    if budget.repeated > 65_536 {
                        return Err(Failure::Limit(LimitReason::ProtocolInput));
                    }
                } else {
                    let index = usize::try_from(f.tag).map_err(|_| Failure::Protocol)?;
                    if index >= 32 || seen[index] {
                        return Err(Failure::Protocol);
                    }
                    seen[index] = true;
                }
            } else {
                budget.repeated = budget
                    .repeated
                    .checked_add(1)
                    .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
                if budget.repeated > 65_536 {
                    return Err(Failure::Limit(LimitReason::ProtocolInput));
                }
                if !allow_unknown {
                    return Err(Failure::Protocol);
                }
                if let Value::Bytes(bytes) = f.value {
                    budget.leaf(bytes, MAX_LOGICAL)?;
                }
            }
        }
        Ok(())
    }
}
#[derive(Default)]
pub(crate) struct Budget {
    pub fields: usize,
    pub repeated: usize,
    pub leaves: usize,
}
impl Budget {
    pub fn leaf(&mut self, bytes: &[u8], maximum: usize) -> Result<()> {
        if bytes.len() > maximum {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        self.leaves = self
            .leaves
            .checked_add(bytes.len())
            .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
        if self.leaves > MAX_LOGICAL {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        Ok(())
    }
}
pub(crate) fn text<'a>(bytes: &'a [u8], maximum: usize, budget: &mut Budget) -> Result<&'a str> {
    budget.leaf(bytes, maximum)?;
    std::str::from_utf8(bytes).map_err(|_| Failure::Protocol)
}
pub(crate) fn delimited<'a>(bytes: &'a [u8], position: &mut usize) -> Result<&'a [u8]> {
    let n = usize::try_from(take_varint(bytes, position)?)
        .map_err(|_| Failure::Limit(LimitReason::ProtocolInput))?;
    let end = position
        .checked_add(n)
        .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
    let out = bytes.get(*position..end).ok_or(Failure::Protocol)?;
    *position = end;
    Ok(out)
}
pub(crate) fn varint(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(10);
    while value >= 128 {
        bytes.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}
pub(crate) struct Builder(Vec<u8>);
impl Builder {
    pub fn new() -> Self {
        Self(Vec::new())
    }
    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        let new = self
            .0
            .len()
            .checked_add(bytes.len())
            .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
        if new > MAX_REQUEST {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        self.0
            .try_reserve_exact(bytes.len())
            .map_err(|_| Failure::Allocation)?;
        self.0.extend_from_slice(bytes);
        Ok(())
    }
    pub fn uint(&mut self, tag: u32, value: u64) -> Result<()> {
        self.append(&varint(u64::from(tag) << 3))?;
        self.append(&varint(value))
    }
    pub fn sint32(&mut self, tag: u32, value: i32) -> Result<()> {
        self.uint(
            tag,
            u64::from(((value as u32) << 1) ^ ((value >> 31) as u32)),
        )
    }
    pub fn bytes(&mut self, tag: u32, value: &[u8]) -> Result<()> {
        self.append(&varint((u64::from(tag) << 3) | 2))?;
        self.append(&varint(value.len() as u64))?;
        self.append(value)
    }
    pub fn text(&mut self, tag: u32, value: &str) -> Result<()> {
        self.bytes(tag, value.as_bytes())
    }
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}
pub(crate) fn append_delimited(out: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    let n = out
        .len()
        .checked_add(10)
        .and_then(|v| v.checked_add(bytes.len()))
        .ok_or(Failure::Limit(LimitReason::ProtocolInput))?;
    if n > MAX_REQUEST {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    out.try_reserve_exact(10 + bytes.len())
        .map_err(|_| Failure::Allocation)?;
    out.extend_from_slice(&varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    Ok(())
}
