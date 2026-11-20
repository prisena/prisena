//! Reflected IEEE CRC32 and Castagnoli CRC32C; no external implementation.
use crate::{Failure, Result};

const fn table(polynomial: u32) -> [u32; 256] {
    let mut out = [0; 256];
    let mut index = 0;
    while index < out.len() {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ (polynomial & (crc & 1).wrapping_neg());
            bit += 1;
        }
        out[index] = crc;
        index += 1;
    }
    out
}
const IEEE: [u32; 256] = table(0xedb8_8320);
const CASTAGNOLI: [u32; 256] = table(0x82f6_3b78);

#[derive(Clone, Copy)]
pub(crate) enum Checksum {
    Crc32,
    Crc32c,
}
impl Checksum {
    pub fn from_wire(value: u64) -> Result<Self> {
        match value {
            1 => Ok(Self::Crc32),
            2 => Ok(Self::Crc32c),
            _ => Err(Failure::Protocol),
        }
    }
    pub fn compute(self, bytes: &[u8]) -> u32 {
        let table = match self {
            Self::Crc32 => &IEEE,
            Self::Crc32c => &CASTAGNOLI,
        };
        let mut crc = u32::MAX;
        for byte in bytes {
            crc = (crc >> 8) ^ table[((crc as u8) ^ byte) as usize];
        }
        !crc
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Standard check values distinguish CRC32 from CRC32C, including empty input.
    #[test]
    fn standard_crc_oracles() {
        assert_eq!(Checksum::Crc32.compute(b"123456789"), 0xcbf4_3926);
        assert_eq!(Checksum::Crc32c.compute(b"123456789"), 0xe306_9283);
        assert_eq!(Checksum::Crc32.compute(b""), 0);
        assert_eq!(Checksum::Crc32c.compute(b""), 0);
    }
}
