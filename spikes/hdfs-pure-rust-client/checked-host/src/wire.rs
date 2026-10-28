//! Bounded protobuf wire primitives for this normal-only interoperability probe.
//! Singular getters reject duplicate fields; only explicit repeated getters admit them.

use crate::error::{Error, Result};
use std::io::Read;

const MAX_MESSAGE: usize = 65_536;
const MAX_FIELDS: usize = 512;
const MAX_TAG: u32 = (1 << 29) - 1;

pub fn varint(mut value: u64) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(10);
    while value >= 128 {
        encoded.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    encoded.push(value as u8);
    encoded
}

fn take_varint(input: &[u8], position: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    for index in 0..10 {
        let byte = *input.get(*position).ok_or(Error("wire-varint-eof"))?;
        *position += 1;
        if index == 9 && byte > 1 {
            return Err(Error("wire-varint-overflow"));
        }
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            if index > 0 && byte == 0 {
                return Err(Error("wire-varint-noncanonical"));
            }
            return Ok(value);
        }
    }
    Err(Error("wire-varint-overflow"))
}

pub fn read_varint(reader: &mut impl Read) -> Result<usize> {
    let mut encoded = [0u8; 10];
    for index in 0..encoded.len() {
        reader
            .read_exact(&mut encoded[index..=index])
            .map_err(|_| Error("wire-length-read"))?;
        if encoded[index] & 0x80 == 0 {
            let mut position = 0;
            let value = take_varint(&encoded[..=index], &mut position)?;
            let length = usize::try_from(value).map_err(|_| Error("wire-length-bound"))?;
            if length > MAX_MESSAGE {
                return Err(Error("wire-length-bound"));
            }
            return Ok(length);
        }
    }
    Err(Error("wire-varint-overflow"))
}

pub struct Builder {
    bytes: Vec<u8>,
}

impl Builder {
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn append(&mut self, tag: u32, kind: u8, prefix: &[u8], value: &[u8]) -> Result<()> {
        if tag == 0 || tag > MAX_TAG {
            return Err(Error("wire-tag-bound"));
        }
        let key = varint((u64::from(tag) << 3) | u64::from(kind));
        let length = self
            .bytes
            .len()
            .checked_add(key.len())
            .and_then(|count| count.checked_add(prefix.len()))
            .and_then(|count| count.checked_add(value.len()))
            .ok_or(Error("wire-builder-bound"))?;
        if length > MAX_MESSAGE {
            return Err(Error("wire-builder-bound"));
        }
        self.bytes.extend_from_slice(&key);
        self.bytes.extend_from_slice(prefix);
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub fn uint(&mut self, tag: u32, value: u64) -> Result<()> {
        self.append(tag, 0, &[], &varint(value))
    }

    pub fn sint32(&mut self, tag: u32, value: i32) -> Result<()> {
        let zigzag = ((value as u32) << 1) ^ ((value >> 31) as u32);
        self.uint(tag, u64::from(zigzag))
    }

    pub fn bytes(&mut self, tag: u32, value: &[u8]) -> Result<()> {
        if value.len() > MAX_MESSAGE {
            return Err(Error("wire-builder-bound"));
        }
        self.append(tag, 2, &varint(value.len() as u64), value)
    }

    pub fn text(&mut self, tag: u32, value: &str) -> Result<()> {
        self.bytes(tag, value.as_bytes())
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Clone, Copy)]
enum Value<'a> {
    Uint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

pub struct Fields<'a> {
    fields: Vec<(u32, Value<'a>)>,
}

impl<'a> Fields<'a> {
    pub fn parse(input: &'a [u8]) -> Result<Self> {
        if input.len() > MAX_MESSAGE {
            return Err(Error("wire-message-bound"));
        }
        let mut fields = Vec::new();
        let mut position = 0;
        while position < input.len() {
            if fields.len() == MAX_FIELDS {
                return Err(Error("wire-field-count"));
            }
            let key = take_varint(input, &mut position)?;
            let tag = key >> 3;
            if tag == 0 || tag > u64::from(MAX_TAG) {
                return Err(Error("wire-tag-bound"));
            }
            let value = match key & 7 {
                0 => Value::Uint(take_varint(input, &mut position)?),
                1 => {
                    let end = position.checked_add(8).ok_or(Error("wire-field-bound"))?;
                    let bytes: [u8; 8] = input
                        .get(position..end)
                        .ok_or(Error("wire-field-eof"))?
                        .try_into()
                        .map_err(|_| Error("wire-field-eof"))?;
                    position = end;
                    Value::Fixed64(u64::from_le_bytes(bytes))
                }
                2 => {
                    let length = usize::try_from(take_varint(input, &mut position)?)
                        .map_err(|_| Error("wire-field-bound"))?;
                    let end = position
                        .checked_add(length)
                        .ok_or(Error("wire-field-bound"))?;
                    let bytes = input.get(position..end).ok_or(Error("wire-field-eof"))?;
                    position = end;
                    Value::Bytes(bytes)
                }
                5 => {
                    let end = position.checked_add(4).ok_or(Error("wire-field-bound"))?;
                    let bytes: [u8; 4] = input
                        .get(position..end)
                        .ok_or(Error("wire-field-eof"))?
                        .try_into()
                        .map_err(|_| Error("wire-field-eof"))?;
                    position = end;
                    Value::Fixed32(u32::from_le_bytes(bytes))
                }
                _ => return Err(Error("wire-type-refused")),
            };
            fields.push((tag as u32, value));
        }
        Ok(Self { fields })
    }

    fn singular(&self, tag: u32) -> Result<Option<Value<'a>>> {
        let mut found = None;
        for (candidate, value) in &self.fields {
            if *candidate == tag {
                if found.is_some() {
                    return Err(Error("wire-duplicate-singular"));
                }
                found = Some(*value);
            }
        }
        Ok(found)
    }

    pub fn uint(&self, tag: u32) -> Result<Option<u64>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::Uint(value)) => Ok(Some(value)),
            _ => Err(Error("wire-field-type")),
        }
    }

    pub fn bytes(&self, tag: u32) -> Result<Option<&'a [u8]>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::Bytes(value)) => Ok(Some(value)),
            _ => Err(Error("wire-field-type")),
        }
    }

    pub fn repeated_bytes(&self, tag: u32) -> Result<Vec<&'a [u8]>> {
        let mut values = Vec::new();
        for (candidate, value) in &self.fields {
            if *candidate == tag {
                match value {
                    Value::Bytes(bytes) => values.push(*bytes),
                    _ => return Err(Error("wire-field-type")),
                }
            }
        }
        Ok(values)
    }

    pub fn fixed32(&self, tag: u32) -> Result<Option<u32>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::Fixed32(value)) => Ok(Some(value)),
            _ => Err(Error("wire-field-type")),
        }
    }

    pub fn fixed64(&self, tag: u32) -> Result<Option<u64>> {
        match self.singular(tag)? {
            None => Ok(None),
            Some(Value::Fixed64(value)) => Ok(Some(value)),
            _ => Err(Error("wire-field-type")),
        }
    }

    pub fn has(&self, tag: u32) -> bool {
        self.fields.iter().any(|(candidate, _)| *candidate == tag)
    }

    pub fn only(&self, tags: &[u32]) -> Result<()> {
        if self.fields.iter().any(|(tag, _)| !tags.contains(tag)) {
            return Err(Error("wire-unsupported-field"));
        }
        Ok(())
    }
}
