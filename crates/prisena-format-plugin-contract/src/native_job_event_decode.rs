//! Exact owned construction for the private coherent JobEvent source.
//! Pure wire validation/quantities confer no original, Source profile or money.
//! The real Host must pay validation working storage before preflight, then the
//! exact heap + construction working set from its independently matched original
//! BEFORE calling decode_with_payment. Ordinary Prost paths remain separate.
use crate::grpc_wire::*;
use crate::native_protobuf_view::{Error, Field, Fields, require_singular};
use std::{alloc::Layout, mem::ManuallyDrop};

const MAX_DEPTH: usize = 5;
#[derive(Clone, Copy, Debug)]
enum Kind {
    JobEvent,
    JobAck,
    JobReference,
    ControlAck,
    RejectedJobRequest,
    JobSnapshot,
    JobProgress,
    JobFailure,
    OperationDiagnostic,
    ResultReference,
    CallContext,
    SessionReference,
    CallPolicySnapshot,
    PolicyValue,
    EvidenceSegmentReference,
    CredentialRequest,
    WorkerJobTiming,
    ReaderReadiness,
    ReaderFormatRequirements,
}
#[derive(Clone, Copy, Debug, Default)]
struct HeapPlan {
    bytes: usize,
    alignment: usize,
    allocations: usize,
    call_policy_seen: bool,
}
impl HeapPlan {
    fn add(&mut self, layout: Layout) -> Result<(), Error> {
        if layout.size() != 0 {
            self.bytes = self.bytes.checked_add(layout.size()).ok_or(Error::Bound)?;
            self.alignment = self.alignment.max(layout.align());
            self.allocations = self.allocations.checked_add(1).ok_or(Error::Bound)?;
        }
        Ok(())
    }
    fn add_bytes(&mut self, bytes: usize) -> Result<(), Error> {
        self.add(Layout::array::<u8>(bytes).map_err(|_| Error::Bound)?)
    }
    fn layout(&self) -> Result<Layout, Error> {
        Layout::from_size_align(self.bytes, self.alignment.max(1)).map_err(|_| Error::Bound)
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
/// Exact explicit bounded validation stack; caller pays this source storage
/// before raw grammar inspection. No recursive Rust parsing stack is used.
pub fn validation_working_layout() -> Layout {
    Layout::new::<ValidateWork<'static>>()
}
/// Exact explicit bounded generated-DTO construction stack, paid before any
/// String/Vec/Box constructor. Not inferred from encoded body length.
pub fn construction_working_layout() -> Layout {
    Layout::new::<BuildWork<'static>>()
}
/// Read-only source-derived constructor plan for this immutable bounded input.
pub struct DecodeQuote<'a> {
    raw: &'a [u8],
    heap: HeapPlan,
}
impl std::fmt::Debug for DecodeQuote<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodeQuote")
            .field("heap_bytes", &self.heap.bytes)
            .field("allocations", &self.heap.allocations)
            .finish_non_exhaustive()
    }
}
impl DecodeQuote<'_> {
    /// Sum of exact actual child constructor Layouts, never encoded-body pricing.
    pub fn heap_layout(&self) -> Result<Layout, Error> {
        self.heap.layout()
    }
    /// Pure selected-producer subset predicate over this immutable private
    /// quote. Callers still require actual producer/artifact/original binding.
    pub fn matches_selected_job_channel_source(&self) -> bool {
        !self.heap.call_policy_seen
    }
    /// Number of actual nonempty String/Vec and Box constructors.
    pub fn heap_allocations(&self) -> usize {
        self.heap.allocations
    }
}
fn validate_field<'a>(
    frame: &mut ValidateFrame<'a>,
    field: Field<'a>,
    plan: &mut HeapPlan,
) -> Result<Option<(Kind, &'a [u8])>, Error> {
    match frame.kind {
        Kind::JobEvent => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::JobAck, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                plan.add(Layout::new::<JobSnapshot>())?;
                return Ok(Some((Kind::JobSnapshot, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobAck => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::ControlAck, field.bytes()?)));
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                return Ok(Some((Kind::RejectedJobRequest, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::ControlAck => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::RejectedJobRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobSnapshot => match field.number {
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobProgress, field.bytes()?)));
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobFailure, field.bytes()?)));
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::ResultReference, field.bytes()?)));
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::CredentialRequest, field.bytes()?)));
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            11 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            12 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::WorkerJobTiming, field.bytes()?)));
            }
            13 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::ReaderReadiness, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobProgress => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.uint32()?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.uint32()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::JobFailure => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::OperationDiagnostic, field.bytes()?)));
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.boolean()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::OperationDiagnostic => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.int32()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.boolean()?;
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
                plan.add_bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::SessionReference, field.bytes()?)));
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.call_policy_seen = true;
                return Ok(Some((Kind::CallPolicySnapshot, field.bytes()?)));
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            10 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            11 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::EvidenceSegmentReference, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CallContext => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::SessionReference => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CallPolicySnapshot => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            3 => {
                frame.repeated = frame.repeated.checked_add(1).ok_or(Error::Bound)?;
                return Ok(Some((Kind::PolicyValue, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::PolicyValue => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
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
                plan.add_bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                plan.add_bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                require_singular(&mut frame.oneof, 1)?;
                let _ = field.boolean()?;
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
                plan.add_bytes(field.bytes()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::CredentialRequest => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::WorkerJobTiming => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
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
                let _ = field.varint()?;
            }
            12 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            13 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Kind::ReaderReadiness => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::JobReference, field.bytes()?)));
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.text()?.len())?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            8 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            9 => {
                require_singular(&mut frame.seen, field.number)?;
                return Ok(Some((Kind::ReaderFormatRequirements, field.bytes()?)));
            }
            _ => return Err(Error::Unknown),
        },
        Kind::ReaderFormatRequirements => match field.number {
            1 => {
                require_singular(&mut frame.seen, field.number)?;
                plan.add_bytes(field.bytes()?.len())?;
            }
            2 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            3 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            4 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            5 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            6 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            7 => {
                require_singular(&mut frame.seen, field.number)?;
                let _ = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
    }
    Ok(None)
}
/// Validate exact known-field canonical wire without constructing any owned DTO.
/// Caller independently pays validation_working_layout before entering native use.
pub fn preflight(raw: &[u8]) -> Result<DecodeQuote<'_>, Error> {
    if raw.is_empty() || raw.len() > crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
        return Err(Error::Bound);
    }
    let mut plan = HeapPlan::default();
    let mut work = ValidateWork {
        frames: std::array::from_fn(|_| None),
        depth: 1,
    };
    work.frames[0] = Some(ValidateFrame {
        kind: Kind::JobEvent,
        fields: Fields::new(raw)?,
        seen: 0,
        oneof: 0,
        repeated: 0,
    });
    while work.depth != 0 {
        let frame = work.frames[work.depth - 1].as_mut().ok_or(Error::Value)?;
        if let Some(field) = frame.fields.next_field()? {
            if let Some((kind, raw)) = validate_field(frame, field, &mut plan)? {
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
            if let Kind::CallPolicySnapshot = frame.kind {
                plan.add(Layout::array::<PolicyValue>(frame.repeated).map_err(|_| Error::Bound)?)?;
            }
            work.depth -= 1;
        }
    }
    Ok(DecodeQuote { raw, heap: plan })
}
/// Pure constructor census for the selected Worker Job-channel producer.
/// It grants neither producer/artifact qualification nor original currency.
/// JobRecord::snapshot constructs result.call_policy=None; policy snapshots
/// attach only to input ResultReferences in a separate command path. Thus this
/// particular producer has no PolicyValue Vec constructor. The generic codec
/// below continues to accept that branch for other independent consumers.
///
/// All owned String/Vec<u8> leaf payloads are disjoint wire slices, so their
/// combined constructor bytes cannot exceed the unchanged 64KiB wire cap.
/// There is separately at most ONE actual JobSnapshot Box constructor. These
/// are two source families, not a received length used as an invoice.
pub fn selected_job_channel_heap_constructor_bounds() -> [Layout; 2] {
    [
        Layout::array::<u8>(crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES)
            .expect("fixed bounded wire leaves"),
        Layout::new::<JobSnapshot>(),
    ]
}
/// No-allocation source-subset check before any DTO constructor. The actual
/// Host separately binds this selected producer's artifact/source cohort and
/// actual canonical original. Calling this data parser cannot qualify either.
/// Unknown future producer branches fail closed instead of funding a generic
/// codec's broader schema. Diagnostics and the original 64KiB body cap remain.
pub fn preflight_selected_job_channel(raw: &[u8]) -> Result<DecodeQuote<'_>, Error> {
    let quote = preflight(raw)?;
    if quote.heap.call_policy_seen {
        return Err(Error::Value);
    }
    Ok(quote)
}
enum Built {
    JobEvent(JobEvent),
    JobAck(JobAck),
    JobReference(JobReference),
    ControlAck(ControlAck),
    RejectedJobRequest(RejectedJobRequest),
    // This is the SAME unique Snapshot Box already enumerated in HeapPlan.
    // Build it after prior payment and move it unchanged into JobEvent;
    // no second helper Box or new constructor is introduced for enum sizing.
    JobSnapshot(Box<JobSnapshot>),
    JobProgress(JobProgress),
    JobFailure(JobFailure),
    OperationDiagnostic(OperationDiagnostic),
    ResultReference(ResultReference),
    CallContext(CallContext),
    SessionReference(SessionReference),
    CallPolicySnapshot(CallPolicySnapshot),
    PolicyValue(PolicyValue),
    EvidenceSegmentReference(EvidenceSegmentReference),
    CredentialRequest(CredentialRequest),
    WorkerJobTiming(WorkerJobTiming),
    ReaderReadiness(ReaderReadiness),
    ReaderFormatRequirements(ReaderFormatRequirements),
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
fn repeated_count(raw: &[u8], number: u32) -> Result<usize, Error> {
    let mut fields = Fields::new(raw)?;
    let mut count = 0usize;
    while let Some(field) = fields.next_field()? {
        if field.number == number {
            count = count.checked_add(1).ok_or(Error::Bound)?;
        }
    }
    Ok(count)
}
fn build_frame(kind: Kind, raw: &[u8], parent_field: u32) -> Result<BuildFrame<'_>, Error> {
    let value = match kind {
        Kind::JobEvent => Built::JobEvent(JobEvent::default()),
        Kind::JobAck => Built::JobAck(JobAck::default()),
        Kind::JobReference => Built::JobReference(JobReference::default()),
        Kind::ControlAck => Built::ControlAck(ControlAck::default()),
        Kind::RejectedJobRequest => Built::RejectedJobRequest(RejectedJobRequest::default()),
        Kind::JobSnapshot => Built::JobSnapshot(Box::default()),
        Kind::JobProgress => Built::JobProgress(JobProgress::default()),
        Kind::JobFailure => Built::JobFailure(JobFailure::default()),
        Kind::OperationDiagnostic => Built::OperationDiagnostic(OperationDiagnostic::default()),
        Kind::ResultReference => Built::ResultReference(ResultReference::default()),
        Kind::CallContext => Built::CallContext(CallContext::default()),
        Kind::SessionReference => Built::SessionReference(SessionReference::default()),
        Kind::CallPolicySnapshot => Built::CallPolicySnapshot(CallPolicySnapshot {
            values: Vec::with_capacity(repeated_count(raw, 3)?),
            ..Default::default()
        }),
        Kind::PolicyValue => Built::PolicyValue(PolicyValue::default()),
        Kind::EvidenceSegmentReference => {
            Built::EvidenceSegmentReference(EvidenceSegmentReference::default())
        }
        Kind::CredentialRequest => Built::CredentialRequest(CredentialRequest::default()),
        Kind::WorkerJobTiming => Built::WorkerJobTiming(WorkerJobTiming::default()),
        Kind::ReaderReadiness => Built::ReaderReadiness(ReaderReadiness::default()),
        Kind::ReaderFormatRequirements => {
            Built::ReaderFormatRequirements(ReaderFormatRequirements::default())
        }
    };
    Ok(BuildFrame {
        kind,
        fields: Fields::new(raw)?,
        parent_field,
        value,
    })
}
fn build_scalar(frame: &mut BuildFrame<'_>, field: Field<'_>) -> Result<(), Error> {
    match &mut frame.value {
        Built::JobEvent(_) => return Err(Error::Unknown),
        Built::JobAck(value) => match field.number {
            1 => {
                value.request = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobReference(value) => match field.number {
            1 => {
                value.job_id = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::ControlAck(value) => match field.number {
            1 => {
                value.disposition = field.int32()?;
            }
            2 => {
                value.state_revision = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::RejectedJobRequest(value) => match field.number {
            1 => {
                value.code = field.int32()?;
            }
            2 => {
                value.message = field.text()?.to_owned();
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobSnapshot(value) => match field.number {
            3 => {
                value.state = field.int32()?;
            }
            4 => {
                value.result_disposition = field.int32()?;
            }
            9 => {
                value.job_policy_revision = Some(field.text()?.to_owned());
            }
            10 => {
                value.admission_policy_revision = Some(field.text()?.to_owned());
            }
            11 => {
                value.generation_output_disposition = field.int32()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobProgress(value) => match field.number {
            1 => {
                value.phase = Some(field.text()?.to_owned());
            }
            2 => {
                value.completed = Some(field.text()?.to_owned());
            }
            3 => {
                value.total = Some(field.text()?.to_owned());
            }
            4 => {
                value.current_table = Some(field.text()?.to_owned());
            }
            5 => {
                value.current_format = Some(field.text()?.to_owned());
            }
            6 => {
                value.acknowledged_rows = Some(field.varint()?);
            }
            7 => {
                value.completed_outputs = Some(field.uint32()?);
            }
            8 => {
                value.total_outputs = Some(field.uint32()?);
            }
            _ => return Err(Error::Unknown),
        },
        Built::JobFailure(value) => match field.number {
            1 => {
                value.code = Some(field.text()?.to_owned());
            }
            2 => {
                value.subject = Some(field.text()?.to_owned());
            }
            4 => {
                value.detail_omitted = field.boolean()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::OperationDiagnostic(value) => match field.number {
            1 => {
                value.stage = field.int32()?;
            }
            2 => {
                value.message = field.text()?.to_owned();
            }
            3 => {
                value.truncated = field.boolean()?;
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
        Built::CallContext(value) => match field.number {
            1 => {
                value.worker_epoch = Some(field.text()?.to_owned());
            }
            2 => {
                value.connection_epoch = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
        Built::SessionReference(value) => match field.number {
            1 => {
                value.session_id = Some(field.text()?.to_owned());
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
        Built::CredentialRequest(value) => match field.number {
            2 => {
                value.readiness_nonce = Some(field.text()?.to_owned());
            }
            3 => {
                value.source_reference = Some(field.text()?.to_owned());
            }
            4 => {
                value.connection_revision = Some(field.text()?.to_owned());
            }
            _ => return Err(Error::Unknown),
        },
        Built::WorkerJobTiming(value) => match field.number {
            1 => {
                value.execution_micros = Some(field.varint()?);
            }
            2 => {
                value.finalization_micros = Some(field.varint()?);
            }
            3 => {
                value.private_result_bytes = Some(field.varint()?);
            }
            4 => {
                value.open_source_micros = Some(field.varint()?);
            }
            5 => {
                value.open_read_micros = Some(field.varint()?);
            }
            6 => {
                value.open_decode_micros = Some(field.varint()?);
            }
            7 => {
                value.open_capture_micros = Some(field.varint()?);
            }
            8 => {
                value.open_document_micros = Some(field.varint()?);
            }
            9 => {
                value.query_queue_wait_micros = Some(field.varint()?);
            }
            10 => {
                value.query_plan_micros = Some(field.varint()?);
            }
            11 => {
                value.query_execute_micros = Some(field.varint()?);
            }
            12 => {
                value.query_encode_micros = Some(field.varint()?);
            }
            13 => {
                value.query_metrics_micros = Some(field.varint()?);
            }
            _ => return Err(Error::Unknown),
        },
        Built::ReaderReadiness(value) => match field.number {
            2 => {
                value.readiness_nonce = field.bytes()?.to_vec();
            }
            3 => {
                value.source_reference = Some(field.text()?.to_owned());
            }
            4 => {
                value.connection_revision = Some(field.text()?.to_owned());
            }
            5 => {
                value.worker_epoch = Some(field.text()?.to_owned());
            }
            6 => {
                value.source_readiness = field.bytes()?.to_vec();
            }
            7 => {
                value.witness_fingerprint = field.bytes()?.to_vec();
            }
            8 => {
                value.metadata_profile_digest = field.bytes()?.to_vec();
            }
            _ => return Err(Error::Unknown),
        },
        Built::ReaderFormatRequirements(value) => match field.number {
            1 => {
                value.execution_profile_digest = field.bytes()?.to_vec();
            }
            2 => {
                value.planning_bytes = field.varint()?;
            }
            3 => {
                value.working_bytes = field.varint()?;
            }
            4 => {
                value.quarantine_bytes = field.varint()?;
            }
            5 => {
                value.control_bytes = field.varint()?;
            }
            6 => {
                value.control_ipc_bytes = field.varint()?;
            }
            7 => {
                value.output_ipc_bytes = field.varint()?;
            }
            _ => return Err(Error::Unknown),
        },
    }
    Ok(())
}
fn child(kind: Kind, field: Field<'_>) -> Result<Option<(Kind, &[u8])>, Error> {
    match (kind, field.number) {
        (Kind::JobEvent, 1) => Ok(Some((Kind::JobAck, field.bytes()?))),
        (Kind::JobEvent, 2) => Ok(Some((Kind::JobSnapshot, field.bytes()?))),
        (Kind::JobAck, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::JobAck, 3) => Ok(Some((Kind::ControlAck, field.bytes()?))),
        (Kind::JobAck, 4) => Ok(Some((Kind::RejectedJobRequest, field.bytes()?))),
        (Kind::JobSnapshot, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::JobSnapshot, 5) => Ok(Some((Kind::JobProgress, field.bytes()?))),
        (Kind::JobSnapshot, 6) => Ok(Some((Kind::JobFailure, field.bytes()?))),
        (Kind::JobSnapshot, 7) => Ok(Some((Kind::ResultReference, field.bytes()?))),
        (Kind::JobSnapshot, 8) => Ok(Some((Kind::CredentialRequest, field.bytes()?))),
        (Kind::JobSnapshot, 12) => Ok(Some((Kind::WorkerJobTiming, field.bytes()?))),
        (Kind::JobSnapshot, 13) => Ok(Some((Kind::ReaderReadiness, field.bytes()?))),
        (Kind::JobFailure, 3) => Ok(Some((Kind::OperationDiagnostic, field.bytes()?))),
        (Kind::ResultReference, 1) => Ok(Some((Kind::CallContext, field.bytes()?))),
        (Kind::ResultReference, 2) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::ResultReference, 7) => Ok(Some((Kind::SessionReference, field.bytes()?))),
        (Kind::ResultReference, 8) => Ok(Some((Kind::CallPolicySnapshot, field.bytes()?))),
        (Kind::ResultReference, 11) => Ok(Some((Kind::EvidenceSegmentReference, field.bytes()?))),
        (Kind::CallPolicySnapshot, 3) => Ok(Some((Kind::PolicyValue, field.bytes()?))),
        (Kind::CredentialRequest, 1) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::ReaderReadiness, 1) => Ok(Some((Kind::JobReference, field.bytes()?))),
        (Kind::ReaderReadiness, 9) => Ok(Some((Kind::ReaderFormatRequirements, field.bytes()?))),
        _ => Ok(None),
    }
}
fn attach(parent: &mut Built, field: u32, child: Built) -> Result<(), Error> {
    match (parent, field, child) {
        (Built::JobEvent(parent), 1, Built::JobAck(child)) => {
            parent.event = Some(job_event::Event::Ack(child));
            Ok(())
        }
        (Built::JobEvent(parent), 2, Built::JobSnapshot(child)) => {
            parent.event = Some(job_event::Event::Snapshot(child));
            Ok(())
        }
        (Built::JobAck(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::JobAck(parent), 3, Built::ControlAck(child)) => {
            parent.outcome = Some(job_ack::Outcome::Accepted(child));
            Ok(())
        }
        (Built::JobAck(parent), 4, Built::RejectedJobRequest(child)) => {
            parent.outcome = Some(job_ack::Outcome::Rejected(child));
            Ok(())
        }
        (Built::JobSnapshot(parent), 2, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 5, Built::JobProgress(child)) => {
            parent.progress = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 6, Built::JobFailure(child)) => {
            parent.failure = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 7, Built::ResultReference(child)) => {
            parent.result = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 8, Built::CredentialRequest(child)) => {
            parent.credential_request = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 12, Built::WorkerJobTiming(child)) => {
            parent.worker_timing = Some(child);
            Ok(())
        }
        (Built::JobSnapshot(parent), 13, Built::ReaderReadiness(child)) => {
            parent.reader_readiness = Some(child);
            Ok(())
        }
        (Built::JobFailure(parent), 3, Built::OperationDiagnostic(child)) => {
            parent.diagnostic = Some(child);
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
        (Built::CallPolicySnapshot(parent), 3, Built::PolicyValue(child)) => {
            parent.values.push(child);
            Ok(())
        }
        (Built::CredentialRequest(parent), 1, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::ReaderReadiness(parent), 1, Built::JobReference(child)) => {
            parent.job = Some(child);
            Ok(())
        }
        (Built::ReaderReadiness(parent), 9, Built::ReaderFormatRequirements(child)) => {
            parent.requirements = Some(child);
            Ok(())
        }
        _ => Err(Error::Value),
    }
}
fn build(raw: &[u8]) -> Result<JobEvent, Error> {
    let mut work = BuildWork {
        frames: std::array::from_fn(|_| None),
        depth: 1,
    };
    work.frames[0] = Some(build_frame(Kind::JobEvent, raw, 0)?);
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
                    Built::JobEvent(event) => Ok(event),
                    _ => Err(Error::Value),
                };
            }
            let parent = work.frames[work.depth - 1].as_mut().ok_or(Error::Value)?;
            attach(&mut parent.value, frame.parent_field, frame.value)?;
        }
    }
    Err(Error::Value)
}
/// Affine actual decoded children and their caller's original payment. The
/// payment covers child heap + temporary working storage, never an enclosing
/// Box/watch/account. Its outer storage is independently source-paid.
pub struct DecodedEvent<P> {
    event: Option<JobEvent>,
    payment: ManuallyDrop<Option<P>>,
}
impl<P> std::fmt::Debug for DecodedEvent<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedEvent").finish_non_exhaustive()
    }
}
impl<P> DecodedEvent<P> {
    pub fn event(&self) -> &JobEvent {
        self.event.as_ref().expect("live exact decoded event")
    }
}
impl<P> Drop for DecodedEvent<P> {
    fn drop(&mut self) {
        drop(self.event.take());
        if !std::thread::panicking() {
            drop(ManuallyDrop::into_inner(std::mem::replace(
                &mut self.payment,
                ManuallyDrop::new(None),
            )));
        }
    }
}
/// The payment callback runs exactly once before BuildWork or any owned DTO
/// constructor. It must reserve the exact quoted heap and working layouts from
/// the already independently matched native original; this helper supplies none.
pub fn decode_with_payment<P>(
    quote: DecodeQuote<'_>,
    pay: impl FnOnce(&DecodeQuote<'_>) -> Result<P, Error>,
) -> Result<DecodedEvent<P>, Error> {
    // Unknown construction failure or unwind retains the complete original
    // payment. A validated immutable source should build without fallible
    // parsing changes; such an invariant failure cannot silently return credit.
    let payment = ManuallyDrop::new(Some(pay(&quote)?));
    let event = build(quote.raw)?;
    Ok(DecodedEvent {
        event: Some(event),
        payment,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use prost::Message;
    use std::{
        alloc::{GlobalAlloc, System},
        cell::Cell,
    };
    #[derive(Clone, Copy)]
    struct Audit {
        active: bool,
        paid: bool,
        allocated: usize,
        freed: usize,
        before_payment: usize,
        reallocations: usize,
        live_bytes: usize,
        total_bytes: usize,
        returned: usize,
        fault: bool,
        slots: [(usize, usize); 512],
    }
    impl Audit {
        const fn empty() -> Self {
            Self {
                active: false,
                paid: false,
                allocated: 0,
                freed: 0,
                before_payment: 0,
                reallocations: 0,
                live_bytes: 0,
                total_bytes: 0,
                returned: 0,
                fault: false,
                slots: [(0, 0); 512],
            }
        }
    }
    thread_local! { static AUDIT:Cell<Audit>=const{Cell::new(Audit::empty())}; }
    struct Allocator;
    #[global_allocator]
    static ALLOCATOR: Allocator = Allocator;
    // SAFETY: forwards the exact original pointer/Layout to System. The finite
    // thread-local fixed-array oracle allocates no tracking memory, and is off
    // for every other test/thread. It supplies no application original/Source.
    unsafe impl GlobalAlloc for Allocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc(layout) };
            let _ = AUDIT.try_with(|audit| {
                let mut state = audit.get();
                if state.active && !pointer.is_null() {
                    state.allocated += 1;
                    state.total_bytes += layout.size();
                    state.live_bytes += layout.size();
                    if !state.paid {
                        state.before_payment += 1;
                    }
                    if let Some(slot) = state.slots.iter_mut().find(|slot| slot.0 == 0) {
                        *slot = (pointer as usize, layout.size());
                    } else {
                        state.fault = true;
                    }
                    audit.set(state);
                }
            });
            pointer
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) };
            let _ = AUDIT.try_with(|audit| {
                let mut state = audit.get();
                if state.active {
                    if let Some(slot) = state
                        .slots
                        .iter_mut()
                        .find(|slot| slot.0 == pointer as usize)
                    {
                        if slot.1 != layout.size() {
                            state.fault = true;
                        }
                        state.live_bytes = state.live_bytes.saturating_sub(slot.1);
                        *slot = (0, 0);
                        state.freed += 1;
                    }
                    audit.set(state);
                }
            });
        }
        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            // Native fixed construction is required to avoid this path. Keep a
            // real System implementation so a mutant reports a normal test RED.
            let next = unsafe { System.realloc(pointer, layout, size) };
            let _ = AUDIT.try_with(|audit| {
                let mut state = audit.get();
                if state.active {
                    state.reallocations += 1;
                    state.fault = true;
                    audit.set(state);
                }
            });
            next
        }
    }
    fn begin() {
        AUDIT.with(|audit| {
            let mut state = Audit::empty();
            state.active = true;
            audit.set(state);
        });
    }
    fn stop() -> Audit {
        AUDIT.with(|audit| {
            let mut state = audit.get();
            state.active = false;
            audit.set(state);
            state
        })
    }
    struct Payment;
    impl Drop for Payment {
        fn drop(&mut self) {
            AUDIT.with(|audit| {
                let mut state = audit.get();
                if state.live_bytes != 0 || state.slots.iter().any(|slot| slot.0 != 0) {
                    state.fault = true;
                }
                state.returned += 1;
                audit.set(state);
            });
        }
    }
    // Shared only with the sibling native-request decoder's finite source
    // tests. Production and the original Event oracle/cases remain unchanged.
    pub(crate) fn source_audit_begin() {
        begin();
    }
    pub(crate) fn source_audit_paid() -> SourceAuditPayment {
        AUDIT.with(|audit| {
            let mut state = audit.get();
            state.paid = true;
            audit.set(state);
        });
        SourceAuditPayment { _payment: Payment }
    }
    pub(crate) struct SourceAuditPayment {
        _payment: Payment,
    }
    pub(crate) fn source_audit_assert_constructed(bytes: usize, allocations: usize) {
        let state = AUDIT.with(Cell::get);
        assert_eq!(state.before_payment, 0);
        assert_eq!(state.reallocations, 0);
        assert_eq!(state.total_bytes, bytes);
        assert_eq!(state.allocated, allocations);
    }
    pub(crate) fn source_audit_finish(returned: usize) {
        let state = stop();
        assert!(!state.fault);
        assert_eq!(state.before_payment, 0);
        assert_eq!(state.reallocations, 0);
        assert_eq!(state.live_bytes, 0);
        assert_eq!(state.allocated, state.freed);
        assert_eq!(state.returned, returned);
    }
    fn paid_roundtrip(expected: JobEvent) {
        let wire = expected.encode_to_vec();
        begin();
        let quote = preflight(&wire).unwrap();
        let planned_bytes = quote.heap_layout().unwrap().size();
        let planned_allocations = quote.heap_allocations();
        let owner = decode_with_payment(quote, |_| {
            AUDIT.with(|audit| {
                let mut state = audit.get();
                state.paid = true;
                audit.set(state);
            });
            Ok(Payment)
        })
        .unwrap();
        let during = AUDIT.with(Cell::get);
        assert_eq!(during.before_payment, 0);
        assert_eq!(during.reallocations, 0);
        assert_eq!(during.allocated, planned_allocations);
        assert_eq!(during.total_bytes, planned_bytes);
        assert_eq!(owner.event(), &expected);
        drop(owner);
        let after = stop();
        assert!(!after.fault);
        assert_eq!(after.live_bytes, 0);
        assert_eq!(after.allocated, after.freed);
        assert_eq!(after.returned, 1);
    }
    fn job() -> JobReference {
        JobReference {
            job_id: Some("job-native".into()),
        }
    }
    fn full_snapshot() -> JobEvent {
        JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(JobSnapshot {
                job: Some(job()),
                state: JobState::Canceled as i32,
                result_disposition: ResultDisposition::Available as i32,
                progress: Some(JobProgress {
                    phase: Some("phase".into()),
                    completed: Some("3".into()),
                    total: Some("8".into()),
                    current_table: Some("table".into()),
                    current_format: Some("parquet".into()),
                    acknowledged_rows: Some(3),
                    completed_outputs: Some(1),
                    total_outputs: Some(2),
                }),
                failure: Some(JobFailure {
                    code: Some("cancelled".into()),
                    subject: Some("source".into()),
                    diagnostic: Some(OperationDiagnostic {
                        stage: 2,
                        message: "完整诊断".into(),
                        truncated: true,
                    }),
                    detail_omitted: true,
                }),
                result: Some(ResultReference {
                    context: Some(CallContext {
                        worker_epoch: Some("worker".into()),
                        connection_epoch: 9,
                    }),
                    job: Some(job()),
                    result_id: Some("result".into()),
                    encoded_bytes: 42,
                    object_sha256: vec![3; 32],
                    published_session: Some(SessionReference {
                        session_id: Some("session".into()),
                    }),
                    call_policy: Some(CallPolicySnapshot {
                        settings_revision: Some("revision".into()),
                        policy_schema_sha256: Some("schema".into()),
                        values: vec![
                            PolicyValue {
                                key: Some("u".into()),
                                value: Some(policy_value::Value::UnsignedInteger(7)),
                            },
                            PolicyValue {
                                key: Some("b".into()),
                                value: Some(policy_value::Value::Boolean(true)),
                            },
                            PolicyValue {
                                key: Some("d".into()),
                                value: Some(policy_value::Value::Decimal("1.25".into())),
                            },
                            PolicyValue {
                                key: Some("t".into()),
                                value: Some(policy_value::Value::Text("文本".into())),
                            },
                            PolicyValue {
                                key: Some("x".into()),
                                value: Some(policy_value::Value::Unset(true)),
                            },
                        ],
                    }),
                    query_run_envelope_json: Some(b"{\"query\":1}".to_vec()),
                    generation_result_envelope_json: Some(b"{\"generate\":1}".to_vec()),
                    evidence_segment: Some(EvidenceSegmentReference {
                        encoded_bytes: 128,
                        chunks: 1,
                        segment_sha256: vec![8; 32],
                    }),
                }),
                credential_request: Some(CredentialRequest {
                    job: Some(job()),
                    readiness_nonce: Some("nonce".into()),
                    source_reference: Some("source".into()),
                    connection_revision: Some("connection".into()),
                }),
                job_policy_revision: Some("job-policy".into()),
                admission_policy_revision: Some("admission-policy".into()),
                generation_output_disposition: GenerationOutputDisposition::Unknown as i32,
                worker_timing: Some(WorkerJobTiming {
                    execution_micros: Some(1),
                    finalization_micros: Some(2),
                    private_result_bytes: Some(3),
                    open_source_micros: Some(4),
                    open_read_micros: Some(5),
                    open_decode_micros: Some(6),
                    open_capture_micros: Some(7),
                    open_document_micros: Some(8),
                    query_queue_wait_micros: Some(9),
                    query_plan_micros: Some(10),
                    query_execute_micros: Some(11),
                    query_encode_micros: Some(12),
                    query_metrics_micros: Some(13),
                }),
                reader_readiness: Some(ReaderReadiness {
                    job: Some(job()),
                    readiness_nonce: vec![1; 32],
                    source_reference: Some("source".into()),
                    connection_revision: Some("connection".into()),
                    worker_epoch: Some("worker".into()),
                    source_readiness: vec![2; 32],
                    witness_fingerprint: vec![3; 32],
                    metadata_profile_digest: vec![4; 32],
                    requirements: Some(ReaderFormatRequirements {
                        execution_profile_digest: vec![5; 32],
                        planning_bytes: 1,
                        working_bytes: 2,
                        quarantine_bytes: 3,
                        control_bytes: 4,
                        control_ipc_bytes: 5,
                        output_ipc_bytes: 6,
                    }),
                }),
            }))),
        }
    }
    #[test]
    fn actual_all_field_snapshot_and_both_ack_paths_have_exact_system_constructors_and_free_before_payment()
     {
        paid_roundtrip(full_snapshot());
        paid_roundtrip(JobEvent {
            event: Some(job_event::Event::Ack(JobAck {
                request: 3,
                job: Some(job()),
                outcome: Some(job_ack::Outcome::Accepted(ControlAck {
                    disposition: AckDisposition::Accepted as i32,
                    state_revision: Some("revision".into()),
                })),
            })),
        });
        paid_roundtrip(JobEvent {
            event: Some(job_event::Event::Ack(JobAck {
                request: 4,
                job: None,
                outcome: Some(job_ack::Outcome::Rejected(RejectedJobRequest {
                    code: 14,
                    message: "source unavailable".into(),
                })),
            })),
        });
    }
    #[test]
    fn payment_refusal_and_all_canonical_rejections_construct_zero_owned_values() {
        let wire = full_snapshot().encode_to_vec();
        begin();
        let quote = preflight(&wire).unwrap();
        assert!(matches!(
            decode_with_payment::<Payment>(quote, |_| Err(Error::Bound)),
            Err(Error::Bound)
        ));
        let result = stop();
        assert_eq!(result.allocated, 0);
        assert_eq!(result.returned, 0);
        let corpus: [&[u8]; 8] = [
            &[],
            &[0],
            &[24, 1],
            &[10, 4, 8, 1, 8, 1],
            &[10, 2, 8, 0x80],
            &[10, 3, 34, 1, 255],
            &[10, 2, 32, 1],
            &[10, 0, 18, 0],
        ];
        for raw in corpus {
            begin();
            let rejected = preflight(raw).is_err();
            let result = stop();
            assert!(rejected, "known malformed canonical event accepted");
            assert_eq!(result.allocated, 0);
            assert_eq!(result.returned, 0);
        }
    }
    #[test]
    fn original_full_64k_protobuf_body_limit_is_preserved_and_oversize_is_refused_before_constructor()
     {
        let mut event = JobEvent {
            event: Some(job_event::Event::Ack(JobAck {
                request: 1,
                job: None,
                outcome: Some(job_ack::Outcome::Rejected(RejectedJobRequest {
                    code: 14,
                    message: "x".repeat(crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES - 16),
                })),
            })),
        };
        for _ in 0..4 {
            let length = event.encoded_len();
            let job_event::Event::Ack(ack) = event.event.as_mut().unwrap() else {
                unreachable!()
            };
            let job_ack::Outcome::Rejected(rejected) = ack.outcome.as_mut().unwrap() else {
                unreachable!()
            };
            if length < crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
                rejected
                    .message
                    .push_str(&"x".repeat(crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES - length));
            } else if length > crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
                rejected.message.truncate(
                    rejected.message.len() - (length - crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES),
                );
            }
        }
        assert_eq!(
            event.encoded_len(),
            crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES
        );
        paid_roundtrip(event);
        let too_long = vec![0; crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES + 1];
        begin();
        let rejected = preflight(&too_long).is_err();
        let result = stop();
        assert!(rejected);
        assert_eq!(result.allocated, 0);
    }
}

#[cfg(test)]
mod selected_producer_bound_tests {
    use super::*;
    use prost::Message;
    #[test]
    fn selected_snapshot_constructor_families_bound_real_quote_without_restricting_general_codec() {
        let event = JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(JobSnapshot {
                result: Some(ResultReference {
                    call_policy: Some(CallPolicySnapshot {
                        values: vec![PolicyValue::default(); 17],
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }))),
        };
        let wire = event.encode_to_vec();
        assert!(
            preflight(&wire).is_ok(),
            "general 19-message grammar retains its existing accepted branch"
        );
        assert!(
            preflight_selected_job_channel(&wire).is_err(),
            "actual selected JobRecord snapshot never emits a call policy"
        );
        let event = JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(JobSnapshot {
                failure: Some(JobFailure {
                    diagnostic: Some(OperationDiagnostic {
                        message: "diagnostic remains unchanged".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }))),
        };
        let wire = event.encode_to_vec();
        let quote = preflight_selected_job_channel(&wire).unwrap();
        let bounds = selected_job_channel_heap_constructor_bounds();
        assert!(quote.heap_layout().unwrap().size() <= bounds.iter().map(Layout::size).sum());
        assert_eq!(bounds[0].size(), crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
        assert_eq!(bounds[1], Layout::new::<JobSnapshot>());
    }
}
