//! Private fixed-width diagnostic wire. No strings, authority, or descriptor payloads.
pub const MAX_PACKET: usize = 2048;
pub const HEADER: usize = 32;
pub const RECORD_BYTES: usize = 48;
pub const MAX_RECORDS: usize = (MAX_PACKET - HEADER) / RECORD_BYTES;
pub const MAX_LEASE_MS: u32 = 610_000;
// Bit zero denotes incomplete observation. The mutually exclusive terminal
// bits carry the actual committed outcome, independent of preparation success.
pub const FAILED: u8 = 2;
pub const CANCELED: u8 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Begin = 1,
    Stop = 2,
    Ready = 3,
    Records = 4,
    Probe = 5,
    Clock = 6,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum Stage {
    Sandbox = 1,
    Hello = 2,
    Lanes = 3,
    Job = 4,
    Queue = 5,
    OpenSource = 6,
    OpenRead = 7,
    OpenDecode = 8,
    OpenCapture = 9,
    OpenDocument = 10,
    QueryPlan = 11,
    QueryExecute = 12,
    QueryEncode = 13,
    QueryMetrics = 14,
    QueryReservation = 15,
    CohortReservation = 16,
    Spill = 17,
    SpillRows = 18,
    Finalize = 19,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Edge {
    Begin = 1,
    End = 2,
    Summary = 3,
    Partial = 4,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum QueueReason {
    ClassLimit = 1,
    ExecutionPermit = 2,
    WeightedUnits = 3,
    MemoryOvercommit = 4,
    WindowRotation = 5,
    ProtectedHead = 6,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Record {
    pub job: u64,
    pub scope: u64,
    pub tick: u64,
    pub value: u64,
    pub auxiliary: u64,
    pub stage: Stage,
    pub edge: Edge,
    pub flags: u8,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Packet {
    pub kind: Kind,
    pub generation: u64,
    pub sequence: u64,
    pub dropped: u32,
    pub lease_ms: u32,
    pub records: Vec<Record>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidPacket;

impl Record {
    /// Whether `encode` accepts this record in a `kind` packet; a producer can
    /// refuse one invalid record without spoiling the batch it would join.
    pub fn valid(self, kind: Kind) -> bool {
        const MAX_COUNT: u64 = 9_007_199_254_740_991;
        if matches!(kind, Kind::Probe | Kind::Clock) {
            return self.job == 0
                && self.scope == 0
                && self.stage == Stage::Lanes
                && self.edge == Edge::Summary
                && self.flags == 0
                && self.tick > 0
                && (kind != Kind::Probe || (self.value == 0 && self.auxiliary == 0));
        }
        if kind != Kind::Records
            || self.flags & !7 != 0
            || self.flags & 6 == 6
            || (self.flags & 6 != 0 && self.edge != Edge::End)
            || self.tick == 0
        {
            return false;
        }
        if self.job == 0 && !matches!(self.stage, Stage::Sandbox | Stage::Hello | Stage::Lanes) {
            return false;
        }
        match self.edge {
            Edge::Begin | Edge::End => {
                self.scope > 0
                    && self.scope <= MAX_COUNT
                    && self.value == 0
                    && self.auxiliary == 0
                    && !matches!(
                        self.stage,
                        Stage::OpenRead
                            | Stage::OpenDecode
                            | Stage::QueryReservation
                            | Stage::CohortReservation
                            | Stage::Spill
                            | Stage::SpillRows
                    )
            }
            Edge::Summary => {
                self.scope == 0
                    && match self.stage {
                        Stage::Queue => (1..=6).contains(&self.value) && self.auxiliary == 0,
                        Stage::OpenRead | Stage::OpenDecode => {
                            self.value <= 3_600_000_000 && self.auxiliary == 0
                        }
                        Stage::QueryReservation | Stage::CohortReservation | Stage::SpillRows => {
                            self.value <= MAX_COUNT && self.auxiliary == 0
                        }
                        Stage::Spill => self.value <= MAX_COUNT && self.auxiliary <= MAX_COUNT,
                        _ => false,
                    }
            }
            Edge::Partial => {
                self.stage == Stage::Spill
                    && self.scope == 0
                    && self.value == 0
                    && self.auxiliary == 0
                    && self.flags == 1
            }
        }
    }
}
impl Packet {
    pub fn encode(&self, output: &mut [u8; MAX_PACKET]) -> Result<usize, InvalidPacket> {
        if self.records.len() > MAX_RECORDS
            || self.generation == 0
            || self.sequence == 0
            || self.lease_ms > MAX_LEASE_MS
            || (self.kind == Kind::Begin && self.lease_ms == 0)
            || (matches!(self.kind, Kind::Probe | Kind::Clock) && self.records.len() != 1)
            || (self.kind == Kind::Records && self.records.is_empty())
            || self.records.iter().any(|r| !r.valid(self.kind))
            || (self.kind != Kind::Begin && self.lease_ms != 0)
            || matches!(self.kind, Kind::Begin | Kind::Stop | Kind::Ready)
                && !self.records.is_empty()
        {
            return Err(InvalidPacket);
        }
        output.fill(0);
        output[..4].copy_from_slice(b"PSD1");
        output[4] = self.kind as u8;
        output[5] = self.records.len() as u8;
        output[8..16].copy_from_slice(&self.generation.to_le_bytes());
        output[16..24].copy_from_slice(&self.sequence.to_le_bytes());
        output[24..28].copy_from_slice(&self.dropped.to_le_bytes());
        output[28..32].copy_from_slice(&self.lease_ms.to_le_bytes());
        for (r, bytes) in self.records.iter().zip(
            output[HEADER..]
                .as_chunks_mut::<RECORD_BYTES>()
                .0
                .iter_mut(),
        ) {
            if r.flags & !63 != 0 {
                return Err(InvalidPacket);
            }
            for (value, offset) in [
                (r.job, 0),
                (r.scope, 8),
                (r.tick, 16),
                (r.value, 24),
                (r.auxiliary, 32),
            ] {
                bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
            }
            bytes[40..42].copy_from_slice(&(r.stage as u16).to_le_bytes());
            bytes[42] = r.edge as u8;
            bytes[43] = r.flags;
        }
        Ok(HEADER + self.records.len() * RECORD_BYTES)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, InvalidPacket> {
        if bytes.len() < HEADER
            || bytes.len() > MAX_PACKET
            || &bytes[..4] != b"PSD1"
            || bytes[6..8] != [0, 0]
            || bytes[5] as usize > MAX_RECORDS
            || bytes.len() != HEADER + bytes[5] as usize * RECORD_BYTES
        {
            return Err(InvalidPacket);
        }
        let kind = match bytes[4] {
            1 => Kind::Begin,
            2 => Kind::Stop,
            3 => Kind::Ready,
            4 => Kind::Records,
            5 => Kind::Probe,
            6 => Kind::Clock,
            _ => return Err(InvalidPacket),
        };
        let u64_at = |offset| {
            u64::from_le_bytes(
                bytes[offset..offset + 8]
                    .try_into()
                    .expect("checked fixed header"),
            )
        };
        let mut packet = Self {
            kind,
            generation: u64_at(8),
            sequence: u64_at(16),
            dropped: u32::from_le_bytes(bytes[24..28].try_into().expect("header")),
            lease_ms: u32::from_le_bytes(bytes[28..32].try_into().expect("header")),
            records: Vec::with_capacity(bytes[5] as usize),
        };
        for b in bytes[HEADER..].as_chunks::<RECORD_BYTES>().0 {
            if b[44..48] != [0, 0, 0, 0] || b[43] & !63 != 0 {
                return Err(InvalidPacket);
            }
            let stage = match u16::from_le_bytes([b[40], b[41]]) {
                1 => Stage::Sandbox,
                2 => Stage::Hello,
                3 => Stage::Lanes,
                4 => Stage::Job,
                5 => Stage::Queue,
                6 => Stage::OpenSource,
                7 => Stage::OpenRead,
                8 => Stage::OpenDecode,
                9 => Stage::OpenCapture,
                10 => Stage::OpenDocument,
                11 => Stage::QueryPlan,
                12 => Stage::QueryExecute,
                13 => Stage::QueryEncode,
                14 => Stage::QueryMetrics,
                15 => Stage::QueryReservation,
                16 => Stage::CohortReservation,
                17 => Stage::Spill,
                18 => Stage::SpillRows,
                19 => Stage::Finalize,
                _ => return Err(InvalidPacket),
            };
            let edge = match b[42] {
                1 => Edge::Begin,
                2 => Edge::End,
                3 => Edge::Summary,
                4 => Edge::Partial,
                _ => return Err(InvalidPacket),
            };
            let n = |o| u64::from_le_bytes(b[o..o + 8].try_into().expect("checked record"));
            packet.records.push(Record {
                job: n(0),
                scope: n(8),
                tick: n(16),
                value: n(24),
                auxiliary: n(32),
                stage,
                edge,
                flags: b[43],
            });
        }
        let mut scratch = [0; MAX_PACKET];
        packet.encode(&mut scratch)?;
        Ok(packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_parser_rejects_unknown_truncated_and_oversized_without_unbounded_allocation() {
        let r = Record {
            job: 1,
            scope: 1,
            tick: 17,
            value: 0,
            auxiliary: 0,
            stage: Stage::Job,
            edge: Edge::Begin,
            flags: 0,
        };
        let p = Packet {
            kind: Kind::Records,
            generation: 1,
            sequence: 1,
            dropped: 0,
            lease_ms: 0,
            records: vec![r; MAX_RECORDS],
        };
        let mut b = [0; MAX_PACKET];
        let n = p.encode(&mut b).unwrap();
        assert_eq!(n, 2048);
        assert_eq!(Packet::decode(&b).unwrap(), p);
        assert!(Packet::decode(&[0; 2049]).is_err());
        assert!(Packet::decode(&b[..2047]).is_err());
        b[4] = 255;
        assert!(Packet::decode(&b).is_err());
        b[4] = 4;
        b[40 + 32] = 255;
        assert!(Packet::decode(&b).is_err());
    }
    #[test]
    fn terminal_outcomes_are_closed_and_never_allowed_on_begin_or_summary() {
        for edge in [Edge::Begin, Edge::End] {
            for flags in 0..=255 {
                let packet = Packet {
                    kind: Kind::Records,
                    generation: 1,
                    sequence: 1,
                    dropped: 0,
                    lease_ms: 0,
                    records: vec![Record {
                        job: 1,
                        scope: 1,
                        tick: 1,
                        value: 0,
                        auxiliary: 0,
                        stage: Stage::Finalize,
                        edge,
                        flags,
                    }],
                };
                let mut bytes = [0; MAX_PACKET];
                let valid = if edge == Edge::Begin {
                    flags <= 1
                } else {
                    matches!(flags, 0..=5)
                };
                assert_eq!(packet.encode(&mut bytes).is_ok(), valid, "{edge:?} {flags}");
            }
        }
    }
}
