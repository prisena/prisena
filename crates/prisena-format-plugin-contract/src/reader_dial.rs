//! Private FD 205 dial control after the original Reader Grant. Decoding
//! checks wire shape only. The actual peers separately validate their inherited
//! lane, original binding, request order, live attempts and received rights.
use sha2::{Digest, Sha256};

pub const FRAME_BYTES: usize = 80;
/// Initial and configured receive/send capacities each fit this bound.
/// Their four simultaneous ceilings fit the existing 2 MiB socket share.
pub const SOCKET_DIRECTION_BYTES: u32 = 512 * 1024;
const MAGIC: &[u8; 8] = b"PRHDDL01";
const VERSION: u16 = 1;
const BODY_LENGTH: u32 = FRAME_BYTES as u32 - 4;

const DIAL: u8 = 1;
const RETIRE: u8 = 2;
const CONNECTED: u8 = 3;
const RETIRED: u8 = 4;
const REFUSED: u8 = 5;

/// Correlate the verified immutable bootstrap and accepted Grant supply nonce.
/// Zero is an invalid binding and is returned for incomplete inputs.
pub fn binding(bootstrap_digest: [u8; 32], supply_nonce: [u8; 32]) -> [u8; 32] {
    if bootstrap_digest == [0; 32] || supply_nonce == [0; 32] {
        return [0; 32];
    }
    let mut digest = Sha256::new();
    digest.update(b"prisena/hdfs-reader-dial-binding/v1\0");
    digest.update(bootstrap_digest);
    digest.update(supply_nonce);
    digest.finalize().into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Phase {
    NameNode = 1,
    DataNode = 2,
    FinalNameNode = 3,
    ProbeNameNode = 4,
    ProbeDataNode = 5,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    /// NameNode roles use zero. DataNode uses the original mapping ordinal.
    Dial { phase: Phase, ordinal: u8 },
    /// The sequence of the earlier Dial whose physical right has retired.
    Retire { attempt: u64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub sequence: u64,
    pub binding: [u8; 32],
    pub command: Command,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// The actual reply must carry exactly one connected TCP right.
    Connected,
    Retired,
    Refused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reply {
    pub sequence: u64,
    pub binding: [u8; 32],
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Kind,
    Reserved,
    Binding,
    Sequence,
    Phase,
    Ordinal,
    Attempt,
}

impl Request {
    fn validate(&self) -> Result<(), Error> {
        validate_identity(self.sequence, &self.binding)?;
        match self.command {
            Command::Dial {
                phase: Phase::DataNode | Phase::ProbeDataNode,
                ordinal,
            } if usize::from(ordinal) >= crate::hdfs_reader::MAX_ENDPOINTS - 1 => {
                Err(Error::Ordinal)
            }
            Command::Dial {
                phase: Phase::NameNode | Phase::FinalNameNode | Phase::ProbeNameNode,
                ordinal,
            } if ordinal != 0 => Err(Error::Ordinal),
            Command::Retire { attempt } if attempt == 0 || attempt >= self.sequence => {
                Err(Error::Attempt)
            }
            _ => Ok(()),
        }
    }

    pub fn encode(&self, out: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        let kind = match self.command {
            Command::Dial { .. } => DIAL,
            Command::Retire { .. } => RETIRE,
        };
        encode_header(out, kind, self.sequence, &self.binding)?;
        match self.command {
            Command::Dial { phase, ordinal } => {
                out[15] = phase as u8;
                out[72] = ordinal;
            }
            Command::Retire { attempt } => {
                out[72..80].copy_from_slice(&attempt.to_be_bytes());
            }
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let (bytes, sequence, binding) = decode_header(bytes)?;
        let command = match bytes[14] {
            DIAL => {
                if bytes[73..80] != [0; 7] {
                    return Err(Error::Reserved);
                }
                let phase = match bytes[15] {
                    1 => Phase::NameNode,
                    2 => Phase::DataNode,
                    3 => Phase::FinalNameNode,
                    4 => Phase::ProbeNameNode,
                    5 => Phase::ProbeDataNode,
                    _ => return Err(Error::Phase),
                };
                Command::Dial {
                    phase,
                    ordinal: bytes[72],
                }
            }
            RETIRE => {
                if bytes[15] != 0 {
                    return Err(Error::Reserved);
                }
                let attempt =
                    u64::from_be_bytes(bytes[72..80].try_into().map_err(|_| Error::Frame)?);
                Command::Retire { attempt }
            }
            _ => return Err(Error::Kind),
        };
        let request = Self {
            sequence,
            binding,
            command,
        };
        request.validate()?;
        Ok(request)
    }
}

impl Reply {
    pub fn encode(&self, out: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        validate_identity(self.sequence, &self.binding)?;
        let kind = match self.outcome {
            Outcome::Connected => CONNECTED,
            Outcome::Retired => RETIRED,
            Outcome::Refused => REFUSED,
        };
        encode_header(out, kind, self.sequence, &self.binding)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let (bytes, sequence, binding) = decode_header(bytes)?;
        let outcome = match bytes[14] {
            CONNECTED => Outcome::Connected,
            RETIRED => Outcome::Retired,
            REFUSED => Outcome::Refused,
            _ => return Err(Error::Kind),
        };
        if bytes[15] != 0 || bytes[72..80] != [0; 8] {
            return Err(Error::Reserved);
        }
        validate_identity(sequence, &binding)?;
        Ok(Self {
            sequence,
            binding,
            outcome,
        })
    }
}

fn validate_identity(sequence: u64, binding: &[u8; 32]) -> Result<(), Error> {
    if sequence == 0 {
        return Err(Error::Sequence);
    }
    if binding == &[0; 32] {
        return Err(Error::Binding);
    }
    Ok(())
}

// Shared fixed header. Byte 15 is the Dial phase or zero. Bytes 72..80 hold
// the Dial ordinal and seven zero bytes, the Retire attempt, or eight zeros.
fn encode_header(
    out: &mut [u8; FRAME_BYTES],
    kind: u8,
    sequence: u64,
    binding: &[u8; 32],
) -> Result<(), Error> {
    if crate::BUILD_ID.len() != 16 {
        return Err(Error::Build);
    }
    out.fill(0);
    out[..4].copy_from_slice(&BODY_LENGTH.to_be_bytes());
    out[4..12].copy_from_slice(MAGIC);
    out[12..14].copy_from_slice(&VERSION.to_be_bytes());
    out[14] = kind;
    out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
    out[32..64].copy_from_slice(binding);
    out[64..72].copy_from_slice(&sequence.to_be_bytes());
    Ok(())
}

fn decode_header(bytes: &[u8]) -> Result<(&[u8; FRAME_BYTES], u64, [u8; 32]), Error> {
    let bytes: &[u8; FRAME_BYTES] = bytes.try_into().map_err(|_| Error::Frame)?;
    if bytes[..4] != BODY_LENGTH.to_be_bytes() || &bytes[4..12] != MAGIC {
        return Err(Error::Frame);
    }
    if bytes[12..14] != VERSION.to_be_bytes() {
        return Err(Error::Version);
    }
    if &bytes[16..32] != crate::BUILD_ID.as_bytes() {
        return Err(Error::Build);
    }
    let binding = bytes[32..64].try_into().map_err(|_| Error::Frame)?;
    let sequence = u64::from_be_bytes(bytes[64..72].try_into().map_err(|_| Error::Frame)?);
    Ok((bytes, sequence, binding))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(command: Command) -> Request {
        Request {
            sequence: 9,
            binding: binding([1; 32], [2; 32]),
            command,
        }
    }

    fn dial() -> Request {
        request(Command::Dial {
            phase: Phase::DataNode,
            ordinal: 63,
        })
    }

    #[test]
    fn binding_requires_and_distinguishes_both_original_inputs() {
        let original = binding([1; 32], [2; 32]);
        assert_ne!(original, [0; 32]);
        assert_ne!(original, binding([3; 32], [2; 32]));
        assert_ne!(original, binding([1; 32], [3; 32]));
        assert_ne!(original, binding([2; 32], [1; 32]));
        assert_eq!(binding([0; 32], [2; 32]), [0; 32]);
        assert_eq!(binding([1; 32], [0; 32]), [0; 32]);
    }

    #[test]
    fn every_canonical_command_and_outcome_round_trips() {
        let mut bytes = [0xff; FRAME_BYTES];
        for command in [
            Command::Dial {
                phase: Phase::NameNode,
                ordinal: 0,
            },
            Command::Dial {
                phase: Phase::DataNode,
                ordinal: 0,
            },
            dial().command,
            Command::Dial {
                phase: Phase::FinalNameNode,
                ordinal: 0,
            },
            Command::Dial {
                phase: Phase::ProbeNameNode,
                ordinal: 0,
            },
            Command::Dial {
                phase: Phase::ProbeDataNode,
                ordinal: 63,
            },
            Command::Retire { attempt: 8 },
        ] {
            let value = request(command);
            value.encode(&mut bytes).unwrap();
            assert_eq!(Request::decode(&bytes), Ok(value));
            assert_eq!(Reply::decode(&bytes), Err(Error::Kind));
        }
        for outcome in [Outcome::Connected, Outcome::Retired, Outcome::Refused] {
            let value = Reply {
                sequence: 9,
                binding: dial().binding,
                outcome,
            };
            value.encode(&mut bytes).unwrap();
            assert_eq!(Reply::decode(&bytes), Ok(value));
            assert_eq!(Request::decode(&bytes), Err(Error::Kind));
        }
    }

    #[test]
    fn request_refuses_bad_frame_and_noncanonical_fields() {
        let mut bytes = [0; FRAME_BYTES];
        dial().encode(&mut bytes).unwrap();
        assert_eq!(
            Request::decode(&bytes[..FRAME_BYTES - 1]),
            Err(Error::Frame)
        );
        for (offset, replacement, expected) in [
            (3, 0, Error::Frame),
            (4, b'X', Error::Frame),
            (13, 2, Error::Version),
            (14, 0, Error::Kind),
            (15, 6, Error::Phase),
            (16, b'X', Error::Build),
            (71, 0, Error::Sequence),
            (72, 64, Error::Ordinal),
            (79, 1, Error::Reserved),
        ] {
            let mut wrong = bytes;
            wrong[offset] = replacement;
            assert_eq!(Request::decode(&wrong), Err(expected));
        }
        bytes[32..64].fill(0);
        assert_eq!(Request::decode(&bytes), Err(Error::Binding));
    }

    #[test]
    fn invalid_role_ordinals_and_retire_sequences_refuse_before_encoding() {
        let mut bytes = [0xff; FRAME_BYTES];
        for (command, expected) in [
            (
                Command::Dial {
                    phase: Phase::NameNode,
                    ordinal: 1,
                },
                Error::Ordinal,
            ),
            (
                Command::Dial {
                    phase: Phase::FinalNameNode,
                    ordinal: 1,
                },
                Error::Ordinal,
            ),
            (
                Command::Dial {
                    phase: Phase::ProbeNameNode,
                    ordinal: 1,
                },
                Error::Ordinal,
            ),
            (
                Command::Dial {
                    phase: Phase::ProbeDataNode,
                    ordinal: 64,
                },
                Error::Ordinal,
            ),
            (Command::Retire { attempt: 0 }, Error::Attempt),
            (Command::Retire { attempt: 9 }, Error::Attempt),
            (Command::Retire { attempt: 10 }, Error::Attempt),
        ] {
            assert_eq!(request(command).encode(&mut bytes), Err(expected));
            assert_eq!(bytes, [0xff; FRAME_BYTES]);
        }
        request(Command::Retire { attempt: 8 })
            .encode(&mut bytes)
            .unwrap();
        let mut reserved = bytes;
        reserved[15] = 1;
        assert_eq!(Request::decode(&reserved), Err(Error::Reserved));
        bytes[79] = 9;
        assert_eq!(Request::decode(&bytes), Err(Error::Attempt));
    }

    #[test]
    fn reply_requires_valid_identity_and_zero_command_fields() {
        let mut bytes = [0xff; FRAME_BYTES];
        let mut reply = Reply {
            sequence: 9,
            binding: dial().binding,
            outcome: Outcome::Connected,
        };
        reply.encode(&mut bytes).unwrap();
        for offset in [15, 72, 79] {
            let mut wrong = bytes;
            wrong[offset] = 1;
            assert_eq!(Reply::decode(&wrong), Err(Error::Reserved));
        }
        bytes[71] = 0;
        assert_eq!(Reply::decode(&bytes), Err(Error::Sequence));
        reply.binding = [0; 32];
        assert_eq!(reply.encode(&mut bytes), Err(Error::Binding));
    }
}
