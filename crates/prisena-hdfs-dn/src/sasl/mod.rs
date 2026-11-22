//! Stock DataNode SASL negotiation. The block request starts after server proof.
use std::future::Future;

use prisena_hdfs_contract::MinimumProtectionV2;
use prisena_hdfs_nn::{DataEncryptionKeyView, DataNodeProtection};
use tokio::time::Instant;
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
    EncryptionKey {
        key: DataEncryptionKeyView<'a>,
        deadline: Instant,
    },
}

impl<'a> Credentials<'a> {
    pub fn encryption_key(key: DataEncryptionKeyView<'a>) -> Result<Self> {
        let deadline = Instant::now()
            .checked_add(key.remaining_lifetime()?)
            .ok_or(Failure::Protocol)?;
        Ok(Self::EncryptionKey { key, deadline })
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::BlockToken(_) => None,
            Self::EncryptionKey { deadline, .. } => Some(*deadline),
        }
    }

    pub fn check_live(&self) -> Result<()> {
        match self {
            Self::BlockToken(_) => Ok(()),
            Self::EncryptionKey { key, deadline } => {
                if Instant::now() >= *deadline {
                    return Err(Failure::DataEncryptionKeyExpired);
                }
                key.check_live()
            }
        }
    }
}

pub(super) async fn before_key_expiry<T>(
    deadline: Option<Instant>,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    match deadline {
        None => work.await,
        Some(deadline) => {
            if Instant::now() >= deadline {
                return Err(Failure::DataEncryptionKeyExpired);
            }
            let result = tokio::time::timeout_at(deadline, work)
                .await
                .map_err(|_| Failure::DataEncryptionKeyExpired)?;
            if Instant::now() >= deadline {
                return Err(Failure::DataEncryptionKeyExpired);
            }
            result
        }
    }
}

#[derive(Default)]
pub(super) struct RetryFloor {
    selected: Option<Protection>,
    confirmed: Option<DataNodeProtection>,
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

    fn confirm(&mut self, observed: DataNodeProtection) -> Result<()> {
        if let Some(earlier) = self.confirmed {
            let integrity_lost = earlier.satisfies(MinimumProtectionV2::IntegrityRequired)
                && !observed.satisfies(MinimumProtectionV2::IntegrityRequired);
            let aes_lost = earlier == DataNodeProtection::AesCtrPrivacy
                && observed != DataNodeProtection::AesCtrPrivacy;
            if integrity_lost || aes_lost {
                return Err(Failure::ProtectionInsufficient);
            }
        }
        self.confirmed = Some(observed);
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
    let deadline = credentials.deadline();
    before_key_expiry(deadline, negotiate_live(wire, credentials, floor)).await
}

async fn negotiate_live(
    wire: &mut impl Records,
    credentials: Credentials<'_>,
    floor: &mut RetryFloor,
) -> Result<(DataNodeProtection, Layer)> {
    let key_mode = matches!(credentials, Credentials::EncryptionKey { .. });
    credentials.check_live()?;
    wire.write_handshake(&MAGIC, &credentials).await?;
    send(wire, b"", false, &credentials).await?;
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
    send(wire, &response.bytes, offer_aes, &credentials).await?;
    let final_message = read_message(wire, MAX_HANDSHAKE_BYTES).await?;
    let send_limit = response.send_limit;
    let (proof, option) = reply(&final_message, offer_aes, key_mode)?;
    let key = response.authenticate(proof)?;
    credentials.check_live()?;
    let records = RecordLayer::new(&key, protection, send_limit)?;
    let (observed, layer) = match (records, option) {
        (Some(mut records), Some(option)) => {
            let cipher =
                AesStream::negotiated(&mut records, Fields::parse(option, &[1, 2, 3, 4, 5])?)?;
            (DataNodeProtection::AesCtrPrivacy, Layer::Aes(cipher))
        }
        (Some(records), None) => (protection.observed(), Layer::Digest(Box::new(records))),
        (None, None) => (protection.observed(), Layer::Authentication),
        (None, Some(_)) => return Err(Failure::Protocol),
    };
    floor.confirm(observed)?;
    Ok((observed, layer))
}

async fn send(
    wire: &mut impl Records,
    payload: &[u8],
    offer_aes: bool,
    credentials: &Credentials<'_>,
) -> Result<()> {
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
    wire.write_handshake(&Zeroizing::new(proto::delimited(&body)?), credentials)
        .await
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

        async fn write_handshake(
            &mut self,
            bytes: &[u8],
            credentials: &Credentials<'_>,
        ) -> Result<()> {
            credentials.check_live()?;
            self.write(bytes).await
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

    #[test]
    fn retries_retain_established_integrity_and_aes() {
        for (earlier, later) in [
            (
                DataNodeProtection::TripleDesPrivacy,
                DataNodeProtection::AesCtrPrivacy,
            ),
            (
                DataNodeProtection::Integrity,
                DataNodeProtection::AesCtrPrivacy,
            ),
            (
                DataNodeProtection::AesCtrPrivacy,
                DataNodeProtection::TripleDesPrivacy,
            ),
        ] {
            let mut floor = RetryFloor::default();
            floor.confirm(earlier).unwrap();
            assert_eq!(floor.confirm(later), Err(Failure::ProtectionInsufficient));
            assert_eq!(floor.confirmed, Some(earlier));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_waiting_peer_expires_at_the_frozen_key_deadline() {
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        assert_eq!(
            before_key_expiry(Some(deadline), std::future::pending::<Result<()>>()).await,
            Err(Failure::DataEncryptionKeyExpired)
        );
        assert_eq!(Instant::now(), deadline);
    }
}
