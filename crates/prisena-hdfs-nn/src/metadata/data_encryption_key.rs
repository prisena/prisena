use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zeroize::Zeroizing;

use super::*;

const MAX_KEY_FIELD_BYTES: usize = 4_096;

/// A DataEncryptionKey received from the original NameNode operation.
pub struct DataEncryptionKey {
    origin: ObservationOrigin,
    key_id: i32,
    block_pool: String,
    nonce: Zeroizing<Vec<u8>>,
    secret: Zeroizing<Vec<u8>>,
    expiry_ms: u64,
    deadline: Instant,
}

/// Borrowed credential material for the DataNode handshake.
pub struct DataEncryptionKeyView<'a> {
    pub key_id: i32,
    pub block_pool: &'a str,
    pub nonce: &'a [u8],
    pub secret: &'a [u8],
    expiry_ms: u64,
    deadline: Instant,
}

impl DataEncryptionKeyView<'_> {
    pub fn check_live(&self) -> Result<()> {
        self.check_at(SystemTime::now(), Instant::now())
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    fn check_at(&self, wall: SystemTime, monotonic: Instant) -> Result<()> {
        if monotonic >= self.deadline {
            return Err(Failure::DataEncryptionKeyExpired);
        }
        remaining_at(self.expiry_ms, wall).map(|_| ())
    }
}

impl DataEncryptionKey {
    pub fn for_block<'a>(
        &'a self,
        file: &LocatedFile,
        operation: &Operation,
        block_pool: &str,
    ) -> Result<DataEncryptionKeyView<'a>> {
        operation.checkpoint()?;
        if !self.origin.matches(&file.origin.connection, operation)
            || !file.origin.operation.same_operation(operation.scope())
            || self.block_pool != block_pool
        {
            return Err(Failure::InvalidRequest);
        }
        let view = DataEncryptionKeyView {
            key_id: self.key_id,
            block_pool: &self.block_pool,
            nonce: &self.nonce,
            secret: &self.secret,
            expiry_ms: self.expiry_ms,
            deadline: self.deadline,
        };
        view.check_live()?;
        Ok(view)
    }
}

fn remaining_at(expiry_ms: u64, time: SystemTime) -> Result<Duration> {
    let now = time
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::DataEncryptionKeyExpired)?;
    Duration::from_millis(expiry_ms)
        .checked_sub(now)
        .filter(|remaining| !remaining.is_zero())
        .ok_or(Failure::DataEncryptionKeyExpired)
}

pub(crate) fn decode_data_encryption_key(
    raw: &[u8],
    origin: ObservationOrigin,
) -> Result<DataEncryptionKey> {
    let mut budget = Budget::default();
    let response = Message(raw);
    response.verify(&[1], &[], false, &mut budget)?;
    let key = Message(
        response
            .bytes(1)?
            .ok_or(Failure::DataEncryptionKeyRefused)?,
    );
    key.verify(&[1, 2, 3, 4, 5, 6], &[], false, &mut budget)?;
    let key_id = u32::try_from(key.need_uint(1)?).map_err(|_| Failure::Protocol)?;
    let block_pool = proto::text(key.need_bytes(2)?, MAX_TEXT, &mut budget)?;
    if block_pool.is_empty() || !block_pool.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Failure::Protocol);
    }
    let nonce = key.need_bytes(3)?;
    let secret = key.need_bytes(4)?;
    for field in [nonce, secret] {
        if field.is_empty() {
            return Err(Failure::Protocol);
        }
        budget.leaf(field, MAX_KEY_FIELD_BYTES)?;
    }
    let expiry_ms = key.need_uint(5)?;
    if expiry_ms == 0 || expiry_ms > i64::MAX as u64 {
        return Err(Failure::Protocol);
    }
    if let Some(algorithm) = key.bytes(6)? {
        let algorithm = proto::text(algorithm, MAX_TEXT, &mut budget)?;
        if !matches!(algorithm, "" | "3des") {
            return Err(Failure::UnsupportedDataProtection);
        }
    }
    let monotonic_now = Instant::now();
    let remaining = remaining_at(expiry_ms, SystemTime::now())?;
    let deadline = monotonic_now
        .checked_add(remaining)
        .ok_or(Failure::Protocol)?;
    Ok(DataEncryptionKey {
        origin,
        key_id: i32::from_ne_bytes(key_id.to_ne_bytes()),
        block_pool: block_pool.to_owned(),
        nonce: Zeroizing::new(nonce.to_vec()),
        secret: Zeroizing::new(secret.to_vec()),
        expiry_ms,
        deadline,
    })
}

#[cfg(test)]
mod tests {
    use prisena_hdfs_contract::{
        DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, MinimumProtectionV2,
        NameNodeInputV2,
    };

    use crate::{Cancellation, OperationLimits, proto::Builder};

    use super::*;

    fn origin() -> ObservationOrigin {
        let configuration = Arc::new(
            HdfsConnectionConfigV2::new(
                HdfsAuthenticationInputV2::Simple {
                    user_name: "reader",
                },
                &[NameNodeInputV2 {
                    endpoint: EndpointInput {
                        host: "localhost",
                        port: 8020,
                    },
                    service_principal: None,
                }],
                MinimumProtectionV2::FollowCluster,
                DataNodeAddressModeV2::Ip,
                None,
                &[],
            )
            .unwrap(),
        );
        let operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(5),
                logical_requests: 2,
                physical_attempts: 2,
                source_bytes: 0,
                wire_bytes: 32 * 1024,
            },
            Cancellation::default(),
        );
        ObservationOrigin::new(&configuration, &operation)
    }

    fn reply(secret: &[u8], expiry_ms: u64, algorithm: &[u8]) -> Vec<u8> {
        let mut key = Builder::new();
        key.uint(1, u64::from(u32::MAX)).unwrap();
        key.bytes(2, b"BP-test").unwrap();
        key.bytes(3, b"fixture-nonce").unwrap();
        key.bytes(4, secret).unwrap();
        key.uint(5, expiry_ms).unwrap();
        key.bytes(6, algorithm).unwrap();
        let mut reply = Builder::new();
        reply.bytes(1, &key.finish()).unwrap();
        reply.finish()
    }

    #[test]
    fn bounded_keys_keep_hadoops_signed_id_and_refuse_invalid_inputs() {
        let expires = (SystemTime::now() + Duration::from_secs(60))
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let valid = reply(b"fixture-key", expires, b"3des");
        let decoded = decode_data_encryption_key(&valid, origin()).unwrap();
        assert_eq!(decoded.key_id, -1);
        assert_eq!(decoded.block_pool, "BP-test");
        assert!(matches!(
            decode_data_encryption_key(&[], origin()),
            Err(Failure::DataEncryptionKeyRefused)
        ));
        assert!(matches!(
            decode_data_encryption_key(&reply(b"fixture-key", 1, b"3des"), origin()),
            Err(Failure::DataEncryptionKeyExpired)
        ));
        assert!(matches!(
            decode_data_encryption_key(&reply(b"fixture-key", expires, b"rc4"), origin()),
            Err(Failure::UnsupportedDataProtection)
        ));
        assert!(matches!(
            decode_data_encryption_key(
                &reply(&[0; MAX_KEY_FIELD_BYTES + 1], expires, b"3des"),
                origin()
            ),
            Err(Failure::Limit(LimitReason::ProtocolInput))
        ));
    }

    #[test]
    fn expiry_is_a_strict_wall_clock_boundary() {
        let before = UNIX_EPOCH + Duration::from_micros(999);
        assert_eq!(remaining_at(1, before), Ok(Duration::from_micros(1)));
        assert_eq!(
            remaining_at(1, UNIX_EPOCH + Duration::from_millis(1)),
            Err(Failure::DataEncryptionKeyExpired)
        );
    }

    #[test]
    fn an_earlier_wall_time_cannot_extend_the_owned_deadline() {
        let deadline = Instant::now() + Duration::from_secs(1);
        let view = DataEncryptionKeyView {
            key_id: 1,
            block_pool: "BP-test",
            nonce: b"fixture",
            secret: b"secret",
            expiry_ms: 10_000,
            deadline,
        };
        let earlier_wall = UNIX_EPOCH + Duration::from_millis(1);
        assert_eq!(view.deadline(), deadline);
        assert_eq!(
            view.check_at(earlier_wall, deadline),
            Err(Failure::DataEncryptionKeyExpired)
        );
    }
}
