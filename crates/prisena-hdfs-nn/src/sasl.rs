//! Bounded NameNode GSSAPI negotiation and negotiated application protection.
use crate::{
    Failure, LimitReason, Result,
    proto::{self, Budget, Builder, Message, Value},
};

mod layer;
mod rpc;
pub use crate::NameNodeProtection;
pub use layer::{LayerSelection, RecordLimits, SaslFailure, SaslLayer, select_layer};
pub(crate) use rpc::{open, read_rpc, ticket_deadline, ticket_time, write_rpc};

/// Select an offered GSSAPI identity only when it agrees with the explicit
/// service components. The returned protobuf contains no credential bytes.
pub fn select_kerberos_offer(frame: &[u8], protocol: &str, server: &str) -> Result<Vec<u8>> {
    if frame.len() > 64 * 1024 {
        return Err(Failure::Limit(LimitReason::ProtocolInput));
    }
    let fields = Message(frame);
    let mut budget = Budget::default();
    fields.verify(&[1, 2, 3, 4], &[4], false, &mut budget)?;
    if fields.uint(1)?.is_some_and(|value| value != 0)
        || fields.need_uint(2)? != 1
        || fields.bytes(3)?.is_some_and(|token| !token.is_empty())
    {
        return Err(Failure::Protocol);
    }
    let mut selected = None;
    let mut count = 0;
    for field in fields.iter() {
        let field = field?;
        if field.tag != 4 {
            continue;
        }
        count += 1;
        if count > 8 {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let Value::Bytes(raw) = field.value else {
            return Err(Failure::Protocol);
        };
        let auth = Message(raw);
        auth.verify(&[1, 2, 3, 4, 5], &[], false, &mut budget)?;
        let method = proto::text(auth.need_bytes(1)?, 64, &mut budget)?;
        let mechanism = proto::text(auth.need_bytes(2)?, 64, &mut budget)?;
        let offered_protocol = auth
            .bytes(3)?
            .map(|value| proto::text(value, 255, &mut budget))
            .transpose()?;
        let offered_server = auth
            .bytes(4)?
            .map(|value| proto::text(value, 255, &mut budget))
            .transpose()?;
        let challenge = auth.bytes(5)?;
        if let Some(value) = challenge {
            budget.leaf(value, 64 * 1024)?;
        }
        if method == "KERBEROS" && mechanism == "GSSAPI" {
            if selected.is_some()
                || offered_protocol != Some(protocol)
                || offered_server != Some(server)
                || challenge.is_some_and(|value| !value.is_empty())
            {
                return Err(Failure::Protocol);
            }
            let mut choice = Builder::new();
            choice.text(1, method)?;
            choice.text(2, mechanism)?;
            choice.text(3, protocol)?;
            choice.text(4, server)?;
            selected = Some(choice.finish());
        }
    }
    selected.ok_or(Failure::UnsupportedConfiguration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_only_an_explicit_matching_gssapi_identity() {
        let mut auth = Builder::new();
        auth.text(1, "KERBEROS").unwrap();
        auth.text(2, "GSSAPI").unwrap();
        auth.text(3, "hdfs").unwrap();
        auth.text(4, "nn.example.test").unwrap();
        let authentication = auth.finish();
        let mut frame = Builder::new();
        frame.uint(2, 1).unwrap();
        frame.bytes(4, &authentication).unwrap();
        let frame = frame.finish();
        assert_eq!(
            select_kerberos_offer(&frame, "hdfs", "nn.example.test").unwrap(),
            authentication
        );
        assert_eq!(
            select_kerberos_offer(&frame, "hdfs", "other.example.test"),
            Err(Failure::Protocol)
        );
    }
}
