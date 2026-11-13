//! Proposed fixed Worker-to-Host control-retirement notice on the reverse
//! existing descriptor lane. This is not a descriptor delivery or a Job event.
//! Only actual final writer/control destruction may produce it; decoding IDs
//! never creates payment, authority, source/values retirement or local cleanup.
//! Native CR and actual source/transport qualification remain separate gates.

use crate::grpc::valid_wire_id;

const ID_BYTES: usize = 128;
const ID_FIELD_BYTES: usize = 1 + ID_BYTES;
const MAGIC: &[u8; 8] = b"PRRCTL01";
pub const CONTROL_RETIRED_BYTES: usize = 4 + 8 + 2 + 2 + 16 + 3 * ID_FIELD_BYTES + 3 * 32 + 8;
const _: () = assert!(CONTROL_RETIRED_BYTES <= crate::reader_grant::MAX_PENDING_DESCRIPTOR_BYTES);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Identity,
    Nonce,
}

/// Borrow actual immutable runtime identities, never IDs copied from a later
/// partition or FD grant. The pregrant nonce belongs to the original Host
/// preSubmit custody, fixed before its metadata FD and Submit leave the Host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControlRetired<'a> {
    pub job: &'a str,
    pub worker_epoch: &'a str,
    pub source_reference: &'a str,
    pub pregrant_nonce: [u8; 32],
    pub source_readiness: [u8; 32],
    pub release_nonce: [u8; 32],
}
impl<'a> ControlRetired<'a> {
    pub fn encode(&self, output: &mut [u8; CONTROL_RETIRED_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        output.fill(0);
        output[..4].copy_from_slice(&((CONTROL_RETIRED_BYTES - 4) as u32).to_be_bytes());
        output[4..12].copy_from_slice(MAGIC);
        output[12..14].copy_from_slice(&1u16.to_be_bytes());
        output[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        let mut position = 32;
        for id in [self.job, self.worker_epoch, self.source_reference] {
            output[position] = id.len() as u8;
            output[position + 1..position + 1 + id.len()].copy_from_slice(id.as_bytes());
            position += ID_FIELD_BYTES;
        }
        for nonce in [
            self.pregrant_nonce,
            self.source_readiness,
            self.release_nonce,
        ] {
            output[position..position + 32].copy_from_slice(&nonce);
            position += 32;
        }
        Ok(())
    }
    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let input: &'a [u8; CONTROL_RETIRED_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if u32::from_be_bytes(input[..4].try_into().map_err(|_| Error::Frame)?) as usize
            != CONTROL_RETIRED_BYTES - 4
            || &input[4..12] != MAGIC
            || input[12..14] != 1u16.to_be_bytes()
            || input[14..16] != [0; 2]
            || input[CONTROL_RETIRED_BYTES - 8..] != [0; 8]
        {
            return Err(Error::Frame);
        }
        if &input[16..32] != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let mut position = 32;
        let mut id = || -> Result<&'a str, Error> {
            let len = input[position] as usize;
            if len == 0
                || len > ID_BYTES
                || input[position + 1 + len..position + ID_FIELD_BYTES]
                    .iter()
                    .any(|value| *value != 0)
            {
                return Err(Error::Identity);
            }
            let text = std::str::from_utf8(&input[position + 1..position + 1 + len])
                .map_err(|_| Error::Identity)?;
            position += ID_FIELD_BYTES;
            if valid_wire_id(text, ID_BYTES) {
                Ok(text)
            } else {
                Err(Error::Identity)
            }
        };
        let job = id()?;
        let worker_epoch = id()?;
        let source_reference = id()?;
        let mut nonce = || -> Result<[u8; 32], Error> {
            let nonce = input[position..position + 32]
                .try_into()
                .map_err(|_| Error::Nonce)?;
            position += 32;
            Ok(nonce)
        };
        let pregrant_nonce = nonce()?;
        let source_readiness = nonce()?;
        let release_nonce = nonce()?;
        let retired = Self {
            job,
            worker_epoch,
            source_reference,
            pregrant_nonce,
            source_readiness,
            release_nonce,
        };
        retired.validate()?;
        Ok(retired)
    }
    fn validate(&self) -> Result<(), Error> {
        if [self.job, self.worker_epoch, self.source_reference]
            .iter()
            .any(|id| !valid_wire_id(id, ID_BYTES))
        {
            return Err(Error::Identity);
        }
        if [
            self.pregrant_nonce,
            self.source_readiness,
            self.release_nonce,
        ]
        .contains(&[0; 32])
        {
            return Err(Error::Nonce);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn notice() -> ControlRetired<'static> {
        ControlRetired {
            job: "job-original",
            worker_epoch: "epoch-original",
            source_reference: "source-original",
            pregrant_nonce: [1; 32],
            source_readiness: [2; 32],
            release_nonce: [3; 32],
        }
    }
    #[test]
    fn fixed_notice_round_trips_actual_original_tuple_without_amount_or_deadline() {
        assert_eq!(CONTROL_RETIRED_BYTES, 523);
        let original = notice();
        let mut bytes = [0; CONTROL_RETIRED_BYTES];
        original.encode(&mut bytes).unwrap();
        assert_eq!(ControlRetired::decode(&bytes).unwrap(), original);
        for len in 0..CONTROL_RETIRED_BYTES {
            assert!(ControlRetired::decode(&bytes[..len]).is_err());
        }
        for position in [0, 4, 12, 14, 16, CONTROL_RETIRED_BYTES - 1] {
            let mut changed = bytes;
            changed[position] ^= 1;
            assert!(ControlRetired::decode(&changed).is_err());
        }
        assert!(crate::reader_import_retired::OpenImportWorkRetired::decode(&bytes).is_err());
    }
    #[test]
    fn malformed_ids_nonce_or_nonzero_unused_padding_refuse() {
        let mut original = notice();
        let mut bytes = [0; CONTROL_RETIRED_BYTES];
        original.job = "";
        assert_eq!(original.encode(&mut bytes), Err(Error::Identity));
        original = notice();
        original.pregrant_nonce = [0; 32];
        assert_eq!(original.encode(&mut bytes), Err(Error::Nonce));
        original = notice();
        original.source_readiness = [0; 32];
        assert_eq!(original.encode(&mut bytes), Err(Error::Nonce));
        original = notice();
        original.release_nonce = [0; 32];
        assert_eq!(original.encode(&mut bytes), Err(Error::Nonce));
        original = notice();
        original.encode(&mut bytes).unwrap();
        bytes[32 + 1 + original.job.len()] = 1;
        assert_eq!(ControlRetired::decode(&bytes), Err(Error::Identity));
    }
}
