//! Source-free PING8 selectors over the SAME already encoded descriptor.
//! A selector/phase/byte echo creates no owner, money, account or authority.
use sha2::{Digest, Sha256};
pub const SELECTOR_BYTES: usize = 8;
const DOMAIN: &[u8] = b"prisena/native-ping-selector/v1";
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Purpose {
    ControlMetadata = 1,
    ControlBase = 2,
    BulkCurrent = 3,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Descriptor,
    Purpose,
    Zero,
    Foreign,
    Replay,
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Selector([u8; SELECTOR_BYTES]);
impl std::fmt::Debug for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Selector { .. }")
    }
}
impl Selector {
    /// Exact controlled stack/output owners of this actual derivation. This
    /// quotes quantities only; purpose never chooses a payer/Source/profile.
    /// Selector-byte constructor/output overlaps are explicit IPC8 copies;
    /// the complete SHA digest is control data, never a second raw descriptor.
    pub fn work_requested_layouts(purpose: Purpose) -> [(std::alloc::Layout, usize); 6] {
        use std::alloc::Layout;
        let decoded = match purpose {
            Purpose::ControlMetadata => Layout::new::<crate::reader_pregrant::PregrantFrame>(),
            Purpose::ControlBase => Layout::new::<crate::connection_control_base::Frame<'static>>(),
            Purpose::BulkCurrent => Layout::new::<crate::retained_current::Frame<'static>>(),
        };
        [
            (decoded, 0),
            (Layout::new::<Sha256>(), 0),
            (Layout::new::<sha2::digest::Output<Sha256>>(), 0),
            (Layout::new::<[u8; SELECTOR_BYTES]>(), SELECTOR_BYTES),
            (Layout::new::<Self>(), SELECTOR_BYTES),
            (Layout::new::<Result<Self, Error>>(), SELECTOR_BYTES),
        ]
    }
    pub fn from_wire(bytes: [u8; SELECTOR_BYTES]) -> Result<Self, Error> {
        if bytes == [0; SELECTOR_BYTES] {
            return Err(Error::Zero);
        }
        Ok(Self(bytes))
    }
    pub fn as_bytes(&self) -> &[u8; SELECTOR_BYTES] {
        &self.0
    }
    /// Hash exactly the SAME frozen encoded descriptor, not a re-encoding,
    /// decoded DTO, new nonce, chosen amount or purported payment witness.
    /// Syntax validation below grants no source/financial qualification.
    pub fn derive(purpose: Purpose, frozen: &[u8]) -> Result<Self, Error> {
        match purpose {
            Purpose::ControlMetadata => {
                let frame = crate::reader_pregrant::PregrantFrame::decode(frozen, 1)
                    .map_err(|_| Error::Descriptor)?;
                if frame.kind != crate::reader_pregrant::Kind::Metadata {
                    return Err(Error::Purpose);
                }
            }
            Purpose::ControlBase => {
                let frame = crate::connection_control_base::Frame::decode(frozen, 0, false)
                    .map_err(|_| Error::Descriptor)?;
                if frame.kind != crate::connection_control_base::Kind::Prepare {
                    return Err(Error::Purpose);
                }
            }
            Purpose::BulkCurrent => {
                let frame = crate::retained_current::Frame::decode(frozen, 0)
                    .map_err(|_| Error::Descriptor)?;
                if frame.kind != crate::retained_current::Kind::Prepare {
                    return Err(Error::Purpose);
                }
            }
        }
        let mut hash = Sha256::new();
        hash.update(DOMAIN);
        hash.update([purpose as u8]);
        hash.update(frozen);
        let digest = hash.finalize();
        let mut bytes = [0; SELECTOR_BYTES];
        bytes.copy_from_slice(&digest[..SELECTOR_BYTES]);
        Self::from_wire(bytes)
    }
}
/// Data-only one-shot phase record for an ALREADY admitted owner's pending
/// tuple. The actual registry still proves source/lane/fulltuple/deadline and
/// collision uniqueness before using it; this value cannot mint an owner.
pub struct Expectation {
    purpose: Purpose,
    selector: Selector,
    consumed: bool,
}
impl Expectation {
    pub fn new(purpose: Purpose, selector: Selector) -> Self {
        Self {
            purpose,
            selector,
            consumed: false,
        }
    }
    pub fn selector(&self) -> Selector {
        self.selector
    }
    pub fn consume(&mut self, purpose: Purpose, selector: Selector) -> Result<(), Error> {
        if purpose != self.purpose || selector != self.selector {
            return Err(Error::Foreign);
        }
        if self.consumed {
            return Err(Error::Replay);
        }
        self.consumed = true;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frozen(ordinal: u64) -> [u8; crate::reader_pregrant::PREGRANT_FRAME_BYTES] {
        let mut wire = [0; crate::reader_pregrant::PREGRANT_FRAME_BYTES];
        crate::reader_pregrant::PregrantFrame {
            kind: crate::reader_pregrant::Kind::Metadata,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: [1; 32],
            header_sha256: [2; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: ordinal,
        }
        .encode(&mut wire)
        .unwrap();
        wire
    }
    #[test]
    fn same_frozen_descriptor_selector_is_stable_original_mutation_and_wrong_phase_refuse() {
        let wire = frozen(7);
        let selector = Selector::derive(Purpose::ControlMetadata, &wire).unwrap();
        assert_eq!(
            Selector::derive(Purpose::ControlMetadata, &wire),
            Ok(selector)
        );
        assert_eq!(Selector::from_wire(*selector.as_bytes()), Ok(selector));
        assert_ne!(
            Selector::derive(Purpose::ControlMetadata, &frozen(8)),
            Ok(selector)
        );
        assert!(Selector::derive(Purpose::ControlBase, &wire).is_err());
        assert!(Selector::derive(Purpose::BulkCurrent, &wire).is_err());
        let mut ready = crate::reader_pregrant::PregrantFrame::decode(&wire, 1).unwrap();
        ready.kind = crate::reader_pregrant::Kind::Ready;
        let mut echo = wire;
        ready.encode(&mut echo).unwrap();
        // Metadata selector syntax requires the original one-right descriptor.
        // A Ready echo is zero-right syntax and fails that earlier exact codec
        // gate before the later same-descriptor purpose check can be reached.
        assert_eq!(
            crate::reader_pregrant::PregrantFrame::decode(&echo, 1),
            Err(crate::reader_pregrant::Error::Rights)
        );
        assert_eq!(
            crate::reader_pregrant::PregrantFrame::decode(&echo, 0)
                .unwrap()
                .kind,
            crate::reader_pregrant::Kind::Ready
        );
        assert_eq!(
            Selector::derive(Purpose::ControlMetadata, &echo),
            Err(Error::Descriptor)
        );
    }
    #[test]
    fn zero_malformed_and_replayed_or_cross_phase_expectation_never_become_new_attempt() {
        assert_eq!(Selector::from_wire([0; 8]), Err(Error::Zero));
        assert!(Selector::derive(Purpose::ControlMetadata, &[0; 144]).is_err());
        assert!(Selector::derive(Purpose::ControlMetadata, &[0; 143]).is_err());
        let selector = Selector::derive(Purpose::ControlMetadata, &frozen(7)).unwrap();
        let foreign = Selector::derive(Purpose::ControlMetadata, &frozen(8)).unwrap();
        let mut expected = Expectation::new(Purpose::ControlMetadata, selector);
        assert_eq!(
            expected.consume(Purpose::ControlBase, selector),
            Err(Error::Foreign)
        );
        assert_eq!(
            expected.consume(Purpose::ControlMetadata, foreign),
            Err(Error::Foreign)
        );
        assert_eq!(expected.consume(Purpose::ControlMetadata, selector), Ok(()));
        assert_eq!(
            expected.consume(Purpose::ControlMetadata, selector),
            Err(Error::Replay)
        );
        assert_eq!(
            expected.selector(),
            selector,
            "no reset/replacement selector after refusal or consumed echo"
        );
    }
}
