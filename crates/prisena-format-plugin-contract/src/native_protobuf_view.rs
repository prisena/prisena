//! Allocation-free field scanner for the fixed native request/event decoders.
//! This is syntax only: no owned DTO, constructor payment, original or Source
//! authority is created here. Callers reject unknown fields, bound recursion,
//! classify actual constructor paths and pay before building generated types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Bound,
    Truncated,
    Varint,
    NonCanonical,
    Tag,
    WireType,
    Order,
    Duplicate,
    Utf8,
    Value,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireValue<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field<'a> {
    pub number: u32,
    pub value: WireValue<'a>,
}
impl<'a> Field<'a> {
    pub fn bytes(self) -> Result<&'a [u8], Error> {
        match self.value {
            WireValue::Bytes(bytes) => Ok(bytes),
            _ => Err(Error::WireType),
        }
    }
    pub fn text(self) -> Result<&'a str, Error> {
        std::str::from_utf8(self.bytes()?).map_err(|_| Error::Utf8)
    }
    pub fn varint(self) -> Result<u64, Error> {
        match self.value {
            WireValue::Varint(value) => Ok(value),
            _ => Err(Error::WireType),
        }
    }
    pub fn uint32(self) -> Result<u32, Error> {
        u32::try_from(self.varint()?).map_err(|_| Error::Value)
    }
    pub fn int32(self) -> Result<i32, Error> {
        let value = self.varint()?;
        if value <= i32::MAX as u64 || value >= i32::MIN as i64 as u64 {
            Ok(value as i32)
        } else {
            Err(Error::Value)
        }
    }
    pub fn boolean(self) -> Result<bool, Error> {
        match self.varint()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Value),
        }
    }
}
fn varint(raw: &[u8]) -> Result<(u64, usize), Error> {
    let mut value = 0u64;
    for offset in 0..10 {
        let byte = *raw.get(offset).ok_or(Error::Truncated)?;
        if offset == 9 && byte > 1 {
            return Err(Error::Varint);
        }
        value |= u64::from(byte & 0x7f) << (offset * 7);
        if byte & 0x80 == 0 {
            if offset != 0 && byte == 0 {
                return Err(Error::NonCanonical);
            }
            return Ok((value, offset + 1));
        }
    }
    Err(Error::Varint)
}
/// Retains no heap/cursor alias. Equal adjacent numbers are permitted here for
/// genuine repeated fields; every singular/oneof decoder must mark its own
/// seen bit before using the field. Lower field numbers always fail.
#[derive(Clone, Copy, Debug)]
pub struct Fields<'a> {
    remaining: &'a [u8],
    previous: u32,
}
impl<'a> Fields<'a> {
    pub fn new(raw: &'a [u8]) -> Result<Self, Error> {
        if raw.len() > crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
            return Err(Error::Bound);
        }
        Ok(Self {
            remaining: raw,
            previous: 0,
        })
    }
    /// Fixed bulk-frame syntax extent for the actual Transfer/Projection source
    /// decoders. Control/request/event scanners keep `new` and their64KiB bound.
    /// This only borrows bytes; no body grant, Source, money or DTO is created.
    pub fn new_bulk_frame(raw: &'a [u8]) -> Result<Self, Error> {
        if raw.len() > crate::grpc::BULK_ENCODED_MESSAGE_BYTES {
            return Err(Error::Bound);
        }
        Ok(Self {
            remaining: raw,
            previous: 0,
        })
    }
    pub fn next_field(&mut self) -> Result<Option<Field<'a>>, Error> {
        if self.remaining.is_empty() {
            return Ok(None);
        }
        let (tag, used) = varint(self.remaining)?;
        let number = u32::try_from(tag >> 3).map_err(|_| Error::Tag)?;
        if number == 0 || number > ((1 << 29) - 1) {
            return Err(Error::Tag);
        }
        if number < self.previous {
            return Err(Error::Order);
        }
        let raw = &self.remaining[used..];
        let (value, consumed) = match tag & 7 {
            0 => {
                let (value, len) = varint(raw)?;
                (WireValue::Varint(value), len)
            }
            2 => {
                let (length, prefix) = varint(raw)?;
                let length = usize::try_from(length).map_err(|_| Error::Bound)?;
                let end = prefix.checked_add(length).ok_or(Error::Bound)?;
                let bytes = raw.get(prefix..end).ok_or(Error::Truncated)?;
                (WireValue::Bytes(bytes), end)
            }
            _ => return Err(Error::WireType),
        };
        self.remaining = &raw[consumed..];
        self.previous = number;
        Ok(Some(Field { number, value }))
    }
}
/// Mark known singular fields 1..63. Repeated fields deliberately do not call
/// this helper. Distinct oneof tags additionally share a caller-owned seen bit.
pub fn require_singular(seen: &mut u64, number: u32) -> Result<(), Error> {
    if number == 0 || number >= 64 {
        return Err(Error::Unknown);
    }
    let mask = 1u64 << number;
    if *seen & mask != 0 {
        return Err(Error::Duplicate);
    }
    *seen |= mask;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn borrowed_fields_reject_malformed_without_allocating_an_owned_error() {
        let raw = [8, 1, 18, 2, b'o', b'k'];
        let mut fields = Fields::new(&raw).unwrap();
        assert_eq!(fields.next_field().unwrap().unwrap().varint().unwrap(), 1);
        assert_eq!(fields.next_field().unwrap().unwrap().text().unwrap(), "ok");
        assert_eq!(fields.next_field().unwrap(), None);
        for raw in [&[8, 0x80, 0][..], &[0][..], &[15, 0][..], &[18, 4, 1][..]] {
            assert!(Fields::new(raw).unwrap().next_field().is_err());
        }
        let mut fields = Fields::new(&[16, 1, 8, 1]).unwrap();
        fields.next_field().unwrap();
        assert_eq!(fields.next_field(), Err(Error::Order));
        let mut seen = 0;
        require_singular(&mut seen, 1).unwrap();
        assert_eq!(require_singular(&mut seen, 1), Err(Error::Duplicate));
    }
    #[test]
    fn exact_width_values_and_repeated_fields_have_explicit_rules() {
        let mut fields = Fields::new(&[8, 1, 8, 2]).unwrap();
        assert_eq!(fields.next_field().unwrap().unwrap().uint32().unwrap(), 1);
        assert_eq!(fields.next_field().unwrap().unwrap().uint32().unwrap(), 2);
        assert_eq!(
            Field {
                number: 1,
                value: WireValue::Varint(2)
            }
            .boolean(),
            Err(Error::Value)
        );
        assert_eq!(
            Field {
                number: 1,
                value: WireValue::Bytes(&[255])
            }
            .text(),
            Err(Error::Utf8)
        );
        assert_eq!(
            Field {
                number: 1,
                value: WireValue::Varint(u64::MAX)
            }
            .int32()
            .unwrap(),
            -1
        );
    }
}
