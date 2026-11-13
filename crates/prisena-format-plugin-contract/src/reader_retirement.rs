//! Exact private reverse descriptor-lane retirement protocol (ADR-0255).
//! Decoding is descriptive. Only independently bound native subscriptions can
//! mint Host retirement evidence; no amount, account or authority is encoded.
use crate::grpc::valid_wire_id;

const ID_BYTES: usize = 128;
const ID_FIELD_BYTES: usize = 1 + ID_BYTES;
pub const PAYLOAD_BYTES: usize = crate::reader_partition::WORK_RETIRED_BYTES;
pub const RETIREMENT_FRAME_BYTES: usize = 36 + 3 * ID_FIELD_BYTES + 2 * 32 + 2 + PAYLOAD_BYTES + 7;
const _: () = assert!(RETIREMENT_FRAME_BYTES == 1024);
const _: () = assert!(PAYLOAD_BYTES == 528);
const MAGIC: &[u8; 8] = b"PRRRET01";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Role {
    SourceRoot = 1,
    OpenImport = 2,
    Format = 3,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    SourceReleased = 3,
    ValuesReleased = 4,
    WorkRetired = 5,
    ImportWorkRetired = 6,
    ControlRetired = 7,
    NoAcceptedJobRetired = 8,
    /// Physical bootstrap VALUES/backings/shells retired, independently of WORK.
    BootstrapValuesRetired = 9,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobBinding<'a> {
    Accepted(&'a str),
    NoAcceptedJob,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportEnd {
    Joined,
    NeverRegisteredDestroyed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Build,
    Identity,
    Nonce,
    Role,
    Kind,
    Ordinal,
    Payload,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Message<'a> {
    pub role: Role,
    pub kind: Kind,
    pub ordinal: u8,
    pub job: JobBinding<'a>,
    pub worker_epoch: &'a str,
    pub source_reference: &'a str,
    pub pregrant_nonce: [u8; 32],
    pub role_nonce: [u8; 32],
    pub payload: &'a [u8],
}
impl Message<'_> {
    pub fn encode(&self, output: &mut [u8; RETIREMENT_FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        output.fill(0);
        output[..4].copy_from_slice(&((RETIREMENT_FRAME_BYTES - 4) as u32).to_be_bytes());
        output[4..12].copy_from_slice(MAGIC);
        output[12..14].copy_from_slice(&1u16.to_be_bytes());
        output[14] = self.role as u8;
        output[15] = self.kind as u8;
        output[16] = self.ordinal;
        output[17] = match self.job {
            JobBinding::Accepted(_) => 1,
            JobBinding::NoAcceptedJob => 2,
        };
        output[20..36].copy_from_slice(crate::BUILD_ID.as_bytes());
        let mut position = 36;
        for id in [
            match self.job {
                JobBinding::Accepted(job) => job,
                JobBinding::NoAcceptedJob => "",
            },
            self.worker_epoch,
            self.source_reference,
        ] {
            output[position] = id.len() as u8;
            output[position + 1..position + 1 + id.len()].copy_from_slice(id.as_bytes());
            position += ID_FIELD_BYTES;
        }
        output[position..position + 32].copy_from_slice(&self.pregrant_nonce);
        position += 32;
        output[position..position + 32].copy_from_slice(&self.role_nonce);
        position += 32;
        output[position..position + 2].copy_from_slice(&(self.payload.len() as u16).to_be_bytes());
        position += 2;
        output[position..position + self.payload.len()].copy_from_slice(self.payload);
        Ok(())
    }
    fn validate(&self) -> Result<(), Error> {
        if !valid_wire_id(self.worker_epoch, ID_BYTES)
            || !valid_wire_id(self.source_reference, ID_BYTES)
            || matches!(self.job, JobBinding::Accepted(job) if !valid_wire_id(job, ID_BYTES))
        {
            return Err(Error::Identity);
        }
        if self.pregrant_nonce == [0; 32] || self.role_nonce == [0; 32] {
            return Err(Error::Nonce);
        }
        let (extent, ordinal) = match (self.role, self.kind, self.job) {
            (Role::SourceRoot, Kind::SourceReleased, JobBinding::Accepted(_)) => (64, 1..=1),
            (Role::OpenImport, Kind::ImportWorkRetired, JobBinding::Accepted(_)) => (1, 1..=1),
            (Role::Format, Kind::WorkRetired | Kind::ValuesReleased, JobBinding::Accepted(_)) => {
                (PAYLOAD_BYTES, 1..=2)
            }
            (
                Role::SourceRoot | Role::OpenImport,
                Kind::NoAcceptedJobRetired,
                JobBinding::NoAcceptedJob,
            ) => (0, 1..=1),
            (Role::OpenImport, Kind::BootstrapValuesRetired, _) => (0, 2..=2),
            (Role::SourceRoot, Kind::ControlRetired, _) => (0, 2..=2),
            (Role::OpenImport, Kind::ControlRetired, _) => (0, 3..=3),
            (Role::Format, Kind::ControlRetired, JobBinding::Accepted(_)) => (0, 3..=3),
            _ => return Err(Error::Kind),
        };
        if !ordinal.contains(&self.ordinal) {
            return Err(Error::Ordinal);
        }
        if self.payload.len() != extent {
            return Err(Error::Payload);
        }
        if self.kind == Kind::SourceReleased {
            let (nonces, remainder) = self.payload.as_chunks::<32>();
            if !remainder.is_empty() || nonces.contains(&[0; 32]) {
                return Err(Error::Nonce);
            }
        }
        if self.kind == Kind::ImportWorkRetired && !matches!(self.payload, [1] | [2]) {
            return Err(Error::Payload);
        }
        Ok(())
    }
}
impl<'a> Message<'a> {
    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let input: &'a [u8; RETIREMENT_FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if u32::from_be_bytes(input[..4].try_into().map_err(|_| Error::Frame)?) as usize
            != RETIREMENT_FRAME_BYTES - 4
            || &input[4..12] != MAGIC
            || input[12..14] != 1u16.to_be_bytes()
            || input[18..20] != [0; 2]
            || input[RETIREMENT_FRAME_BYTES - 7..] != [0; 7]
        {
            return Err(Error::Frame);
        }
        if &input[20..36] != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let role = match input[14] {
            1 => Role::SourceRoot,
            2 => Role::OpenImport,
            3 => Role::Format,
            _ => return Err(Error::Role),
        };
        let kind = match input[15] {
            3 => Kind::SourceReleased,
            4 => Kind::ValuesReleased,
            5 => Kind::WorkRetired,
            6 => Kind::ImportWorkRetired,
            7 => Kind::ControlRetired,
            8 => Kind::NoAcceptedJobRetired,
            9 => Kind::BootstrapValuesRetired,
            _ => return Err(Error::Kind),
        };
        let mut position = 36;
        let mut id = |empty: bool| -> Result<&'a str, Error> {
            let length = input[position] as usize;
            if length > ID_BYTES
                || (!empty && length == 0)
                || input[position + 1 + length..position + ID_FIELD_BYTES]
                    .iter()
                    .any(|n| *n != 0)
            {
                return Err(Error::Identity);
            }
            let value = std::str::from_utf8(&input[position + 1..position + 1 + length])
                .map_err(|_| Error::Identity)?;
            position += ID_FIELD_BYTES;
            if !value.is_empty() && !valid_wire_id(value, ID_BYTES) {
                return Err(Error::Identity);
            }
            Ok(value)
        };
        let raw_job = id(input[17] == 2)?;
        let job = match input[17] {
            1 => JobBinding::Accepted(raw_job),
            2 if raw_job.is_empty() => JobBinding::NoAcceptedJob,
            _ => return Err(Error::Identity),
        };
        let worker_epoch = id(false)?;
        let source_reference = id(false)?;
        let pregrant_nonce = input[position..position + 32]
            .try_into()
            .map_err(|_| Error::Nonce)?;
        position += 32;
        let role_nonce = input[position..position + 32]
            .try_into()
            .map_err(|_| Error::Nonce)?;
        position += 32;
        let extent = u16::from_be_bytes(
            input[position..position + 2]
                .try_into()
                .map_err(|_| Error::Payload)?,
        ) as usize;
        position += 2;
        if extent > PAYLOAD_BYTES
            || input[position + extent..position + PAYLOAD_BYTES]
                .iter()
                .any(|n| *n != 0)
        {
            return Err(Error::Payload);
        }
        let value = Self {
            role,
            kind,
            ordinal: input[16],
            job,
            worker_epoch,
            source_reference,
            pregrant_nonce,
            role_nonce,
            payload: &input[position..position + extent],
        };
        value.validate()?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn message() -> Message<'static> {
        Message {
            role: Role::SourceRoot,
            kind: Kind::SourceReleased,
            ordinal: 1,
            job: JobBinding::Accepted("actual-job"),
            worker_epoch: "actual-epoch",
            source_reference: "original-source",
            pregrant_nonce: [1; 32],
            role_nonce: [2; 32],
            payload: &[3; 64],
        }
    }
    #[test]
    fn exact_one_kibibyte_frame_preserves_actual_tuple_and_rejects_every_truncated_extent() {
        assert_eq!(RETIREMENT_FRAME_BYTES, 1024);
        let original = message();
        let mut bytes = [0; RETIREMENT_FRAME_BYTES];
        original.encode(&mut bytes).unwrap();
        assert_eq!(Message::decode(&bytes).unwrap(), original);
        for extent in 0..RETIREMENT_FRAME_BYTES {
            assert!(Message::decode(&bytes[..extent]).is_err());
        }
        for offset in [0, 4, 12, 14, 15, 16, 17, 18, 20, 1023] {
            let mut wrong = bytes;
            wrong[offset] ^= 0x80;
            assert!(Message::decode(&wrong).is_err());
        }
        bytes[489 + 64] = 1;
        assert_eq!(Message::decode(&bytes), Err(Error::Payload));
    }
    #[test]
    fn role_binding_payload_and_original_nonces_are_not_interchangeable() {
        let mut bytes = [0; RETIREMENT_FRAME_BYTES];
        for case in 0..6 {
            let mut value = message();
            match case {
                0 => value.role = Role::Format,
                1 => value.ordinal = 2,
                2 => value.pregrant_nonce = [0; 32],
                3 => value.role_nonce = [0; 32],
                4 => value.job = JobBinding::NoAcceptedJob,
                _ => value.payload = &[0; 64],
            }
            assert!(value.encode(&mut bytes).is_err());
        }
        let value = Message {
            role: Role::OpenImport,
            kind: Kind::NoAcceptedJobRetired,
            ordinal: 1,
            job: JobBinding::NoAcceptedJob,
            payload: &[],
            ..message()
        };
        value.encode(&mut bytes).unwrap();
        assert_eq!(Message::decode(&bytes).unwrap(), value);
        let value = Message {
            kind: Kind::ControlRetired,
            ordinal: 3,
            ..value
        };
        value.encode(&mut bytes).unwrap();
        assert_eq!(Message::decode(&bytes).unwrap(), value);
    }
    #[test]
    fn bootstrap_values_fact_is_only_open_import_second_fact_and_never_control() {
        let mut bytes = [0; RETIREMENT_FRAME_BYTES];
        for job in [
            JobBinding::Accepted("actual-job"),
            JobBinding::NoAcceptedJob,
        ] {
            let value = Message {
                role: Role::OpenImport,
                kind: Kind::BootstrapValuesRetired,
                ordinal: 2,
                job,
                payload: &[],
                ..message()
            };
            value.encode(&mut bytes).unwrap();
            assert_eq!(Message::decode(&bytes).unwrap(), value);
            for role in [Role::SourceRoot, Role::Format] {
                assert!(Message { role, ..value }.encode(&mut bytes).is_err());
            }
            for ordinal in [0, 1, 3] {
                assert!(Message { ordinal, ..value }.encode(&mut bytes).is_err());
            }
            assert!(
                Message {
                    payload: &[1],
                    ..value
                }
                .encode(&mut bytes)
                .is_err()
            );
        }
    }
}
