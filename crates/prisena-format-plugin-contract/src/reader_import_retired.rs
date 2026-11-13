//! Fixed native prepartition Open work retirement. The original registered
//! producer actually joined, or the owning scheduler proved no producer was
//! ever registered and destroyed its original unlaunched queue/control owner.
//! Decoding creates no payment/refund or proof of source/value retirement. After partition admission use the complete
//! ReaderWorkRetired correlation instead. Never send either from terminal/ACK.

use crate::grpc::valid_wire_id;

const ID_BYTES: usize = 128;
const ID_FIELD_BYTES: usize = 1 + ID_BYTES;
const MAGIC: &[u8; 8] = b"PRRIMP01";
pub const IMPORT_WORK_RETIRED_BYTES: usize = 4 + 8 + 2 + 2 + 16 + 3 * ID_FIELD_BYTES + 32 + 8;
const _: () =
    assert!(IMPORT_WORK_RETIRED_BYTES <= crate::reader_grant::MAX_PENDING_DESCRIPTOR_BYTES);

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
pub struct OpenImportWorkRetired<'a> {
    pub job: &'a str,
    pub worker_epoch: &'a str,
    pub source_reference: &'a str,
    pub pregrant_nonce: [u8; 32],
}
impl<'a> OpenImportWorkRetired<'a> {
    pub fn encode(&self, output: &mut [u8; IMPORT_WORK_RETIRED_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        output.fill(0);
        output[..4].copy_from_slice(&((IMPORT_WORK_RETIRED_BYTES - 4) as u32).to_be_bytes());
        output[4..12].copy_from_slice(MAGIC);
        output[12..14].copy_from_slice(&1u16.to_be_bytes());
        output[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        let mut position = 32;
        for id in [self.job, self.worker_epoch, self.source_reference] {
            output[position] = id.len() as u8;
            output[position + 1..position + 1 + id.len()].copy_from_slice(id.as_bytes());
            position += ID_FIELD_BYTES;
        }
        output[position..position + 32].copy_from_slice(&self.pregrant_nonce);
        Ok(())
    }
    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let input: &'a [u8; IMPORT_WORK_RETIRED_BYTES] =
            input.try_into().map_err(|_| Error::Frame)?;
        if u32::from_be_bytes(input[..4].try_into().map_err(|_| Error::Frame)?) as usize
            != IMPORT_WORK_RETIRED_BYTES - 4
            || &input[4..12] != MAGIC
            || input[12..14] != 1u16.to_be_bytes()
            || input[14..16] != [0; 2]
            || input[IMPORT_WORK_RETIRED_BYTES - 8..] != [0; 8]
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
        let pregrant_nonce = input[position..position + 32]
            .try_into()
            .map_err(|_| Error::Nonce)?;
        let retired = Self {
            job,
            worker_epoch,
            source_reference,
            pregrant_nonce,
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
        if self.pregrant_nonce == [0; 32] {
            return Err(Error::Nonce);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_original_identity_round_trips_without_a_partition_or_deadline() {
        let retired = OpenImportWorkRetired {
            job: "job-1",
            worker_epoch: "worker-epoch",
            source_reference: "source-1",
            pregrant_nonce: [7; 32],
        };
        let mut frame = [0; IMPORT_WORK_RETIRED_BYTES];
        retired.encode(&mut frame).unwrap();
        assert_eq!(OpenImportWorkRetired::decode(&frame).unwrap(), retired);
        for len in 0..IMPORT_WORK_RETIRED_BYTES {
            assert!(OpenImportWorkRetired::decode(&frame[..len]).is_err());
        }
        for index in [0, 4, 12, 14, 16, IMPORT_WORK_RETIRED_BYTES - 1] {
            let mut changed = frame;
            changed[index] ^= 1;
            assert!(OpenImportWorkRetired::decode(&changed).is_err());
        }
        frame[32 + 1 + retired.job.len()] = 1;
        assert!(OpenImportWorkRetired::decode(&frame).is_err());
    }
    #[test]
    fn malformed_ids_nonce_and_nonzero_padding_refuse() {
        let mut frame = [0; IMPORT_WORK_RETIRED_BYTES];
        let mut retired = OpenImportWorkRetired {
            job: "",
            worker_epoch: "epoch",
            source_reference: "source",
            pregrant_nonce: [7; 32],
        };
        assert!(retired.encode(&mut frame).is_err());
        retired.job = "job";
        retired.pregrant_nonce = [0; 32];
        assert_eq!(retired.encode(&mut frame), Err(Error::Nonce));
        retired.pregrant_nonce = [7; 32];
        retired.encode(&mut frame).unwrap();
        frame[32] = 129;
        assert!(OpenImportWorkRetired::decode(&frame).is_err());
    }
}
