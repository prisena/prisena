//! Stock DataNode SASL negotiation. The block request starts after server proof.
use prisena_hdfs_nn::{DataEncryptionKeyView, DataNodeProtection};
use zeroize::Zeroizing;

use crate::{
    BlockToken, Failure, Result,
    proto::{self, Fields},
    transport::{Records, read_message},
};

mod aes_ctr;
mod digest;
mod records;

pub(super) use aes_ctr::AesStream;
pub(super) use records::Records as RecordLayer;

const MAGIC: [u8; 4] = [0xde, 0xad, 0xbe, 0xef];
const MAX_HANDSHAKE_BYTES: usize = 8 * 1024;
pub(super) const MAX_RECORD_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Protection {
    Authentication,
    Integrity,
    Privacy,
}

impl Protection {
    const fn directive(self) -> &'static [u8] {
        match self {
            Self::Authentication => b"auth",
            Self::Integrity => b"auth-int",
            Self::Privacy => b"auth-conf",
        }
    }

    const fn observed(self) -> DataNodeProtection {
        match self {
            Self::Authentication => DataNodeProtection::Authentication,
            Self::Integrity => DataNodeProtection::Integrity,
            Self::Privacy => DataNodeProtection::TripleDesPrivacy,
        }
    }
}

pub(super) enum Credentials<'a> {
    BlockToken(BlockToken<'a>),
    EncryptionKey(DataEncryptionKeyView<'a>),
}

impl Credentials<'_> {
    fn check_live(&self) -> Result<()> {
        match self {
            Self::BlockToken(_) => Ok(()),
            Self::EncryptionKey(key) => key.check_live(),
        }
    }
}

#[derive(Default)]
pub(super) struct RetryFloor {
    selected: Option<Protection>,
    aes: bool,
}

impl RetryFloor {
    pub fn permits_plaintext(&self) -> bool {
        self.selected.is_none()
    }

    fn select(&mut self, offered: Protection) -> Result<()> {
        if self.selected.is_some_and(|earlier| offered < earlier) {
            return Err(Failure::ProtectionInsufficient);
        }
        self.selected = Some(offered);
        Ok(())
    }
}

pub(super) enum Layer {
    Authentication,
    Digest(Box<RecordLayer>),
    Aes(AesStream),
}

pub(super) async fn negotiate(
    wire: &mut impl Records,
    credentials: Credentials<'_>,
    floor: &mut RetryFloor,
) -> Result<(DataNodeProtection, Layer)> {
    let key_mode = matches!(credentials, Credentials::EncryptionKey(_));
    credentials.check_live()?;
    wire.write(&MAGIC).await?;
    send(wire, b"", false).await?;
    let challenge = read_message(wire, MAX_HANDSHAKE_BYTES).await?;
    let (challenge, _) = reply(&challenge, false, key_mode)?;
    let response = digest::respond(challenge, &credentials)?;
    let protection = response.protection;
    if key_mode && protection != Protection::Privacy {
        return Err(Failure::ProtectionInsufficient);
    }
    floor.select(protection)?;
    let offer_aes = protection == Protection::Privacy;
    credentials.check_live()?;
    send(wire, &response.bytes, offer_aes).await?;
    let final_message = read_message(wire, MAX_HANDSHAKE_BYTES).await?;
    let send_limit = response.send_limit;
    let (proof, option) = reply(&final_message, offer_aes, key_mode)?;
    let key = response.authenticate(proof)?;
    credentials.check_live()?;
    let records = RecordLayer::new(&key, protection, send_limit)?;
    if floor.aes && option.is_none() {
        return Err(Failure::ProtectionInsufficient);
    }
    match (records, option) {
        (Some(mut records), Some(option)) => {
            let cipher =
                AesStream::negotiated(&mut records, Fields::parse(option, &[1, 2, 3, 4, 5])?)?;
            floor.aes = true;
            Ok((DataNodeProtection::AesCtrPrivacy, Layer::Aes(cipher)))
        }
        (Some(records), None) => Ok((protection.observed(), Layer::Digest(Box::new(records)))),
        (None, None) => Ok((protection.observed(), Layer::Authentication)),
        (None, Some(_)) => Err(Failure::Protocol),
    }
}

async fn send(wire: &mut impl Records, payload: &[u8], offer_aes: bool) -> Result<()> {
    let mut body = Zeroizing::new(Vec::new());
    body.try_reserve_exact(payload.len() + 16)
        .map_err(|_| Failure::Allocation)?;
    body.extend_from_slice(&[0x08, 0x00, 0x12]); // SUCCESS and the payload field
    proto::push_varint(&mut body, payload.len() as u64);
    body.extend_from_slice(payload);
    if offer_aes {
        // One CipherOption with suite AES_CTR_NOPADDING and no key material.
        body.extend_from_slice(&[0x22, 0x02, 0x08, 0x02]);
    }
    wire.write(&Zeroizing::new(proto::delimited(&body)?)).await
}

fn reply(message: &[u8], offered_aes: bool, key_mode: bool) -> Result<(&[u8], Option<&[u8]>)> {
    let fields = Fields::parse(message, &[1, 2, 3, 4, 6])?;
    let option = fields.bytes(4)?;
    if option.is_some() && !offered_aes {
        return Err(Failure::Protocol);
    }
    let token_error = fields.uint(6)?.unwrap_or(0);
    match fields.need_uint(1)? {
        0 if token_error == 0 && fields.bytes(3)?.is_none() => Ok((fields.need_bytes(2)?, option)),
        1 if token_error == 0 && key_mode => Err(Failure::DataEncryptionKeyRefused),
        1 if token_error == 0 => Err(Failure::AccessToken),
        2 if token_error == 1 => Err(Failure::AccessToken),
        2 if token_error == 0 => Err(Failure::Remote),
        _ => Err(Failure::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::*;
    use crate::proto::Builder;

    struct ChallengePeer {
        response: Cursor<Vec<u8>>,
        writes: usize,
    }

    impl ChallengePeer {
        fn challenge(challenge: &[u8]) -> Self {
            let mut message = Builder::new();
            message.uint(1, 0).unwrap();
            message.bytes(2, challenge).unwrap();
            Self {
                response: Cursor::new(proto::delimited(&message.finish()).unwrap()),
                writes: 0,
            }
        }
    }

    impl Records for ChallengePeer {
        async fn read(&mut self, bytes: &mut [u8]) -> Result<()> {
            self.response.read_exact(bytes).map_err(|_| Failure::Eof)
        }

        async fn read_packet_body(&mut self, bytes: &mut [u8], _: usize) -> Result<()> {
            self.read(bytes).await
        }

        async fn write(&mut self, _: &[u8]) -> Result<()> {
            self.writes += 1;
            Ok(())
        }

        fn admit_wire(&self, _: usize) -> Result<()> {
            Ok(())
        }

        fn admit_source(&self, _: u64) -> Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_replica_cannot_lower_an_offer_selected_before_server_proof() {
        let mut stronger = ChallengePeer::challenge(
            br#"nonce="first",qop="auth-conf",cipher="3des",algorithm=md5-sess"#,
        );
        let mut weaker =
            ChallengePeer::challenge(br#"nonce="second",qop="auth",algorithm=md5-sess"#);
        let token = BlockToken {
            identifier: b"synthetic-token",
            password: b"synthetic-password",
            kind: "HDFS_BLOCK_TOKEN",
            service: "",
        };
        let mut floor = RetryFloor::default();
        assert!(matches!(
            negotiate(&mut stronger, Credentials::BlockToken(token), &mut floor).await,
            Err(Failure::Eof)
        ));
        assert_eq!(stronger.writes, 3);
        assert_eq!(floor.selected, Some(Protection::Privacy));
        assert!(matches!(
            negotiate(&mut weaker, Credentials::BlockToken(token), &mut floor).await,
            Err(Failure::ProtectionInsufficient)
        ));
        assert_eq!(weaker.writes, 2);
    }

    #[test]
    fn rejects_an_unoffered_cipher_and_classifies_a_refused_transfer_key() {
        assert_eq!(
            reply(&[0x08, 0, 0x12, 1, 0, 0x22, 2, 0x08, 2], false, false),
            Err(Failure::Protocol)
        );
        assert_eq!(
            reply(&[0x08, 1], false, true),
            Err(Failure::DataEncryptionKeyRefused)
        );
    }
}
