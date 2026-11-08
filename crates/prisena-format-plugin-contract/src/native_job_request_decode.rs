//! Source-fixed canonical Native JobRequest construction. Validation and
//! constructor quotes confer no original, Source profile or money. The caller
//! independently pays the explicit validation stack before preflight, then the
//! exact child heap and construction stack before the first owned constructor.
use crate::grpc_wire::*;
use crate::native_protobuf_view::{Error, Field, Fields, require_singular};
use std::{alloc::Layout, mem::ManuallyDrop};
const MAX_DEPTH: usize = 6;
#[derive(Clone, Copy, Debug)]
enum Kind {
    JobRequest,
    SubmitJobRequest,
    SupplyCredentialsRequest,
    CancelJobRequest,
    ResultReference,
    JobReference,
    SupplyReaderRangeRequest,
    SupplyReaderPartitionRequest,
    SupplyReaderCompletionRequest,
    CallContext,
    OwnerReference,
    SessionReference,
    TransferReference,
    JobPolicySnapshot,
    SourceAuthority,
    DelegatedOutputAuthority,
    CredentialMaterial,
    CallPolicySnapshot,
    EvidenceSegmentReference,
    PolicyValue,
    ReaderRangeSourceAuthority,
}
#[derive(Clone, Copy, Debug, Default)]
struct HeapPlan {
    bytes: usize,
    align: usize,
    allocations: usize,
}
impl HeapPlan {
    fn add(&mut self, layout: Layout) -> Result<(), Error> {
        if layout.size() != 0 {
            self.bytes = self.bytes.checked_add(layout.size()).ok_or(Error::Bound)?;
            self.align = self.align.max(layout.align());
            self.allocations = self.allocations.checked_add(1).ok_or(Error::Bound)?;
        }
        Ok(())
    }
    fn bytes(&mut self, len: usize) -> Result<(), Error> {
        self.add(Layout::array::<u8>(len).map_err(|_| Error::Bound)?)
    }
    fn layout(&self) -> Result<Layout, Error> {
        Layout::from_size_align(self.bytes, self.align.max(1)).map_err(|_| Error::Bound)
    }
}
struct ValidateFrame<'a> {
    kind: Kind,
    fields: Fields<'a>,
    seen: u64,
    oneof: u64,
    repeated: usize,
}
struct ValidateWork<'a> {
    frames: [Option<ValidateFrame<'a>>; MAX_DEPTH],
    depth: usize,
}
pub fn validation_working_layout() -> Layout {
    Layout::new::<ValidateWork<'static>>()
}
pub fn construction_working_layout() -> Layout {
    Layout::new::<BuildWork<'static>>()
}
pub struct DecodeQuote<'a> {
    raw: &'a [u8],
    heap: HeapPlan,
}
impl DecodeQuote<'_> {
    pub fn heap_layout(&self) -> Result<Layout, Error> {
        self.heap.layout()
    }
    pub fn heap_allocations(&self) -> usize {
        self.heap.allocations
    }
}
fn validate_field<'a>(
    frame: &mut ValidateFrame<'a>,
    field: Field<'a>,
    heap: &mut HeapPlan,
) -> Result<Option<(Kind, &'a [u8])>, Error> {
    match frame.kind {
        Kind::JobRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                heap.add(Layout::new::<SubmitJobRequest>())?;
                return Ok(Some((Kind::SubmitJobRequest, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::SupplyCredentialsRequest, field.bytes()?)));
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::CancelJobRequest, field.bytes()?)));
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::ResultReference, field.bytes()?)));
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::ResultReference, field.bytes()?)));
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::SupplyReaderRangeRequest, field.bytes()?)));
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::SupplyReaderPartitionRequest, field.bytes()?)));
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::SupplyReaderCompletionRequest, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SubmitJobRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::OwnerReference, field.bytes()?)));
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::SessionReference, field.bytes()?)));
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::TransferReference, field.bytes()?)));
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobPolicySnapshot, field.bytes()?)));
            }
            11 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            12 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            13 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::SourceAuthority, field.bytes()?)));
            }
            14 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            15 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::DelegatedOutputAuthority, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SupplyCredentialsRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CredentialMaterial, field.bytes()?)));
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CancelJobRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::ResultReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::SessionReference, field.bytes()?)));
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallPolicySnapshot, field.bytes()?)));
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            11 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::EvidenceSegmentReference, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SupplyReaderRangeRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SupplyReaderPartitionRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SupplyReaderCompletionRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CallContext, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CallContext => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::OwnerReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SessionReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::TransferReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobPolicySnapshot => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            3 => {
                frame.repeated = frame.repeated.checked_add(1).ok_or(Error::Bound)?;
                return Ok(Some((Kind::PolicyValue, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SourceAuthority => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                heap.add(Layout::new::<ReaderRangeSourceAuthority>())?;
                return Ok(Some((Kind::ReaderRangeSourceAuthority, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::DelegatedOutputAuthority => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            11 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            12 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            13 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CredentialMaterial => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CallPolicySnapshot => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            3 => {
                frame.repeated = frame.repeated.checked_add(1).ok_or(Error::Bound)?;
                return Ok(Some((Kind::PolicyValue, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::EvidenceSegmentReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.uint32()?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::PolicyValue => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                let _ = field.varint()?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                let _ = field.boolean()?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                heap.bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                heap.bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                let _ = field.boolean()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::ReaderRangeSourceAuthority => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                heap.bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
    }
    Ok(None)
}
pub fn preflight(raw: &[u8]) -> Result<DecodeQuote<'_>, Error> {
    if raw.is_empty() || raw.len() > crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
        return Err(Error::Bound);
    }
    let mut heap = HeapPlan::default();
    let mut work = ValidateWork {
        frames: std::array::from_fn(|_| None),
        depth: 1,
    };
    work.frames[0] = Some(ValidateFrame {
        kind: Kind::JobRequest,
        fields: Fields::new(raw)?,
        seen: 0,
        oneof: 0,
        repeated: 0,
    });
    while work.depth != 0 {
        let frame = work.frames[work.depth - 1].as_mut().ok_or(Error::Value)?;
        if let Some(field) = frame.fields.next_field()? {
            if let Some((kind, raw)) = validate_field(frame, field, &mut heap)? {
                if work.depth == MAX_DEPTH {
                    return Err(Error::Bound);
                }
                work.frames[work.depth] = Some(ValidateFrame {
                    kind,
                    fields: Fields::new(raw)?,
                    seen: 0,
                    oneof: 0,
                    repeated: 0,
                });
                work.depth += 1;
            }
        } else {
            let frame = work.frames[work.depth - 1].take().ok_or(Error::Value)?;
            match frame.kind {
                Kind::JobRequest if frame.seen & 2 == 0 || frame.oneof != 2 => {
                    return Err(Error::Value);
                }
                Kind::JobPolicySnapshot => heap
                    .add(Layout::array::<PolicyValue>(frame.repeated).map_err(|_| Error::Bound)?)?,
                Kind::CallPolicySnapshot => heap
                    .add(Layout::array::<PolicyValue>(frame.repeated).map_err(|_| Error::Bound)?)?,
                _ => {}
            }
            work.depth -= 1;
        }
    }
    Ok(DecodeQuote { raw, heap })
}
enum Built {
    JobRequest(JobRequest),
    SubmitJobRequest(Box<SubmitJobRequest>),
    SupplyCredentialsRequest(SupplyCredentialsRequest),
    CancelJobRequest(CancelJobRequest),
    ResultReference(ResultReference),
    JobReference(JobReference),
    SupplyReaderRangeRequest(SupplyReaderRangeRequest),
    SupplyReaderPartitionRequest(SupplyReaderPartitionRequest),
    SupplyReaderCompletionRequest(SupplyReaderCompletionRequest),
    CallContext(CallContext),
    OwnerReference(OwnerReference),
    SessionReference(SessionReference),
    TransferReference(TransferReference),
    JobPolicySnapshot(JobPolicySnapshot),
    SourceAuthority(SourceAuthority),
    DelegatedOutputAuthority(DelegatedOutputAuthority),
    CredentialMaterial(CredentialMaterial),
    CallPolicySnapshot(CallPolicySnapshot),
    EvidenceSegmentReference(EvidenceSegmentReference),
    PolicyValue(PolicyValue),
    ReaderRangeSourceAuthority(ReaderRangeSourceAuthority),
}
struct BuildFrame<'a> {
    kind: Kind,
    fields: Fields<'a>,
    parent_field: u32,
    value: Built,
}
struct BuildWork<'a> {
    frames: [Option<BuildFrame<'a>>; MAX_DEPTH],
    depth: usize,
}
fn repeated_count(raw: &[u8], tag: u32) -> Result<usize, Error> {
    let mut fields = Fields::new(raw)?;
    let mut count = 0usize;
    while let Some(field) = fields.next_field()? {
        if field.number == tag {
            count = count.checked_add(1).ok_or(Error::Bound)?;
        }
    }
    Ok(count)
}
fn build_frame(kind: Kind, raw: &[u8], parent_field: u32) -> Result<BuildFrame<'_>, Error> {
    let value = match kind {
        Kind::JobRequest => Built::JobRequest(JobRequest::default()),
        Kind::SubmitJobRequest => Built::SubmitJobRequest(Box::default()),
        Kind::SupplyCredentialsRequest => {
            Built::SupplyCredentialsRequest(SupplyCredentialsRequest::default())
        }
        Kind::CancelJobRequest => Built::CancelJobRequest(CancelJobRequest::default()),
        Kind::ResultReference => Built::ResultReference(ResultReference::default()),
        Kind::JobReference => Built::JobReference(JobReference::default()),
        Kind::SupplyReaderRangeRequest => {
            Built::SupplyReaderRangeRequest(SupplyReaderRangeRequest::default())
        }
        Kind::SupplyReaderPartitionRequest => {
            Built::SupplyReaderPartitionRequest(SupplyReaderPartitionRequest::default())
        }
        Kind::SupplyReaderCompletionRequest => {
            Built::SupplyReaderCompletionRequest(SupplyReaderCompletionRequest::default())
        }
        Kind::CallContext => Built::CallContext(CallContext::default()),
        Kind::OwnerReference => Built::OwnerReference(OwnerReference::default()),
        Kind::SessionReference => Built::SessionReference(SessionReference::default()),
        Kind::TransferReference => Built::TransferReference(TransferReference::default()),
        Kind::JobPolicySnapshot => Built::JobPolicySnapshot(JobPolicySnapshot {
            values: Vec::with_capacity(repeated_count(raw, 3)?),
            ..Default::default()
        }),
        Kind::SourceAuthority => Built::SourceAuthority(SourceAuthority::default()),
        Kind::DelegatedOutputAuthority => {
            Built::DelegatedOutputAuthority(DelegatedOutputAuthority::default())
        }
        Kind::CredentialMaterial => Built::CredentialMaterial(CredentialMaterial::default()),
        Kind::CallPolicySnapshot => Built::CallPolicySnapshot(CallPolicySnapshot {
            values: Vec::with_capacity(repeated_count(raw, 3)?),
            ..Default::default()
        }),
        Kind::EvidenceSegmentReference => {
            Built::EvidenceSegmentReference(EvidenceSegmentReference::default())
        }
        Kind::PolicyValue => Built::PolicyValue(PolicyValue::default()),
        Kind::ReaderRangeSourceAuthority => {
            Built::ReaderRangeSourceAuthority(ReaderRangeSourceAuthority::default())
        }
    };
    Ok(BuildFrame {
        kind,
        fields: Fields::new(raw)?,
        parent_field,
        value,
    })
}
fn child<'a>(kind: Kind, field: Field<'a>) -> Result<Option<(Kind, &'a [u8])>, Error> {
    match (kind, field.number) {
        (Kind::JobRequest, 2) => Ok(Some((Kind::SubmitJobRequest, field.bytes()?))),
        (Kind::JobRequest, 3) => Ok(Some((Kind::SupplyCredentialsRequest, field.bytes()?))),
        (Kind::JobRequest, 4) => Ok(Some((Kind::CancelJobRequest, field.bytes()?))),
        (Kind::JobRequest, 5) => Ok(Some((Kind::ResultReference, field.bytes()?))),
        (Kind::JobRequest, 6) => Ok(Some((Kind::ResultReference, field.bytes()?))),
        (Kind::JobRequest, 7) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::JobRequest, 8) => Ok(Some((Kind::SupplyReaderRangeRequest, field.bytes()?))),
        (Kind::JobRequest, 9) => Ok(Some((Kind::SupplyReaderPartitionRequest, field.bytes()?))),
        (Kind::JobRequest, 10) => Ok(Some((Kind::SupplyReaderCompletionRequest, field.bytes()?))),
        (Kind::SubmitJobRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::SubmitJobRequest, 3) => Ok(Some((Kind::OwnerReference, field.bytes()?))),
        (Kind::SubmitJobRequest, 4) => Ok(Some((Kind::SessionReference, field.bytes()?))),
        (Kind::SubmitJobRequest, 9) => Ok(Some((Kind::TransferReference, field.bytes()?))),
        (Kind::SubmitJobRequest, 10) => Ok(Some((Kind::JobPolicySnapshot, field.bytes()?))),
        (Kind::SubmitJobRequest, 13) => Ok(Some((Kind::SourceAuthority, field.bytes()?))),
        (Kind::SubmitJobRequest, 15) => Ok(Some((Kind::DelegatedOutputAuthority, field.bytes()?))),
        (Kind::SupplyCredentialsRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::SupplyCredentialsRequest, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::SupplyCredentialsRequest, 8) => Ok(Some((Kind::CredentialMaterial, field.bytes()?))),
        (Kind::CancelJobRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::CancelJobRequest, 3) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::ResultReference, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::ResultReference, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::ResultReference, 7) => Ok(Some((Kind::SessionReference, field.bytes()?))),
        (Kind::ResultReference, 8) => Ok(Some((Kind::CallPolicySnapshot, field.bytes()?))),
        (Kind::ResultReference, 11) => Ok(Some((Kind::EvidenceSegmentReference, field.bytes()?))),
        (Kind::SupplyReaderRangeRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::SupplyReaderRangeRequest, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::SupplyReaderPartitionRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::SupplyReaderPartitionRequest, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::SupplyReaderCompletionRequest, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::SupplyReaderCompletionRequest, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::JobPolicySnapshot, 3) => Ok(Some((Kind::PolicyValue, field.bytes()?))),
        (Kind::SourceAuthority, 5) => Ok(Some((Kind::ReaderRangeSourceAuthority, field.bytes()?))),
        (Kind::CallPolicySnapshot, 3) => Ok(Some((Kind::PolicyValue, field.bytes()?))),
        _ => Ok(None),
    }
}
fn build_scalar(frame: &mut BuildFrame<'_>, field: Field<'_>) -> Result<(), Error> {
    match &mut frame.value {
        Built::JobRequest(value) => match field.number {
            1 => {
                value.request = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::SubmitJobRequest(value) => match field.number {
            5 => {
                value.operation_key = Some(field.text()?.to_owned());
            }
            6 => {
                value.function_id = Some(field.text()?.to_owned());
            }
            8 => {
                value.inline_private_json = field.bytes()?.to_vec();
            }
            11 => {
                value.source_reference = Some(field.text()?.to_owned());
            }
            12 => {
                value.connection_revision = Some(field.text()?.to_owned());
            }
            14 => {
                value.query_settings_json = Some(field.bytes()?.to_vec());
            }
            _ => return Err(Error::Unknown),
        },
        Built::SupplyCredentialsRequest(value) => match field.number {
            3 => {
                value.readiness_nonce = Some(field.text()?.to_owned());
            }
            4 => {
                value.source_reference = Some(field.text()?.to_owned());
            }
            5 => {
                value.connection_revision = Some(field.text()?.to_owned());
            }
            6 => {
                value.credential_generation = Some(field.text()?.to_owned());
            }
            7 => {
                value.availability = field.int32()?;
            }
            9 => {
                value.unavailable_code = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::CancelJobRequest(value) => match field.number {
            4 => {
                value.cancellation_nonce = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::ResultReference(value) => match field.number {
            3 => {
                value.result_id = Some(field.text()?.to_owned());
            }
            5 => {
                value.encoded_bytes = field.varint()?;
            }
            6 => {
                value.object_sha256 = field.bytes()?.to_vec();
            }
            9 => {
                value.query_run_envelope_json = Some(field.bytes()?.to_vec());
            }
            10 => {
                value.generation_result_envelope_json = Some(field.bytes()?.to_vec());
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobReference(value) => match field.number {
            1 => {
                value.job_id = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::SupplyReaderRangeRequest(value) => match field.number {
            3 => {
                value.descriptor_ticket = Some(field.text()?.to_owned());
            }
            4 => {
                value.grant_frame = field.bytes()?.to_vec();
            }
            5 => {
                value.readiness_nonce = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::SupplyReaderPartitionRequest(value) => match field.number {
            3 => {
                value.readiness_nonce = field.bytes()?.to_vec();
            }
            4 => {
                value.partition_grant = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::SupplyReaderCompletionRequest(value) => match field.number {
            3 => {
                value.completion_receipt = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::CallContext(value) => match field.number {
            1 => {
                value.worker_epoch = Some(field.text()?.to_owned());
            }
            2 => {
                value.connection_epoch = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::OwnerReference(value) => match field.number {
            1 => {
                value.kind = field.int32()?;
            }
            2 => {
                value.window_id = Some(field.text()?.to_owned());
            }
            3 => {
                value.owner_id = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::SessionReference(value) => match field.number {
            1 => {
                value.session_id = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::TransferReference(value) => match field.number {
            1 => {
                value.transfer_id = Some(field.text()?.to_owned());
            }
            2 => {
                value.encoded_bytes = field.varint()?;
            }
            3 => {
                value.object_sha256 = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobPolicySnapshot(value) => match field.number {
            1 => {
                value.settings_revision = Some(field.text()?.to_owned());
            }
            2 => {
                value.policy_schema_sha256 = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::SourceAuthority(value) => match field.number {
            1 => {
                value.source_reference = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::DelegatedOutputAuthority(value) => match field.number {
            1 => {
                value.authority_id = Some(field.text()?.to_owned());
            }
            2 => {
                value.owner_window_id = Some(field.text()?.to_owned());
            }
            3 => {
                value.generation_id = Some(field.text()?.to_owned());
            }
            4 => {
                value.worker_group_id = Some(field.text()?.to_owned());
            }
            5 => {
                value.process_epoch = Some(field.text()?.to_owned());
            }
            6 => {
                value.function_id = Some(field.text()?.to_owned());
            }
            7 => {
                value.operation_key = Some(field.text()?.to_owned());
            }
            8 => {
                value.canonical_parent = field.bytes()?.to_vec();
            }
            9 => {
                value.parent_device = field.varint()?;
            }
            10 => {
                value.parent_inode = field.varint()?;
            }
            11 => {
                value.child_name = Some(field.text()?.to_owned());
            }
            12 => {
                value.descriptor_ticket = Some(field.text()?.to_owned());
            }
            13 => {
                value.sandbox_extension = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::CredentialMaterial(value) => match field.number {
            1 => {
                value.kind = field.int32()?;
            }
            2 => {
                value.access_key_id = field.bytes()?.to_vec();
            }
            3 => {
                value.secret_access_key = field.bytes()?.to_vec();
            }
            4 => {
                value.session_token = field.bytes()?.to_vec();
            }
            5 => {
                value.expires_unix_seconds = Some(field.varint()?);
            }
            _ => return Err(Error::Unknown),
        },
        Built::CallPolicySnapshot(value) => match field.number {
            1 => {
                value.settings_revision = Some(field.text()?.to_owned());
            }
            2 => {
                value.policy_schema_sha256 = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::EvidenceSegmentReference(value) => match field.number {
            1 => {
                value.encoded_bytes = field.varint()?;
            }
            2 => {
                value.chunks = field.uint32()?;
            }
            3 => {
                value.segment_sha256 = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::PolicyValue(value) => match field.number {
            1 => {
                value.key = Some(field.text()?.to_owned());
            }
            2 => {
                value.value = Some(policy_value::Value::UnsignedInteger(field.varint()?));
            }
            3 => {
                value.value = Some(policy_value::Value::Boolean(field.boolean()?));
            }
            4 => {
                value.value = Some(policy_value::Value::Decimal(field.text()?.to_owned()));
            }
            5 => {
                value.value = Some(policy_value::Value::Text(field.text()?.to_owned()));
            }
            6 => {
                value.value = Some(policy_value::Value::Unset(field.boolean()?));
            }
            _ => return Err(Error::Unknown),
        },
        Built::ReaderRangeSourceAuthority(value) => match field.number {
            1 => {
                value.metadata_descriptor_ticket = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
    }
    Ok(())
}
fn attach(parent: &mut Built, number: u32, child: Built) -> Result<(), Error> {
    match (parent, number, child) {
        (Built::JobRequest(parent), 2, Built::SubmitJobRequest(child)) => {
            parent.body = Some(job_request::Body::Submit(child));
            Ok(())
        }
        (Built::JobRequest(parent), 3, Built::SupplyCredentialsRequest(child)) => {
            parent.body = Some(job_request::Body::Credentials(child));
            Ok(())
        }
        (Built::JobRequest(parent), 4, Built::CancelJobRequest(child)) => {
            parent.body = Some(job_request::Body::Cancel(child));
            Ok(())
        }
        (Built::JobRequest(parent), 5, Built::ResultReference(child)) => {
            parent.body = Some(job_request::Body::Acknowledge(child));
            Ok(())
        }
        (Built::JobRequest(parent), 6, Built::ResultReference(child)) => {
            parent.body = Some(job_request::Body::Discard(child));
            Ok(())
        }
        (Built::JobRequest(parent), 7, Built::JobReference(child)) => {
            parent.body = Some(job_request::Body::Release(child));
            Ok(())
        }
        (Built::JobRequest(parent), 8, Built::SupplyReaderRangeRequest(child)) => {
            parent.body = Some(job_request::Body::ReaderRange(child));
            Ok(())
        }
        (Built::JobRequest(parent), 9, Built::SupplyReaderPartitionRequest(child)) => {
            parent.body = Some(job_request::Body::ReaderPartition(child));
            Ok(())
        }
        (Built::JobRequest(parent), 10, Built::SupplyReaderCompletionRequest(child)) => {
            parent.body = Some(job_request::Body::ReaderCompletion(child));
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 3, Built::OwnerReference(child)) => {
            parent.owner = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 4, Built::SessionReference(child)) => {
            parent.session = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 9, Built::TransferReference(child)) => {
            parent.staged_input = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 10, Built::JobPolicySnapshot(child)) => {
            parent.policy = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 13, Built::SourceAuthority(child)) => {
            parent.source_authority = Some(child);
            Ok(())
        }
        (Built::SubmitJobRequest(parent), 15, Built::DelegatedOutputAuthority(child)) => {
            parent.output_authority = Some(child);
            Ok(())
        }
        (Built::SupplyCredentialsRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::SupplyCredentialsRequest(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::SupplyCredentialsRequest(parent), 8, Built::CredentialMaterial(child)) => {
            parent.material = Some(child);
            Ok(())
        }
        (Built::CancelJobRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::CancelJobRequest(parent), 3, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::ResultReference(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::ResultReference(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::ResultReference(parent), 7, Built::SessionReference(child)) => {
            parent.published_session = Some(child);
            Ok(())
        }
        (Built::ResultReference(parent), 8, Built::CallPolicySnapshot(child)) => {
            parent.call_policy = Some(child);
            Ok(())
        }
        (Built::ResultReference(parent), 11, Built::EvidenceSegmentReference(child)) => {
            parent.evidence_segment = Some(child);
            Ok(())
        }
        (Built::SupplyReaderRangeRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::SupplyReaderRangeRequest(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::SupplyReaderPartitionRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::SupplyReaderPartitionRequest(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::SupplyReaderCompletionRequest(parent), 1, Built::CallContext(child)) => {
            parent.context = Some(child);
            Ok(())
        }
        (Built::SupplyReaderCompletionRequest(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::JobPolicySnapshot(parent), 3, Built::PolicyValue(child)) => {
            parent.values.push(child);
            Ok(())
        }
        (Built::SourceAuthority(parent), 5, Built::ReaderRangeSourceAuthority(child)) => {
            parent.scope = Some(source_authority::Scope::ReaderRange(Box::new(child)));
            Ok(())
        }
        (Built::CallPolicySnapshot(parent), 3, Built::PolicyValue(child)) => {
            parent.values.push(child);
            Ok(())
        }
        _ => Err(Error::Value),
    }
}
fn build(raw: &[u8]) -> Result<JobRequest, Error> {
    let mut work = BuildWork {
        frames: std::array::from_fn(|_| None),
        depth: 1,
    };
    work.frames[0] = Some(build_frame(Kind::JobRequest, raw, 0)?);
    while work.depth != 0 {
        let frame = work.frames[work.depth - 1].as_mut().ok_or(Error::Value)?;
        if let Some(field) = frame.fields.next_field()? {
            if let Some((kind, raw)) = child(frame.kind, field)? {
                if work.depth == MAX_DEPTH {
                    return Err(Error::Bound);
                }
                work.frames[work.depth] = Some(build_frame(kind, raw, field.number)?);
                work.depth += 1;
            } else {
                build_scalar(frame, field)?;
            }
        } else {
            let frame = work.frames[work.depth - 1].take().ok_or(Error::Value)?;
            work.depth -= 1;
            if work.depth == 0 {
                return match frame.value {
                    Built::JobRequest(request) => Ok(request),
                    _ => Err(Error::Value),
                };
            }
            let parent = work.frames[work.depth - 1].as_mut().ok_or(Error::Value)?;
            attach(&mut parent.value, frame.parent_field, frame.value)?;
        }
    }
    Err(Error::Value)
}
/// The actual decoded children stay affine with their caller's genuine payment.
/// No payment is returned while an owned DTO still lives.
pub struct DecodedRequest<P> {
    request: Option<JobRequest>,
    payment: ManuallyDrop<Option<P>>,
}
impl<P> DecodedRequest<P> {
    pub fn request(&self) -> &JobRequest {
        self.request.as_ref().expect("live exact decoded request")
    }
    /// Transfer both the same actual DTO and its prior owner to the fixed runtime.
    /// # Safety
    /// The caller must retain P through every actual moved DTO child and alias;
    /// published Job/Reader fields cannot outlive P. Dropping an ACK is not proof.
    pub unsafe fn into_source_parts(mut self) -> (JobRequest, P) {
        let request = self.request.take().expect("live exact request");
        let payment = ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        ))
        .expect("actual request payment");
        (request, payment)
    }
}
impl<P> Drop for DecodedRequest<P> {
    fn drop(&mut self) {
        drop(self.request.take());
        if !std::thread::panicking() {
            drop(ManuallyDrop::into_inner(std::mem::replace(
                &mut self.payment,
                ManuallyDrop::new(None),
            )));
        }
    }
}
pub fn decode_with_payment<P>(
    quote: DecodeQuote<'_>,
    pay: impl FnOnce(&DecodeQuote<'_>) -> Result<P, Error>,
) -> Result<DecodedRequest<P>, Error> {
    let payment = ManuallyDrop::new(Some(pay(&quote)?));
    let request = build(quote.raw)?;
    Ok(DecodedRequest {
        request: Some(request),
        payment,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use std::{cell::Cell, rc::Rc};
    #[test]
    fn actual_native_submit_builds_generated_types_only_after_exact_payment() {
        let request = JobRequest {
            request: 7,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                context: Some(CallContext {
                    worker_epoch: Some("epoch".into()),
                    connection_epoch: 1,
                }),
                owner: Some(OwnerReference {
                    kind: 2,
                    window_id: Some("window".into()),
                    owner_id: Some("open".into()),
                }),
                operation_key: Some("parquet.open".into()),
                inline_private_json: b"{}".to_vec(),
                source_reference: Some("source".into()),
                source_authority: Some(SourceAuthority {
                    source_reference: Some("source".into()),
                    scope: Some(source_authority::Scope::ReaderRange(Box::new(
                        ReaderRangeSourceAuthority {
                            metadata_descriptor_ticket: Some(
                                "0123456789abcdef0123456789abcdef".into(),
                            ),
                        },
                    ))),
                }),
                ..Default::default()
            }))),
        };
        let bytes = request.encode_to_vec();
        let quote = preflight(&bytes).unwrap();
        assert!(quote.heap_allocations() > 2);
        let paid = Cell::new(false);
        let decoded = decode_with_payment(quote, |quote| {
            assert!(quote.heap_layout().unwrap().size() > 0);
            paid.set(true);
            Ok(())
        })
        .unwrap();
        assert!(paid.get());
        assert_eq!(decoded.request(), &request);
        assert_eq!(decoded.request().encode_to_vec(), bytes);
    }
    #[test]
    fn malformed_duplicate_unknown_and_refused_source_never_build_owned_message() {
        for bytes in [
            &[8, 1, 8, 2, 34, 0][..],
            &[8, 1, 88, 1][..],
            &[8, 1, 34, 2, 10, 8][..],
        ] {
            assert!(preflight(bytes).is_err());
        }
        let request = JobRequest {
            request: 1,
            body: Some(job_request::Body::Cancel(CancelJobRequest {
                job: Some(JobReference {
                    job_id: Some("job".into()),
                }),
                ..Default::default()
            })),
        };
        let raw = request.encode_to_vec();
        let quote = preflight(&raw).unwrap();
        let called = Cell::new(0);
        assert!(
            decode_with_payment::<()>(quote, |_| {
                called.set(called.get() + 1);
                Err(Error::Bound)
            })
            .is_err()
        );
        assert_eq!(called.get(), 1);
    }
    #[test]
    fn decoder_payment_outlives_actual_owned_children_and_moves_once() {
        struct Paid(Rc<Cell<usize>>);
        impl Drop for Paid {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let request = JobRequest {
            request: 3,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("job".into()),
            })),
        };
        let raw = request.encode_to_vec();
        let count = Rc::new(Cell::new(0));
        let decoded =
            decode_with_payment(preflight(&raw).unwrap(), |_| Ok(Paid(count.clone()))).unwrap();
        assert_eq!(count.get(), 0);
        drop(decoded);
        assert_eq!(count.get(), 1);
    }
    fn policy_values() -> Vec<PolicyValue> {
        vec![
            PolicyValue {
                key: Some("é".into()),
                value: Some(policy_value::Value::UnsignedInteger(9)),
            },
            PolicyValue {
                key: Some("é".into()),
                value: Some(policy_value::Value::Boolean(true)),
            },
            PolicyValue {
                key: Some("é".into()),
                value: Some(policy_value::Value::Decimal("é".into())),
            },
            PolicyValue {
                key: Some("é".into()),
                value: Some(policy_value::Value::Text("é".into())),
            },
            PolicyValue {
                key: Some("é".into()),
                value: Some(policy_value::Value::Unset(true)),
            },
        ]
    }
    fn paid_system_roundtrip(expected: JobRequest) {
        use crate::native_job_event_decode::tests as audit;
        let raw = expected.encode_to_vec();
        audit::source_audit_begin();
        let quote = preflight(&raw).unwrap();
        let bytes = quote.heap_layout().unwrap().size();
        let allocations = quote.heap_allocations();
        let decoded = decode_with_payment(quote, |_| Ok(audit::source_audit_paid())).unwrap();
        audit::source_audit_assert_constructed(bytes, allocations);
        assert_eq!(decoded.request(), &expected);
        drop(decoded);
        audit::source_audit_finish(1);
    }
    #[test]
    fn actual_system_all_twenty_one_types_and_each_control_have_exact_prepaid_children_zero_realloc_and_last_free()
     {
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                owner: Some(OwnerReference {
                    kind: 9,
                    window_id: Some("é".into()),
                    owner_id: Some("é".into()),
                }),
                session: Some(SessionReference {
                    session_id: Some("é".into()),
                }),
                operation_key: Some("é".into()),
                function_id: Some("é".into()),
                inline_private_json: vec![7; 3],
                staged_input: Some(TransferReference {
                    transfer_id: Some("é".into()),
                    encoded_bytes: 9,
                    object_sha256: vec![7; 3],
                }),
                policy: Some(JobPolicySnapshot {
                    settings_revision: Some("é".into()),
                    policy_schema_sha256: Some("é".into()),
                    values: policy_values(),
                }),
                source_reference: Some("é".into()),
                connection_revision: Some("é".into()),
                source_authority: Some(SourceAuthority {
                    source_reference: Some("é".into()),
                    scope: Some(source_authority::Scope::ReaderRange(Box::new(
                        ReaderRangeSourceAuthority {
                            metadata_descriptor_ticket: Some("é".into()),
                        },
                    ))),
                }),
                query_settings_json: Some(vec![7; 3]),
                output_authority: Some(DelegatedOutputAuthority {
                    authority_id: Some("é".into()),
                    owner_window_id: Some("é".into()),
                    generation_id: Some("é".into()),
                    worker_group_id: Some("é".into()),
                    process_epoch: Some("é".into()),
                    function_id: Some("é".into()),
                    operation_key: Some("é".into()),
                    canonical_parent: vec![7; 3],
                    parent_device: 9,
                    parent_inode: 9,
                    child_name: Some("é".into()),
                    descriptor_ticket: Some("é".into()),
                    sandbox_extension: Some("é".into()),
                }),
            }))),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Credentials(SupplyCredentialsRequest {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                job: Some(JobReference {
                    job_id: Some("é".into()),
                }),
                readiness_nonce: Some("é".into()),
                source_reference: Some("é".into()),
                connection_revision: Some("é".into()),
                credential_generation: Some("é".into()),
                availability: 9,
                material: Some(CredentialMaterial {
                    kind: 9,
                    access_key_id: vec![7; 3],
                    secret_access_key: vec![7; 3],
                    session_token: vec![7; 3],
                    expires_unix_seconds: Some(9),
                }),
                unavailable_code: Some("é".into()),
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Cancel(CancelJobRequest {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                job: Some(JobReference {
                    job_id: Some("é".into()),
                }),
                cancellation_nonce: Some("é".into()),
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Acknowledge(ResultReference {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                job: Some(JobReference {
                    job_id: Some("é".into()),
                }),
                result_id: Some("é".into()),
                encoded_bytes: 9,
                object_sha256: vec![7; 3],
                published_session: Some(SessionReference {
                    session_id: Some("é".into()),
                }),
                call_policy: Some(CallPolicySnapshot {
                    settings_revision: Some("é".into()),
                    policy_schema_sha256: Some("é".into()),
                    values: policy_values(),
                }),
                query_run_envelope_json: Some(vec![7; 3]),
                generation_result_envelope_json: Some(vec![7; 3]),
                evidence_segment: Some(EvidenceSegmentReference {
                    encoded_bytes: 9,
                    chunks: 9,
                    segment_sha256: vec![7; 3],
                }),
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Discard(ResultReference {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                job: Some(JobReference {
                    job_id: Some("é".into()),
                }),
                result_id: Some("é".into()),
                encoded_bytes: 9,
                object_sha256: vec![7; 3],
                published_session: Some(SessionReference {
                    session_id: Some("é".into()),
                }),
                call_policy: Some(CallPolicySnapshot {
                    settings_revision: Some("é".into()),
                    policy_schema_sha256: Some("é".into()),
                    values: policy_values(),
                }),
                query_run_envelope_json: Some(vec![7; 3]),
                generation_result_envelope_json: Some(vec![7; 3]),
                evidence_segment: Some(EvidenceSegmentReference {
                    encoded_bytes: 9,
                    chunks: 9,
                    segment_sha256: vec![7; 3],
                }),
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("é".into()),
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::ReaderRange(SupplyReaderRangeRequest {
                context: Some(CallContext {
                    worker_epoch: Some("é".into()),
                    connection_epoch: 9,
                }),
                job: Some(JobReference {
                    job_id: Some("é".into()),
                }),
                descriptor_ticket: Some("é".into()),
                grant_frame: vec![7; 3],
                readiness_nonce: vec![7; 3],
            })),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::ReaderPartition(
                SupplyReaderPartitionRequest {
                    context: Some(CallContext {
                        worker_epoch: Some("é".into()),
                        connection_epoch: 9,
                    }),
                    job: Some(JobReference {
                        job_id: Some("é".into()),
                    }),
                    readiness_nonce: vec![7; 3],
                    partition_grant: vec![7; 3],
                },
            )),
        });
        paid_system_roundtrip(JobRequest {
            request: 9,
            body: Some(job_request::Body::ReaderCompletion(
                SupplyReaderCompletionRequest {
                    context: Some(CallContext {
                        worker_epoch: Some("é".into()),
                        connection_epoch: 9,
                    }),
                    job: Some(JobReference {
                        job_id: Some("é".into()),
                    }),
                    completion_receipt: vec![7; 3],
                },
            )),
        });
    }
    #[test]
    fn actual_system_refused_payment_and_malformed_native_frames_construct_zero_owned_children() {
        use crate::native_job_event_decode::tests as audit;
        let request = JobRequest {
            request: 1,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("job".into()),
            })),
        };
        let raw = request.encode_to_vec();
        audit::source_audit_begin();
        let quote = preflight(&raw).unwrap();
        assert!(
            decode_with_payment::<audit::SourceAuditPayment>(quote, |_| Err(Error::Bound)).is_err()
        );
        audit::source_audit_assert_constructed(0, 0);
        audit::source_audit_finish(0);
        for bytes in [
            &[8, 1, 8, 2, 34, 0][..],
            &[8, 1, 88, 1][..],
            &[8, 1, 34, 2, 10, 8][..],
            &[8, 1, 58, 3, 10, 1, 255][..],
        ] {
            audit::source_audit_begin();
            let refused = preflight(bytes).is_err();
            audit::source_audit_assert_constructed(0, 0);
            audit::source_audit_finish(0);
            assert!(refused);
        }
    }
    #[test]
    fn actual_system_original_full_64k_request_body_is_preserved_and_oversize_refuses_before_ctor()
    {
        let mut expected = JobRequest {
            request: 1,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                inline_private_json: vec![b'x'; crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES - 32],
                ..Default::default()
            }))),
        };
        loop {
            let size = expected.encoded_len();
            if size == crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
                break;
            }
            let Some(job_request::Body::Submit(submit)) = &mut expected.body else {
                panic!("actual Submit")
            };
            if size < crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
                submit.inline_private_json.resize(
                    submit.inline_private_json.len() + crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES
                        - size,
                    b'x',
                );
            } else {
                submit.inline_private_json.truncate(
                    submit.inline_private_json.len()
                        - (size - crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES),
                );
            }
        }
        paid_system_roundtrip(expected.clone());
        let Some(job_request::Body::Submit(submit)) = &mut expected.body else {
            panic!("actual Submit")
        };
        submit.inline_private_json.push(b'x');
        let raw = expected.encode_to_vec();
        use crate::native_job_event_decode::tests as audit;
        audit::source_audit_begin();
        let refused = preflight(&raw).is_err();
        audit::source_audit_assert_constructed(0, 0);
        audit::source_audit_finish(0);
        assert!(refused);
    }
}

/// Allocation-free upper envelope of the ACTUAL canonical decoder. Every
/// copied String/bytes payload is disjoint raw input. Each repeated PolicyValue
/// needs at least its tag+length (two bytes), across both snapshot kinds. Only
/// Submit and ReaderRangeSourceAuthority use heap Boxes in this decoder.
/// This is source data, never an amount accepted as original payment.
pub fn owned_heap_source_upper_layout() -> Result<Layout, Error> {
    let raw = crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES;
    let repeated = Layout::array::<PolicyValue>(raw / 2).map_err(|_| Error::Bound)?;
    let boxes = [
        Layout::new::<SubmitJobRequest>(),
        Layout::new::<ReaderRangeSourceAuthority>(),
    ];
    let mut bytes = raw.checked_add(repeated.size()).ok_or(Error::Bound)?;
    let mut align = repeated.align();
    for layout in boxes {
        bytes = bytes.checked_add(layout.size()).ok_or(Error::Bound)?;
        align = align.max(layout.align());
    }
    Layout::from_size_align(bytes, align).map_err(|_| Error::Bound)
}
#[cfg(test)]
mod source_envelope_tests {
    #[test]
    fn canonical_max_repeated_empty_values_remain_inside_source_heap_envelope() {
        // JobRequest.Submit.policy.values: each empty entry is exactly two
        // encoded bytes. Complete nested length framing uses actual Prost.
        use crate::grpc_wire::{
            JobPolicySnapshot, JobRequest, PolicyValue, SubmitJobRequest, job_request,
        };
        use prost::Message;
        let policy = JobPolicySnapshot {
            values: vec![
                PolicyValue::default();
                (crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES - 64) / 2
            ],
            ..JobPolicySnapshot::default()
        };
        let request = JobRequest {
            request: 1,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                policy: Some(policy),
                ..Default::default()
            }))),
        };
        let raw = request.encode_to_vec();
        assert!(raw.len() <= crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
        let actual = super::preflight(&raw).unwrap().heap_layout().unwrap();
        let upper = super::owned_heap_source_upper_layout().unwrap();
        assert!(actual.size() <= upper.size());
        assert!(actual.align() <= upper.align());
    }
}
