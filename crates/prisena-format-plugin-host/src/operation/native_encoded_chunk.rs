//! SAME Tonic native streaming body, yielding borrowed-source encoded chunks.
//! No DTO allocation/Prost materialization occurs before outer current payment.
use bytes::{Buf, Bytes};
use tonic::{
    Status,
    codec::{DecodeBuf, Decoder},
};
pub(super) struct DecoderSource {
    scope: bytes::native_funding::ScopeRef,
    failure: Option<Status>,
}
impl DecoderSource {
    pub(super) fn new(scope: bytes::native_funding::ScopeRef, failure: Status) -> Self {
        Self {
            scope,
            failure: Some(failure),
        }
    }
}
impl DecoderSource {
    // The exact actual DecodeBuf branch and the physical oracle use the SAME
    // source check/copy; ordinary Bytes in the oracle must fail before copy.
    pub(super) fn decode_source(&mut self, src: &mut impl Buf) -> Result<Option<Bytes>, Status> {
        if src
            .native_funding_scope()
            .is_none_or(|scope| !scope.is_same_scope(&self.scope))
        {
            return Err(self
                .failure
                .take()
                .expect("one terminal native decoder failure"));
        }
        let bytes = src.copy_to_bytes(src.remaining());
        if !bytes.has_only_native_scope(&self.scope) {
            return Err(self
                .failure
                .take()
                .expect("one terminal native decoder failure"));
        }
        Ok(Some(bytes))
    }
}
impl Decoder for DecoderSource {
    type Item = Bytes;
    type Error = Status;
    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Bytes>, Status> {
        self.decode_source(src)
    }
}

// Both source-current RPCs deliver encoded extents. Ordinary generated clients
// retain their existing Prost decoders; no native DTO can materialize here.
pub(super) struct CurrentDecoder(DecoderSource);
impl CurrentDecoder {
    pub(super) fn encoded(scope: bytes::native_funding::ScopeRef, failure: Status) -> Self {
        Self(DecoderSource::new(scope, failure))
    }
}
impl Decoder for CurrentDecoder {
    type Item = Bytes;
    type Error = Status;
    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Bytes>, Status> {
        self.0.decode(src)
    }
}
