//! Stock DataNode SASL negotiation. The block request starts after server proof.
use prisena_hdfs_nn::DataNodeProtection;
use zeroize::Zeroizing;

use crate::{
    BlockToken, Failure, Result,
    proto::{self, Builder, Fields},
    transport::{Records, read_message},
};

mod digest;
mod records;

pub(super) use records::Records as RecordLayer;

const MAGIC: [u8; 4] = [0xde, 0xad, 0xbe, 0xef];
const MAX_HANDSHAKE_BYTES: usize = 8 * 1024;
pub(super) const MAX_RECORD_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

pub(super) async fn negotiate(
    wire: &mut impl Records,
    token: BlockToken<'_>,
    selected_floor: &mut Option<DataNodeProtection>,
) -> Result<(DataNodeProtection, Option<RecordLayer>)> {
    wire.write(&MAGIC).await?;
    send(wire, b"").await?;
    let challenge = read_message(wire, MAX_HANDSHAKE_BYTES).await?;
    let response = digest::respond(payload(&challenge)?, token)?;
    let protection = response.protection;
    let selected = protection.observed();
    if selected_floor.is_some_and(|earlier| selected < earlier) {
        return Err(Failure::ProtectionInsufficient);
    }
    *selected_floor = Some(selected);
    send(wire, &response.bytes).await?;
    let final_message = read_message(wire, MAX_HANDSHAKE_BYTES).await?;
    let send_limit = response.send_limit;
    let key = response.authenticate(payload(&final_message)?)?;
    let records = RecordLayer::new(&key, protection, send_limit)?;
    Ok((selected, records))
}

async fn send(wire: &mut impl Records, payload: &[u8]) -> Result<()> {
    let mut proto = Builder::new();
    proto.uint(1, 0)?;
    proto.bytes(2, payload)?;
    let body = Zeroizing::new(proto.finish());
    wire.write(&Zeroizing::new(proto::delimited(&body)?)).await
}

fn payload(message: &[u8]) -> Result<&[u8]> {
    let fields = Fields::parse(message, &[1, 2, 3, 6])?;
    let token_error = fields.uint(6)?.unwrap_or(0);
    match fields.need_uint(1)? {
        0 if token_error == 0 && fields.bytes(3)?.is_none() => fields.need_bytes(2),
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
        let mut selected = None;
        assert!(matches!(
            negotiate(&mut stronger, token, &mut selected).await,
            Err(Failure::Eof)
        ));
        assert_eq!(stronger.writes, 3);
        assert_eq!(selected, Some(DataNodeProtection::TripleDesPrivacy));
        assert!(matches!(
            negotiate(&mut weaker, token, &mut selected).await,
            Err(Failure::ProtectionInsufficient)
        ));
        assert_eq!(weaker.writes, 2);
    }
}
