//! Draft HD-16 private development barrier syntax only. No runtime feature,
//! source hook, account, task, IO, permission or retirement is created here.
pub const FRAME_BYTES: usize = 160;
pub const MAX_HOLD_NANOS: u64 = 60_000_000_000;
const MAGIC: &[u8; 8] = b"PRHDBR01";
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Arm = 1,
    Reached = 2,
    Release = 3,
    Abort = 4,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Phase {
    AfterInitial = 1,
    AfterData = 2,
    BeforeFinal = 3,
    C2Isolation = 4,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Identity,
    Phase,
    Sequence,
    Deadline,
    State,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame {
    pub kind: Kind,
    pub phase: Phase,
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub barrier_nonce: [u8; 32],
    pub range_sequence: u64,
    pub event_sequence: u64,
    pub hold_deadline_ns: u64,
}
impl Frame {
    /// The real original owner supplies all identity and earlier deadline values.
    /// This computes only the immutable fixed hold cut, never a refreshed grant.
    pub fn arm(
        phase: Phase,
        bootstrap_digest: [u8; 32],
        supply_nonce: [u8; 32],
        barrier_nonce: [u8; 32],
        original_earlier_deadline_ns: u64,
        armed_at_ns: u64,
    ) -> Result<Self, Error> {
        let limit = armed_at_ns
            .checked_add(MAX_HOLD_NANOS)
            .ok_or(Error::Deadline)?;
        let value = Self {
            kind: Kind::Arm,
            phase,
            bootstrap_digest,
            supply_nonce,
            barrier_nonce,
            range_sequence: 0,
            event_sequence: 1,
            hold_deadline_ns: original_earlier_deadline_ns.min(limit),
        };
        value.validate()?;
        value.live(armed_at_ns)?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), Error> {
        if self.bootstrap_digest == [0; 32]
            || self.supply_nonce == [0; 32]
            || self.barrier_nonce == [0; 32]
        {
            return Err(Error::Identity);
        }
        if self.event_sequence != 1 {
            return Err(Error::Sequence);
        }
        match self.kind {
            Kind::Arm if self.range_sequence != 0 => return Err(Error::Sequence),
            Kind::Reached | Kind::Release | Kind::Abort
                if matches!(self.phase, Phase::AfterInitial | Phase::C2Isolation)
                    != (self.range_sequence == 0) =>
            {
                return Err(Error::Sequence);
            }
            _ => {}
        }
        if self.hold_deadline_ns == 0 {
            return Err(Error::Deadline);
        }
        Ok(())
    }
    /// Static description of an Arm retained from its real admission. This
    /// checks kind, identities, canonical ordinals and the original deadline,
    /// but proves neither receipt/admission nor that the hold is live now.
    /// Terminal evidence may outlive a successfully released hold. New Arm
    /// admission must still use Sequence::received_arm with the real instant.
    pub fn validate_arm_description(&self, original_earlier_deadline_ns: u64) -> Result<(), Error> {
        self.validate()?;
        if self.kind != Kind::Arm {
            return Err(Error::State);
        }
        if self.hold_deadline_ns > original_earlier_deadline_ns {
            return Err(Error::Deadline);
        }
        Ok(())
    }
    fn live(&self, now: u64) -> Result<(), Error> {
        if now == 0 || now >= self.hold_deadline_ns {
            Err(Error::Deadline)
        } else {
            Ok(())
        }
    }
    fn same_arm(&self, arm: &Self) -> bool {
        self.phase == arm.phase
            && self.bootstrap_digest == arm.bootstrap_digest
            && self.supply_nonce == arm.supply_nonce
            && self.barrier_nonce == arm.barrier_nonce
            && self.event_sequence == arm.event_sequence
            && self.hold_deadline_ns == arm.hold_deadline_ns
    }
    fn same_reached(&self, reached: &Self) -> bool {
        self.same_arm(reached) && self.range_sequence == reached.range_sequence
    }
    pub fn encode(&self, out: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        self.validate()?;
        if crate::BUILD_ID.len() != 16 {
            return Err(Error::Build);
        }
        out.fill(0);
        out[0..4].copy_from_slice(&156u32.to_be_bytes());
        out[4..12].copy_from_slice(MAGIC);
        out[12..14].copy_from_slice(&1u16.to_be_bytes());
        out[14] = self.kind as u8;
        out[15] = self.phase as u8;
        out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        out[32..64].copy_from_slice(&self.bootstrap_digest);
        out[64..96].copy_from_slice(&self.supply_nonce);
        out[96..128].copy_from_slice(&self.barrier_nonce);
        for (start, value) in [
            (128, self.range_sequence),
            (136, self.event_sequence),
            (144, self.hold_deadline_ns),
        ] {
            out[start..start + 8].copy_from_slice(&value.to_be_bytes());
        }
        Ok(())
    }
    pub fn decode(input: &[u8]) -> Result<Self, Error> {
        let input: &[u8; FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[..4] != 156u32.to_be_bytes()
            || &input[4..12] != MAGIC
            || input[152..].iter().any(|b| *b != 0)
        {
            return Err(Error::Frame);
        }
        if input[12..14] != 1u16.to_be_bytes() {
            return Err(Error::Version);
        }
        if input[16..32] != *crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        let kind = match input[14] {
            1 => Kind::Arm,
            2 => Kind::Reached,
            3 => Kind::Release,
            4 => Kind::Abort,
            _ => return Err(Error::Frame),
        };
        let phase = match input[15] {
            1 => Phase::AfterInitial,
            2 => Phase::AfterData,
            3 => Phase::BeforeFinal,
            4 => Phase::C2Isolation,
            _ => return Err(Error::Phase),
        };
        let value = Self {
            kind,
            phase,
            bootstrap_digest: input[32..64].try_into().map_err(|_| Error::Frame)?,
            supply_nonce: input[64..96].try_into().map_err(|_| Error::Frame)?,
            barrier_nonce: input[96..128].try_into().map_err(|_| Error::Frame)?,
            range_sequence: u64::from_be_bytes(
                input[128..136].try_into().map_err(|_| Error::Frame)?,
            ),
            event_sequence: u64::from_be_bytes(
                input[136..144].try_into().map_err(|_| Error::Frame)?,
            ),
            hold_deadline_ns: u64::from_be_bytes(
                input[144..152].try_into().map_err(|_| Error::Frame)?,
            ),
        };
        value.validate()?;
        Ok(value)
    }
}
#[derive(Debug)]
pub struct Sequence {
    arm: Frame,
    held: Option<Frame>,
    ended: bool,
}
impl Sequence {
    /// Caller independently knows the actual original deadline/Arm instant and
    /// verifies all identity bytes against its own genuine startup/supply owner.
    pub fn new(
        arm: Frame,
        original_earlier_deadline_ns: u64,
        armed_at_ns: u64,
    ) -> Result<Self, Error> {
        let expected = Frame::arm(
            arm.phase,
            arm.bootstrap_digest,
            arm.supply_nonce,
            arm.barrier_nonce,
            original_earlier_deadline_ns,
            armed_at_ns,
        )?;
        if arm != expected {
            return Err(Error::Deadline);
        }
        Ok(Self {
            arm,
            held: None,
            ended: false,
        })
    }
    /// Receiver knows its actual original deadline and receipt instant, not
    /// the sender's creation time. Identity must independently match the real
    /// Bootstrap/Start/Grant before this descriptive state is activated.
    pub fn received_arm(
        arm: Frame,
        original_earlier_deadline_ns: u64,
        received_at_ns: u64,
    ) -> Result<Self, Error> {
        arm.validate()?;
        arm.live(received_at_ns)?;
        arm.validate_arm_description(original_earlier_deadline_ns)?;
        let latest = received_at_ns
            .checked_add(MAX_HOLD_NANOS)
            .ok_or(Error::Deadline)?;
        if arm.hold_deadline_ns > latest {
            return Err(Error::Deadline);
        }
        Ok(Self {
            arm,
            held: None,
            ended: false,
        })
    }
    /// Actual Reader hooks use zero after initial capture or C2 isolation,
    /// the real first range sequence after data, or the real Finish sequence.
    pub fn reached(&mut self, actual_range_sequence: u64, now: u64) -> Result<Frame, Error> {
        if self.ended || self.held.is_some() {
            return Err(Error::State);
        }
        let frame = Frame {
            kind: Kind::Reached,
            range_sequence: actual_range_sequence,
            ..self.arm
        };
        frame.validate()?;
        frame.live(now)?;
        self.held = Some(frame);
        Ok(frame)
    }
    pub fn observe_reached(&mut self, frame: Frame, now: u64) -> Result<(), Error> {
        if self.ended || self.held.is_some() || frame.kind != Kind::Reached {
            return Err(Error::State);
        }
        frame.validate()?;
        frame.live(now)?;
        if !frame.same_arm(&self.arm) {
            return Err(Error::Identity);
        }
        self.held = Some(frame);
        Ok(())
    }
    /// Echoes the exact actually reached tuple; it cannot select another range.
    pub fn release(&mut self, abort: bool, now: u64) -> Result<Frame, Error> {
        if self.ended {
            return Err(Error::State);
        }
        let held = self.held.ok_or(Error::State)?;
        held.live(now)?;
        self.ended = true;
        Ok(Frame {
            kind: if abort { Kind::Abort } else { Kind::Release },
            ..held
        })
    }
    pub fn observe_release(&mut self, frame: Frame, now: u64) -> Result<bool, Error> {
        if self.ended || !matches!(frame.kind, Kind::Release | Kind::Abort) {
            return Err(Error::State);
        }
        let held = self.held.ok_or(Error::State)?;
        frame.validate()?;
        frame.live(now)?;
        if !frame.same_reached(&held) {
            return Err(Error::Identity);
        }
        self.ended = true;
        Ok(frame.kind == Kind::Abort)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn arm(phase: Phase) -> Frame {
        Frame::arm(phase, [1; 32], [2; 32], [3; 32], 100_000_000_000, 1).unwrap()
    }
    #[test]
    fn explicit_roundtrip_phase_sequence_rules() {
        for (phase, range) in [
            (Phase::AfterInitial, 0),
            (Phase::AfterData, 7),
            (Phase::BeforeFinal, 9),
            (Phase::C2Isolation, 0),
        ] {
            let arm = arm(phase);
            let mut reader = Sequence::new(arm, 100_000_000_000, 1).unwrap();
            let mut host = Sequence::new(arm, 100_000_000_000, 1).unwrap();
            let reached = reader.reached(range, 2).unwrap();
            let mut raw = [0; FRAME_BYTES];
            reached.encode(&mut raw).unwrap();
            let reached = Frame::decode(&raw).unwrap();
            host.observe_reached(reached, 3).unwrap();
            let reply = host.release(false, 4).unwrap();
            assert_eq!(
                Frame {
                    kind: Kind::Reached,
                    ..reply
                },
                reached
            );
            assert!(!reader.observe_release(reply, 5).unwrap());
            assert!(reader.observe_release(reply, 6).is_err());
        }
    }
    #[test]
    fn c2_reached_requires_zero_range_and_release_requires_the_c2_phase() {
        let arm = arm(Phase::C2Isolation);
        let mut reader = Sequence::new(arm, 100_000_000_000, 1).unwrap();
        assert_eq!(reader.reached(1, 2), Err(Error::Sequence));
        let reached = reader.reached(0, 2).unwrap();
        let wrong_phase = Frame {
            kind: Kind::Release,
            phase: Phase::AfterInitial,
            ..reached
        };
        assert!(reader.observe_release(wrong_phase, 3).is_err());
        assert!(
            !reader
                .observe_release(
                    Frame {
                        kind: Kind::Release,
                        ..reached
                    },
                    3
                )
                .unwrap()
        );
    }
    #[test]
    fn wrong_tuple_refreshed_deadline_early_release_and_replay_refuse() {
        let arm = arm(Phase::AfterData);
        let mut reader = Sequence::new(arm, 100_000_000_000, 1).unwrap();
        assert!(reader.release(false, 2).is_err());
        assert!(
            reader
                .observe_release(
                    Frame {
                        kind: Kind::Release,
                        range_sequence: 7,
                        ..arm
                    },
                    2
                )
                .is_err()
        );
        let reached = reader.reached(7, 3).unwrap();
        for index in 0..6 {
            let mut wrong = Frame {
                kind: Kind::Release,
                ..reached
            };
            match index {
                0 => wrong.barrier_nonce[0] ^= 1,
                1 => wrong.supply_nonce[0] ^= 1,
                2 => wrong.bootstrap_digest[0] ^= 1,
                3 => wrong.range_sequence = 8,
                4 => wrong.event_sequence = 2,
                _ => wrong.hold_deadline_ns += 1,
            };
            assert!(reader.observe_release(wrong, 4).is_err());
        }
        assert!(reader.reached(8, 4).is_err());
        assert!(
            reader
                .observe_release(
                    Frame {
                        kind: Kind::Release,
                        ..reached
                    },
                    arm.hold_deadline_ns
                )
                .is_err()
        );
    }
    #[test]
    fn arm_range_zero_hold_cut_and_malformed_fixed_wire() {
        let arm = arm(Phase::BeforeFinal);
        assert_eq!(arm.range_sequence, 0);
        assert_eq!(arm.hold_deadline_ns, MAX_HOLD_NANOS + 1);
        assert!(
            Sequence::new(
                Frame {
                    hold_deadline_ns: arm.hold_deadline_ns + 1,
                    ..arm
                },
                100_000_000_000,
                1
            )
            .is_err()
        );
        let mut seq = Sequence::new(arm, 100_000_000_000, 1).unwrap();
        assert!(seq.reached(0, 2).is_err());
        let mut raw = [0; FRAME_BYTES];
        arm.encode(&mut raw).unwrap();
        for offset in [4, 12, 16, 152] {
            let mut changed = raw;
            changed[offset] ^= 1;
            assert!(Frame::decode(&changed).is_err());
        }
        assert!(Frame::decode(&raw[..159]).is_err());
        let reached = seq.reached(17, 2).unwrap();
        let mut host = Sequence::new(arm, 100_000_000_000, 1).unwrap();
        host.observe_reached(reached, 3).unwrap();
        let aborted = host.release(true, 4).unwrap();
        assert!(seq.observe_release(aborted, 5).unwrap());
    }
}

#[cfg(test)]
mod receiver_tests {
    use super::*;
    #[test]
    fn received_clock_is_a_bound_not_fabricated_creation() {
        let arm = Frame::arm(
            Phase::AfterData,
            [1; 32],
            [2; 32],
            [3; 32],
            100_000_000_000,
            10,
        )
        .unwrap();
        assert!(Sequence::received_arm(arm, 100_000_000_000, 20).is_ok());
        assert!(Sequence::received_arm(arm, arm.hold_deadline_ns - 1, 20).is_err());
        assert!(Sequence::received_arm(arm, 100_000_000_000, arm.hold_deadline_ns).is_err());
        let extended = Frame {
            hold_deadline_ns: MAX_HOLD_NANOS + 21,
            ..arm
        };
        assert!(Sequence::received_arm(extended, 100_000_000_000, 20).is_err());
    }
}
