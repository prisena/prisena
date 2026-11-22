//! The stock AES/CTR payload stream selected after DIGEST-MD5.
use aes::{Aes128, Aes192, Aes256};
use ctr::{
    Ctr128BE,
    cipher::{KeyIvInit, StreamCipher},
};
use prisena_hdfs_nn::Operation;
use tokio::net::TcpStream;
use zeroize::Zeroizing;

use crate::{Failure, Result};

use super::{MAX_RECORD_BYTES, records::Records};

enum CtrCipher {
    Key128(Box<Ctr128BE<Aes128>>),
    Key192(Box<Ctr128BE<Aes192>>),
    Key256(Box<Ctr128BE<Aes256>>),
}

impl CtrCipher {
    fn new(key: &[u8], iv: &[u8]) -> Result<Self> {
        let invalid = |_| Failure::Protocol;
        match key.len() {
            16 => Ok(Self::Key128(Box::new(
                Ctr128BE::new_from_slices(key, iv).map_err(invalid)?,
            ))),
            24 => Ok(Self::Key192(Box::new(
                Ctr128BE::new_from_slices(key, iv).map_err(invalid)?,
            ))),
            32 => Ok(Self::Key256(Box::new(
                Ctr128BE::new_from_slices(key, iv).map_err(invalid)?,
            ))),
            _ => Err(Failure::Protocol),
        }
    }

    fn apply(&mut self, bytes: &mut [u8]) -> Result<()> {
        match self {
            Self::Key128(cipher) => cipher.try_apply_keystream(bytes),
            Self::Key192(cipher) => cipher.try_apply_keystream(bytes),
            Self::Key256(cipher) => cipher.try_apply_keystream(bytes),
        }
        .map_err(|_| Failure::Protocol)
    }
}

pub(crate) struct AesStream {
    receive: CtrCipher,
    send: CtrCipher,
}

impl AesStream {
    pub(super) fn negotiated(records: &mut Records, option: super::Fields<'_>) -> Result<Self> {
        const AES_CTR_NOPADDING: u64 = 2;
        if option.need_uint(1)? != AES_CTR_NOPADDING {
            return Err(Failure::UnsupportedDataProtection);
        }
        // Hadoop wraps the server's input key first, then its output key.
        let send_key = records.unwrap_cipher_key(option.need_bytes(2)?)?;
        let send = CtrCipher::new(&send_key, option.need_bytes(3)?)?;
        let receive_key = records.unwrap_cipher_key(option.need_bytes(4)?)?;
        let receive = CtrCipher::new(&receive_key, option.need_bytes(5)?)?;
        Ok(Self { receive, send })
    }

    pub fn decrypt(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.receive.apply(bytes)
    }

    pub async fn write_all(
        &mut self,
        operation: &mut Operation,
        stream: &TcpStream,
        input: &[u8],
    ) -> Result<()> {
        for bytes in input.chunks(MAX_RECORD_BYTES) {
            let mut encrypted = Zeroizing::new(bytes.to_vec());
            self.send.apply(&mut encrypted)?;
            operation.write_all(stream, &encrypted).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        LimitReason,
        proto::Builder,
        sasl::{Fields, Protection},
    };

    #[test]
    fn refuses_unselected_ciphers_and_oversized_wrapped_keys() {
        let mut records = Records::new(&[1; 16], Protection::Privacy, MAX_RECORD_BYTES)
            .unwrap()
            .unwrap();
        let unsupported = Fields::parse(&[8, 3], &[1]).unwrap();
        assert!(matches!(
            AesStream::negotiated(&mut records, unsupported),
            Err(Failure::UnsupportedDataProtection)
        ));
        let mut option = Builder::new();
        option.uint(1, 2).unwrap();
        option.bytes(2, &[0; 64]).unwrap();
        let option = option.finish();
        let option = Fields::parse(&option, &[1, 2]).unwrap();
        assert!(matches!(
            AesStream::negotiated(&mut records, option),
            Err(Failure::Limit(LimitReason::ProtocolInput))
        ));
    }

    #[test]
    fn ctr_rejects_wrong_key_and_counter_lengths() {
        assert!(matches!(
            CtrCipher::new(&[0; 15], &[0; 16]),
            Err(Failure::Protocol)
        ));
        assert!(matches!(
            CtrCipher::new(&[0; 16], &[0; 15]),
            Err(Failure::Protocol)
        ));
    }
}
