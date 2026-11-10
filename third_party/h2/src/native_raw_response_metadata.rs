//! Fixed process-owned RunJobs HTTP response metadata; no Job/data/Source grant.
//! Only a genuine RawResponseRequired on its issued native Stream arms this
//! role. Ordinary HTTP and other native HPACK profiles keep their own policy.
use bytes::native_funding::{Error, RequestedLayout};

pub struct NativeRunJobsResponseMetadata {
    _private: (),
}
impl NativeRunJobsResponseMetadata {
    pub const MODE_NAME: &'static str = "x-prisena-job-channel-source-mode";
    pub const FIELDS: [(&'static str, &'static str); 2] = [
        ("content-type", "application/grpc"),
        (Self::MODE_NAME, "raw-v1"),
    ];
    pub(crate) fn header_list_bytes() -> Result<usize, Error> {
        let list = Self::FIELDS
            .iter().copied()
            .chain([(":status", "200")])
            .try_fold(0usize, |n, (name, value)| {
                n.checked_add(name.len())
                    .and_then(|n| n.checked_add(value.len()))
                    .and_then(|n| n.checked_add(32))
                    .ok_or(Error::Capacity)
            })?;
        Ok(list)
    }
    /// Same fixed producer inputs passed to the existing pinned encoder getter.
    pub fn encoded_capacities() -> Result<[usize; 2], Error> {
        let list = Self::header_list_bytes()?;
        let wire = crate::codec::native_write_source_capacities(list)?[2];
        Ok([wire, wire.checked_sub(9).ok_or(Error::Capacity)?])
    }
    /// One complete incoming frame and the three actual native field copies.
    pub fn receive_bytes_layouts() -> Result<[[RequestedLayout; 3]; 4], Error> {
        Ok([
            bytes::BytesMut::native_capacity_requested_layouts(Self::encoded_capacities()?[0])?,
            bytes::BytesMut::native_capacity_requested_layouts(Self::FIELDS[0].1.len())?,
            bytes::BytesMut::native_capacity_requested_layouts(Self::FIELDS[1].0.len())?,
            bytes::BytesMut::native_capacity_requested_layouts(Self::FIELDS[1].1.len())?,
        ])
    }
    pub fn receive_ipc_bytes() -> Result<usize, Error> {
        Self::encoded_capacities()?[0]
            .checked_add(Self::FIELDS[0].1.len())
            .and_then(|n| n.checked_add(Self::FIELDS[1].0.len()))
            .and_then(|n| n.checked_add(Self::FIELDS[1].1.len()))
            .ok_or(Error::Capacity)
    }
    /// Preflight proves exactly two unique fields; insert never grows this map.
    pub fn receive_map_layouts() -> Result<[[RequestedLayout; 4]; 1], http::native_funding::Error> {
        Ok([http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(2, 0)?])
    }
}

use bytes::native_funding::{
    AllocationRequest, H2RawResponseMetadataPart as Part, IpcCharge, IpcSubshare, ScopeRef,
    SourceAllocationRequest, SourceOperation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Awaiting,
    Reading,
    Validated,
    Consumed,
}
#[derive(Debug)]
pub(crate) struct MetadataState {
    stream: u32,
    scope: ScopeRef,
    phase: Phase,
}
/// Affine issued role. Its actual issuing connection and canonical scope stay
/// with the wire, decoded Headers and specialized receive enqueue. It is never
/// retained by the queued Event, which would make an Inner/Origin Arc cycle.
#[derive(Debug)]
pub(crate) struct MetadataFrame {
    stream: u32,
    expected_wire_bytes: usize,
    scope: ScopeRef,
    issuer: Option<crate::native_connection_origin::NativeConnectionOrigin>,
}
/// Sealed actual map/role pair; only the completed source constructors below
/// can create it. A header constructor cannot accept a separately swapped map.
pub(crate) struct DecodedMetadataHeaders {
    fields: http::HeaderMap,
    role: PreflightedMetadataFrame,
}
impl DecodedMetadataHeaders {
    pub(crate) fn into_parts(self) -> (http::HeaderMap, PreflightedMetadataFrame) { (self.fields, self.role) }
}
/// Sealed semantic stage, minted only after borrowed preflight and the existing
/// HPACK size-update checks. Raw frame roles cannot satisfy a Headers/queue API.
#[derive(Debug)]
pub(crate) struct PreflightedMetadataFrame(MetadataFrame);
impl PreflightedMetadataFrame {
    pub(crate) fn stream(&self) -> u32 { self.0.stream() }
    pub(crate) fn scope(&self) -> &ScopeRef { self.0.scope() }
    pub(crate) fn same_issuer(&self, issuer: &crate::native_connection_origin::NativeConnectionOrigin) -> bool { self.0.same_issuer(issuer) }
    pub(crate) fn matches_headers(&self, frame: &crate::frame::Headers) -> bool { self.0.matches_headers(frame) }
    fn field(&self, value: &[u8], part: Part) -> Result<bytes::Bytes, MetadataError> {
        let mut bytes = self.0.bytes(value.len(), part)?;
        bytes.extend_from_slice(value); Ok(bytes.freeze())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MetadataError;
impl MetadataState {
    pub(crate) fn issued(stream: u32, scope: &ScopeRef) -> Self {
        Self {
            stream,
            scope: scope.clone(),
            phase: Phase::Awaiting,
        }
    }
    fn matches(&self, frame: &PreflightedMetadataFrame) -> bool {
        self.stream == frame.0.stream
            && self.scope.is_same_scope(&frame.0.scope)
            && frame.0.issuer.is_some()
    }
    pub(crate) fn begin(
        &mut self,
        stream: u32,
        header: &[u8; 9],
    ) -> Result<MetadataFrame, MetadataError> {
        let id = u32::from_be_bytes([header[5], header[6], header[7], header[8]]) & 0x7fff_ffff;
        let payload =
            ((header[0] as usize) << 16) | ((header[1] as usize) << 8) | header[2] as usize;
        let max =
            NativeRunJobsResponseMetadata::encoded_capacities().map_err(|_| MetadataError)?[1];
        if self.phase != Phase::Awaiting
            || stream == 0
            || self.stream != stream
            || id != stream
            || header[3] != 1
            || header[4] != 4
            || payload > max
        {
            return Err(MetadataError);
        }
        self.phase = Phase::Reading;
        Ok(MetadataFrame {
            stream,
            expected_wire_bytes: payload.checked_add(crate::frame::HEADER_LEN).ok_or(MetadataError)?,
            scope: self.scope.clone(),
            issuer: None,
        })
    }
    pub(crate) fn complete(&mut self, frame: &PreflightedMetadataFrame) -> Result<(), MetadataError> {
        if self.phase != Phase::Reading || !self.matches(frame) {
            return Err(MetadataError);
        }
        self.phase = Phase::Validated;
        Ok(())
    }
    pub(crate) fn claim(&mut self, frame: &PreflightedMetadataFrame) -> Result<(), MetadataError> {
        if self.phase != Phase::Validated || !self.matches(frame) {
            return Err(MetadataError);
        }
        self.phase = Phase::Consumed;
        Ok(())
    }
}
impl MetadataFrame {
    pub(crate) fn matches_headers(&self, frame: &crate::frame::Headers) -> bool {
        u32::from(frame.stream_id()) == self.stream
            && !frame.is_end_stream()
            && frame.is_end_headers()
            && frame.pseudo().status == Some(http::StatusCode::OK)
            && frame.fields().len() == 2
            && frame.fields().has_only_native_scope(&self.scope)
            && NativeRunJobsResponseMetadata::FIELDS
                .iter()
                .all(|(name, value)| {
                    frame
                        .fields()
                        .get(*name)
                        .map_or(false, |actual| actual.as_bytes() == value.as_bytes())
                })
            && frame
                .physical_scope()
                .as_ref()
                .map_or(false, |actual| actual.is_same_scope(&self.scope))
    }
    pub(crate) fn stream(&self) -> u32 {
        self.stream
    }
    pub(crate) fn scope(&self) -> &ScopeRef {
        &self.scope
    }
    pub(crate) fn bind_issuer(
        &mut self,
        issuer: &crate::native_connection_origin::NativeConnectionOrigin,
    ) -> Result<(), MetadataError> {
        if self.issuer.is_some() {
            return Err(MetadataError);
        }
        self.issuer = Some(issuer.clone());
        Ok(())
    }
    pub(crate) fn same_issuer(
        &self,
        issuer: &crate::native_connection_origin::NativeConnectionOrigin,
    ) -> bool {
        self.issuer
            .as_ref()
            .map_or(false, |actual| actual.is_same_connection(issuer))
    }
    fn bytes(&self, capacity: usize, part: Part) -> Result<bytes::BytesMut, MetadataError> {
        if self.issuer.is_none() {
            return Err(MetadataError);
        }
        let actual = bytes::BytesMut::native_capacity_requested_layouts(capacity)
            .map_err(|_| MetadataError)?;
        let ipc = [IpcSubshare {
            layout_index: 0,
            bytes: capacity,
        }];
        // SAFETY: only this sealed issued role invokes the closed actual
        // constructor stage. Scope and role originate from the same Store entry;
        // values/amounts cannot manufacture eligibility or original payment.
        let source = unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::H2RawResponseMetadata(part),
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&ipc),
                },
            )
        };
        bytes::BytesMut::try_with_native_metadata_capacity_request(capacity, &self.scope, source)
            .map_err(|_| MetadataError)
    }
    pub(crate) fn check_header(&self, header: &[u8; 9]) -> Result<(), MetadataError> {
        let id = u32::from_be_bytes(header[5..9].try_into().map_err(|_| MetadataError)?) & 0x7fff_ffff;
        let payload = ((header[0] as usize) << 16) | ((header[1] as usize) << 8) | header[2] as usize;
        if self.issuer.is_none() || id != self.stream || header[3] != 1 || header[4] != 4
            || payload.checked_add(crate::frame::HEADER_LEN) != Some(self.expected_wire_bytes) { return Err(MetadataError); }
        Ok(())
    }
    pub(crate) fn allocate_wire(&self) -> Result<bytes::BytesMut, MetadataError> {
        self.bytes(self.expected_wire_bytes, Part::Wire)
    }
    pub(crate) fn decode(
        self,
        wire: bytes::BytesMut,
        max_header_list_size: usize,
        hpack: &mut crate::hpack::Decoder,
    ) -> Result<crate::frame::Headers, MetadataError> {
        let wire = wire.freeze();
        if wire.len() != self.expected_wire_bytes || wire.len() < 9 || !wire.is_native_funded() || !wire.has_only_native_scope(&self.scope) {
            return Err(MetadataError);
        }
        let header: &[u8; 9] = wire[..9].try_into().map_err(|_| MetadataError)?;
        self.check_header(header)?;
        let fixed = preflight(&wire[9..])?;
        if NativeRunJobsResponseMetadata::header_list_bytes().map_err(|_| MetadataError)? > max_header_list_size { return Err(MetadataError); }
        hpack
            .decode_native_metadata_size_updates(fixed.size_updates)
            .map_err(|_| MetadataError)?;
        let role = PreflightedMetadataFrame(self);
        role.0.issuer
            .as_ref()
            .ok_or(MetadataError)?
            .finish_client_metadata(&role)
            .map_err(|_| MetadataError)?;
        let actual = http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(2, 0)
            .map_err(|_| MetadataError)?;
        // SAFETY: semantic preflight and original Store/issuer/phase validation
        // succeeded before the first field/map constructor; this fixed map is
        // the same sealed role and genuine canonical physical scope.
        let source = unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::H2RawResponseMetadata(Part::Map),
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                },
            )
        };
        let mut fields =
            http::HeaderMap::try_with_native_metadata_capacity_request(2, 0, role.scope(), source)
                .map_err(|_| MetadataError)?;
        for (name, value) in fixed.fields {
            let (name, part) = if name == b"content-type" {
                (http::header::CONTENT_TYPE, Part::ContentTypeValue)
            } else {
                let bytes = role.field(name, Part::ModeName)?;
                (
                    http::HeaderName::try_from_owned_native_lowercase_bytes(bytes, role.scope())
                        .map_err(|_| MetadataError)?,
                    Part::ModeValue,
                )
            };
            let value = http::HeaderValue::from_maybe_shared(role.field(value, part)?)
                .map_err(|_| MetadataError)?;
            fields
                .try_insert_native(name, value, role.scope())
                .map_err(|_| MetadataError)?;
        }
        Ok(crate::frame::Headers::from_fixed_metadata(
            crate::frame::Head::parse(&wire),
            DecodedMetadataHeaders { fields, role },
        ))
    }
}
fn integer(src: &[u8], at: &mut usize, prefix: u32) -> Result<usize, MetadataError> {
    let first = *src.get(*at).ok_or(MetadataError)?;
    *at += 1;
    let mask = (1usize << prefix) - 1;
    let mut value = (first as usize) & mask;
    if value != mask {
        return Ok(value);
    }
    let mut shift = 0u32;
    loop {
        let next = *src.get(*at).ok_or(MetadataError)?;
        *at += 1;
        let low = (next & 0x7f) as usize;
        if shift >= usize::BITS || low > (usize::MAX >> shift) {
            return Err(MetadataError);
        }
        value = value.checked_add(low << shift).ok_or(MetadataError)?;
        if next & 0x80 == 0 {
            return Ok(value);
        }
        shift = shift.checked_add(7).ok_or(MetadataError)?;
    }
}
fn raw_string<'a>(src: &'a [u8], at: &mut usize) -> Result<&'a [u8], MetadataError> {
    if src.get(*at).ok_or(MetadataError)? & 0x80 != 0 {
        return Err(MetadataError);
    }
    let length = integer(src, at, 7)?;
    let end = at.checked_add(length).ok_or(MetadataError)?;
    let value = src.get(*at..end).ok_or(MetadataError)?;
    *at = end;
    Ok(value)
}
/// Allocation-free semantic scan before HeaderMap or Header::new_native. The
/// private producer emits never-index/name0/raw strings; actual size updates
/// remain structurally accepted in their leading order; HPACK still checks
/// their values and ordering against its existing table policy.
pub(crate) struct FixedFields<'a> {
    pub(crate) size_updates: &'a [u8],
    pub(crate) fields: [(&'a [u8], &'a [u8]); 2],
}
pub(crate) fn preflight(src: &[u8]) -> Result<FixedFields<'_>, MetadataError> {
    let mut at = 0;
    let mut updates = 0;
    while src.get(at).map_or(false, |byte| byte & 0xe0 == 0x20) {
        if updates == 2 {
            return Err(MetadataError);
        }
        integer(src, &mut at, 5)?;
        updates += 1;
    }
    let size_updates = &src[..at];
    let mut fields = [(&src[0..0], &src[0..0]); 2];
    let mut index = 0;
    let mut seen = 0u8;
    while at < src.len() {
        if src[at] != 0x10 {
            return Err(MetadataError);
        }
        at += 1;
        let name = raw_string(src, &mut at)?;
        let value = raw_string(src, &mut at)?;
        let bit = if name == b":status" && value == b"200" && seen == 0 {
            1
        } else if name == b"content-type" && value == b"application/grpc" && seen & 1 != 0 {
            2
        } else if name == NativeRunJobsResponseMetadata::MODE_NAME.as_bytes()
            && value == b"raw-v1"
            && seen & 1 != 0
        {
            4
        } else {
            return Err(MetadataError);
        };
        if seen & bit != 0 {
            return Err(MetadataError);
        }
        seen |= bit;
        if bit != 1 {
            fields[index] = (name, value);
            index += 1;
        }
    }
    if seen == 7 {
        Ok(FixedFields {
            size_updates,
            fields,
        })
    } else {
        Err(MetadataError)
    }
}

/// The distinct variant, not physical-scope presence, carries metadata rights.
pub(crate) enum ClientFramePlan {
    Ordinary(Option<ScopeRef>),
    Metadata(MetadataFrame),
}
impl ClientFramePlan {
    pub(crate) fn ordinary(scope: Option<ScopeRef>) -> Self {
        Self::Ordinary(scope)
    }
}

#[cfg(test)]
mod fixed_metadata_tests {
    use super::*;
    fn literal(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
        out.extend([0x10, name.len() as u8]);
        out.extend(name);
        out.push(value.len() as u8);
        out.extend(value);
    }
    fn block(reverse: bool) -> Vec<u8> {
        let mut out = Vec::new();
        literal(&mut out, b":status", b"200");
        let fields = NativeRunJobsResponseMetadata::FIELDS;
        for i in if reverse { [1, 0] } else { [0, 1] } {
            literal(&mut out, fields[i].0.as_bytes(), fields[i].1.as_bytes());
        }
        out
    }
    #[test]
    fn semantic_preflight_accepts_both_field_orders_and_preserves_zero_one_two_size_updates() {
        for reverse in [false, true] {
            for updates in [&[][..], &[0x20][..], &[0x20, 0x21][..]] {
                let mut bytes = updates.to_vec();
                bytes.extend(block(reverse));
                let result = preflight(&bytes).unwrap();
                assert_eq!(result.size_updates, updates);
                assert_eq!(result.fields.len(), 2);
                let mut decoder = crate::hpack::Decoder::new(4096);
                decoder
                    .decode_native_metadata_size_updates(result.size_updates)
                    .unwrap();
            }
        }
    }
    #[test]
    fn semantic_preflight_rejects_extras_duplicates_wrong_values_order_huffman_indexing_and_incomplete()
     {
        let valid = block(false);
        for end in 0..valid.len() {
            assert!(preflight(&valid[..end]).is_err());
        }
        let mut extra = valid.clone();
        literal(&mut extra, b"date", b"forbidden");
        assert!(preflight(&extra).is_err());
        let mut duplicate = valid.clone();
        literal(&mut duplicate, b"content-type", b"application/grpc");
        assert!(preflight(&duplicate).is_err());
        for status in [b"100", b"201", b"500"] {
            let mut bytes = Vec::new();
            literal(&mut bytes, b":status", status);
            for (n, v) in NativeRunJobsResponseMetadata::FIELDS {
                literal(&mut bytes, n.as_bytes(), v.as_bytes());
            }
            assert!(preflight(&bytes).is_err());
        }
        let mut wrong_mode = Vec::new();
        literal(&mut wrong_mode, b":status", b"200");
        literal(&mut wrong_mode, b"content-type", b"application/grpc");
        literal(
            &mut wrong_mode,
            NativeRunJobsResponseMetadata::MODE_NAME.as_bytes(),
            b"raw-v2",
        );
        assert!(preflight(&wrong_mode).is_err());
        let mut no_status = Vec::new();
        literal(&mut no_status, b"content-type", b"application/grpc");
        literal(&mut no_status, b":status", b"200");
        assert!(preflight(&no_status).is_err());
        let mut indexed = valid.clone();
        indexed[0] = 0x88;
        assert!(preflight(&indexed).is_err());
        let mut indexing = valid.clone();
        indexing[0] = 0x40;
        assert!(preflight(&indexing).is_err());
        let mut huffman = valid.clone();
        huffman[1] |= 0x80;
        assert!(preflight(&huffman).is_err());
        let mut late_update = valid.clone();
        late_update.push(0x20);
        assert!(preflight(&late_update).is_err());
        let mut three_updates = vec![0x20, 0x20, 0x20];
        three_updates.extend(valid);
        assert!(preflight(&three_updates).is_err());
    }
    #[test]
    fn leading_size_updates_still_use_existing_hpack_range_checks() {
        let mut bytes = vec![0x3f, 0xe2, 0x1f]; // 4097, over the existing 4096 setting.
        bytes.extend(block(false));
        let fixed = preflight(&bytes).unwrap();
        let mut decoder = crate::hpack::Decoder::new(4096);
        assert!(
            decoder
                .decode_native_metadata_size_updates(fixed.size_updates)
                .is_err()
        );
    }
}
