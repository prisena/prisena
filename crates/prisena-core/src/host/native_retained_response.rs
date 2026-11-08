//! Owned native Stage-F retained metadata frame. No new source read, current,
//! raw Vec export or JSON text inside JSON; all bytes keep their real original.
use super::PreparedRetainedProjectionIngress;
use crate::hdfs_account::{BudgetFailure, CurrentNativeLoan, NativeRetainedResponsePayer};
use prisena_format_plugin_host::NativeRetainedCurrentResponse;
use std::alloc::Layout;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFrameError {
    MissingUri,
    Capacity,
    Accounting,
}
/// Genuine outcome custody on encoding refusal; never dropped into a plain
/// transport error/String after losing the actual original.
pub struct NativeFrameRefused {
    pub error: NativeFrameError,
    pub response: Option<NativeRetainedCurrentResponse<PreparedRetainedProjectionIngress>>,
    attempted: bool,
}
enum NativeFrameResponse {
    Host(NativeRetainedCurrentResponse<PreparedRetainedProjectionIngress>),
    Receipt(super::retained_current::native_settlement::NativeOwnedReceipt),
    Presentation(super::retained_current::native_settlement::NativeOwnedPresentation),
}
pub struct NativeRetainedFramedResponse {
    response: NativeFrameResponse,
    bytes: Option<Vec<u8>>,
    payment: Option<CurrentNativeLoan>,
    payer: NativeRetainedResponsePayer,
}
impl NativeFrameRefused {
    pub fn new(response: NativeRetainedCurrentResponse<PreparedRetainedProjectionIngress>) -> Self {
        Self {
            error: NativeFrameError::Accounting,
            response: Some(response),
            attempted: false,
        }
    }
    /// One in-place attempt. A small error leaves the actual original response
    /// untouched in this owner; it never allocates a refusal Box or loses debt.
    pub fn try_encode(&mut self) -> Result<NativeRetainedFramedResponse, NativeFrameError> {
        if self.attempted {
            return Err(self.error);
        }
        self.attempted = true;
        let result = (|| {
            let response = self.response.as_ref().ok_or(NativeFrameError::Accounting)?;
            if response.native_response_uri().is_none() {
                return Err(NativeFrameError::MissingUri);
            }
            let kind = frame_kind(response.original_retained_request())?;
            let total = frame_extent_for(kind, response.borrow_payload().len())
                .ok_or(NativeFrameError::Capacity)?;
            let layout = Layout::array::<u8>(total).map_err(|_| NativeFrameError::Capacity)?;
            let payment = response
                .reserve_future(layout, total)
                .map_err(|_| NativeFrameError::Capacity)?;
            let payer = payment.native_response_payer();
            let mut bytes = Vec::with_capacity(total);
            encode_for(&mut bytes, kind, response.borrow_payload());
            if bytes.len() != total || bytes.capacity() != total {
                drop(bytes);
                drop(payment);
                return Err(NativeFrameError::Accounting);
            }
            let response = self.response.take().ok_or(NativeFrameError::Accounting)?;
            Ok(NativeRetainedFramedResponse {
                response: NativeFrameResponse::Host(response),
                bytes: Some(bytes),
                payment: Some(payment),
                payer,
            })
        })();
        if let Err(error) = &result {
            self.error = *error;
        }
        result
    }
}
impl NativeRetainedFramedResponse {
    pub fn is_json_response(&self) -> bool {
        matches!(
            self.response,
            NativeFrameResponse::Receipt(_) | NativeFrameResponse::Presentation(_)
        )
    }
    #[expect(
        clippy::result_large_err,
        reason = "Encoding refusal returns the complete same-original DTO and current owner; boxing adds an unpaid allocation and changes custody."
    )]
    pub(in crate::host) fn from_native_receipt(
        receipt: super::retained_current::native_settlement::NativeOwnedReceipt,
    ) -> Result<Self, super::retained_current::native_settlement::NativeOwnedReceipt> {
        let mut extent = 0usize;
        if receipt_json(receipt.borrow(), &mut |part| {
            extent = extent.checked_add(part.len()).ok_or(())?;
            Ok(())
        })
        .is_err()
        {
            return Err(receipt);
        }
        let Ok(layout) = Layout::array::<u8>(extent) else {
            return Err(receipt);
        };
        let payment = match receipt.reserve(layout, extent) {
            Ok(payment) => payment,
            Err(_) => return Err(receipt),
        };
        let payer = payment.native_response_payer();
        let mut bytes = Vec::with_capacity(extent);
        if receipt_json(receipt.borrow(), &mut |part| {
            bytes.extend_from_slice(part);
            Ok(())
        })
        .is_err()
            || bytes.len() != extent
            || bytes.capacity() != extent
        {
            drop(bytes);
            drop(payment);
            return Err(receipt);
        }
        Ok(Self {
            response: NativeFrameResponse::Receipt(receipt),
            bytes: Some(bytes),
            payment: Some(payment),
            payer,
        })
    }

    #[expect(
        clippy::result_large_err,
        reason = "Encoding refusal returns the complete same-original presentation and current owner; boxing adds an unpaid allocation and changes custody."
    )]
    pub(in crate::host) fn from_native_presentation(
        receipt: super::retained_current::native_settlement::NativeOwnedPresentation,
    ) -> Result<Self, super::retained_current::native_settlement::NativeOwnedPresentation> {
        let mut extent = 0usize;
        if presentation_json(receipt.borrow(), &mut |part| {
            extent = extent.checked_add(part.len()).ok_or(())?;
            Ok(())
        })
        .is_err()
        {
            return Err(receipt);
        }
        let Ok(layout) = Layout::array::<u8>(extent) else {
            return Err(receipt);
        };
        let payment = match receipt.reserve(layout, extent) {
            Ok(payment) => payment,
            Err(_) => return Err(receipt),
        };
        let payer = payment.native_response_payer();
        let mut bytes = Vec::with_capacity(extent);
        if presentation_json(receipt.borrow(), &mut |part| {
            if bytes
                .len()
                .checked_add(part.len())
                .is_none_or(|next| next > extent)
            {
                return Err(());
            }
            bytes.extend_from_slice(part);
            Ok(())
        })
        .is_err()
            || bytes.len() != extent
            || bytes.capacity() != extent
        {
            drop(bytes);
            drop(payment);
            return Err(receipt);
        }
        Ok(Self {
            response: NativeFrameResponse::Presentation(receipt),
            bytes: Some(bytes),
            payment: Some(payment),
            payer,
        })
    }

    pub fn retain_current_controls(
        &self,
    ) -> Option<prisena_format_plugin_host::NativeRetainedCurrentControlHold> {
        match &self.response {
            NativeFrameResponse::Host(response) => response.retain_current_controls(),
            NativeFrameResponse::Receipt(_) | NativeFrameResponse::Presentation(_) => None,
        }
    }
    pub fn borrow_bytes(&self) -> &[u8] {
        self.bytes.as_deref().expect("actual owned native frame")
    }
    pub fn native_response_uri(&self) -> &str {
        match &self.response {
            NativeFrameResponse::Host(response) => response
                .native_response_uri()
                .expect("validated original paid URI"),
            NativeFrameResponse::Receipt(receipt) => receipt.uri(),
            NativeFrameResponse::Presentation(presentation) => presentation.uri(),
        }
    }
    pub fn payer(&self) -> NativeRetainedResponsePayer {
        self.payer.clone()
    }
    pub fn poison_original(&self) {
        self.payer.poison_original();
    }
}
impl Drop for NativeRetainedFramedResponse {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.payer.poison_original();
            std::mem::forget(self.bytes.take());
            std::mem::forget(self.payment.take());
            return;
        }
        drop(self.bytes.take()); // actual byte allocation before its real loan
        drop(self.payment.take());
    }
}
#[derive(Clone, Copy)]
enum FrameKind<'a> {
    Projection,
    OpenResult { worker_job_id: &'a str },
}
fn frame_kind(
    input: prisena_format_plugin_host::NativeRetainedCurrentInput<'_>,
) -> Result<FrameKind<'_>, NativeFrameError> {
    match input {
        prisena_format_plugin_host::NativeRetainedCurrentInput::Projection(_) => {
            Ok(FrameKind::Projection)
        }
        prisena_format_plugin_host::NativeRetainedCurrentInput::FetchResult {
            result,
            evidence_chunk,
            ..
        } => {
            let worker_job_id = result
                .job
                .as_ref()
                .and_then(|job| job.job_id.as_deref())
                .filter(|id| {
                    !id.is_empty()
                        && id.len() <= 128
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
                })
                .ok_or(NativeFrameError::Accounting)?;
            if evidence_chunk.is_some()
                || result.published_session.is_none()
                || result.query_run_envelope_json.is_some()
                || result.generation_result_envelope_json.is_some()
                || result.evidence_segment.is_some()
            {
                return Err(NativeFrameError::Accounting);
            }
            Ok(FrameKind::OpenResult { worker_job_id })
        }
    }
}
/// The actual raw frame encoder's largest bounded new byte destination. Its
/// input is the independently selected declaration bound, never a peer price.
/// Receipt/presentation JSON uses the same current's finite output domain and
/// every actual encoding still reserves its exact extent before construction.
pub(in crate::host) fn source_output_layout(
    kind: prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind,
    payload: usize,
) -> Result<Layout, NativeFrameError> {
    use prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind as Kind;
    if payload == 0
        || payload as u64 > prisena_format_plugin_contract::grpc::MAX_TRANSFER_OBJECT_BYTES
    {
        return Err(NativeFrameError::Capacity);
    }
    const MAXIMUM_JOB_ID: &str = "jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjj";
    let frame = match kind {
        Kind::Projection => FrameKind::Projection,
        Kind::FetchResult => FrameKind::OpenResult {
            worker_job_id: MAXIMUM_JOB_ID,
        },
    };
    let bytes = frame_extent_for(frame, payload).ok_or(NativeFrameError::Capacity)?;
    let (receipt, presentation) = source_metadata_extents()?;
    Layout::array::<u8>(bytes.max(receipt).max(presentation))
        .map_err(|_| NativeFrameError::Capacity)
}
const RESULT_PREFIX: &[u8] = b"{\"workerJobId\":\"";
const RESULT_MIDDLE: &[u8] = b"\",\"payloadKind\":\"json\",\"payloadBytes\":";
const RESULT_SUFFIX: &[u8] = b",\"publishesSession\":true}";
fn frame_extent_for(kind: FrameKind<'_>, payload: usize) -> Option<usize> {
    match kind {
        FrameKind::Projection => frame_extent(payload),
        FrameKind::OpenResult { worker_job_id } => 4usize
            .checked_add(RESULT_PREFIX.len())?
            .checked_add(worker_job_id.len())?
            .checked_add(RESULT_MIDDLE.len())?
            .checked_add(digits(payload))?
            .checked_add(RESULT_SUFFIX.len())?
            .checked_add(payload),
    }
}
fn encode_for(out: &mut Vec<u8>, kind: FrameKind<'_>, payload: &[u8]) {
    match kind {
        FrameKind::Projection => encode(out, payload),
        FrameKind::OpenResult { worker_job_id } => {
            let width = digits(payload.len());
            let header = RESULT_PREFIX.len()
                + worker_job_id.len()
                + RESULT_MIDDLE.len()
                + width
                + RESULT_SUFFIX.len();
            out.extend_from_slice(&(header as u32).to_be_bytes());
            out.extend_from_slice(RESULT_PREFIX);
            out.extend_from_slice(worker_job_id.as_bytes());
            out.extend_from_slice(RESULT_MIDDLE);
            let start = out.len();
            out.resize(start + width, b'0');
            let mut n = payload.len();
            let mut at = start + width;
            loop {
                at -= 1;
                out[at] = b'0' + (n % 10) as u8;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            out.extend_from_slice(RESULT_SUFFIX);
            out.extend_from_slice(payload);
        }
    }
}
const PREFIX: &[u8] = b"{\"payloadKind\":\"json\",\"payloadBytes\":";
fn digits(mut n: usize) -> usize {
    let mut count = 1;
    while n >= 10 {
        count += 1;
        n /= 10;
    }
    count
}
fn frame_extent(payload: usize) -> Option<usize> {
    4usize
        .checked_add(PREFIX.len())?
        .checked_add(digits(payload))?
        .checked_add(1)?
        .checked_add(payload)
}
fn encode(out: &mut Vec<u8>, payload: &[u8]) {
    let width = digits(payload.len());
    let header = PREFIX.len() + width + 1;
    out.extend_from_slice(&(header as u32).to_be_bytes());
    out.extend_from_slice(PREFIX);
    let start = out.len();
    out.resize(start + width, b'0');
    let mut n = payload.len();
    let mut at = start + width;
    loop {
        at -= 1;
        out[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.push(b'}');
    out.extend_from_slice(payload);
}
impl From<BudgetFailure> for NativeFrameError {
    fn from(error: BudgetFailure) -> Self {
        match error {
            BudgetFailure::Accounting => Self::Accounting,
            _ => Self::Capacity,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_open_fetch_frame_matches_existing_rust_result_envelope_exactly() {
        for payload in [&b"{}"[..], &b"{\"unicode\":\"\xc3\xa9\"}"[..], &b""[..]] {
            let worker_job_id = "worker-job-123";
            let envelope = crate::host_api::FormatJobResultEnvelope {
                worker_job_id: worker_job_id.into(),
                payload_kind: crate::host_api::FormatPayloadKind::Json,
                payload_bytes: payload.len() as u64,
                publishes_session: true,
                query_run: None,
                generation_result: None,
            };
            let expected = crate::host_api::encode_framed_response(&envelope, payload).unwrap();
            let kind = FrameKind::OpenResult { worker_job_id };
            let extent = frame_extent_for(kind, payload.len()).unwrap();
            let mut actual = Vec::with_capacity(extent);
            encode_for(&mut actual, kind, payload);
            assert_eq!(actual.len(), extent);
            assert_eq!(actual, expected);
        }
    }
    #[test]
    fn encoder_matches_actual_existing_rust_retained_envelope_and_raw_framing() {
        for payload in [&b"{}"[..], &b"{\"unicode\":\"\xc3\xa9\"}"[..], &b""[..]] {
            let envelope = crate::host_api::RetainedProjectionEnvelope {
                payload_kind: crate::host_api::FormatPayloadKind::Json,
                payload_bytes: payload.len() as u64,
            };
            let expected = crate::host_api::encode_framed_response(&envelope, payload).unwrap();
            let mut actual = Vec::with_capacity(frame_extent(payload.len()).unwrap());
            encode(&mut actual, payload);
            assert_eq!(actual, expected);
        }
    }
}

/// Borrowed fields only. The real DTO retains every original owner and its
/// existing invoice; these views create no String, source or native custodian.
#[derive(Clone, Copy)]
struct BindingView<'a> {
    worker: [&'a str; 3],
    source: &'a str,
    access: &'a super::HostSessionSourceAccess,
}
#[derive(Clone, Copy)]
struct AttachmentView<'a> {
    handle: &'a str,
    binding: BindingView<'a>,
}
fn binding_view<'a>(
    worker: &'a super::WorkerPresentationBinding,
    source: &'a str,
    access: &'a super::HostSessionSourceAccess,
) -> BindingView<'a> {
    BindingView {
        worker: [
            &worker.worker_group_id,
            &worker.entry_reference,
            &worker.epoch_reference,
        ],
        source,
        access,
    }
}
fn string_json(value: &str, write: &mut impl FnMut(&[u8]) -> Result<(), ()>) -> Result<(), ()> {
    // Only fixed enum tokens or fields already checked by the particular
    // existing Host ID/reference validator reach this private writer.
    write(b"\"")?;
    write(value.as_bytes())?;
    write(b"\"")
}
fn binding_json(
    view: BindingView<'_>,
    write: &mut impl FnMut(&[u8]) -> Result<(), ()>,
) -> Result<(), ()> {
    if view.access != &super::HostSessionSourceAccess::Direct
        || !super::valid_id(view.source)
        || !view.worker.into_iter().all(super::valid_worker_reference)
    {
        return Err(());
    }
    write(b"\"worker\":{\"workerGroupId\":")?;
    string_json(view.worker[0], write)?;
    write(b",\"entryReference\":")?;
    string_json(view.worker[1], write)?;
    write(b",\"epochReference\":")?;
    string_json(view.worker[2], write)?;
    write(b"},\"sourceReference\":")?;
    string_json(view.source, write)?;
    write(b",\"sourceAccess\":{\"kind\":\"direct\"}")
}
/// The same borrowed encoder serves actual receipts and the source-only exact
/// maximum extent. Worker references preserve their real ':' epoch grammar;
/// Host-minted handles/source references retain the existing distinct grammar.
fn receipt_json_fields(
    disposition: super::AckDisposition,
    attachment: Option<AttachmentView<'_>>,
    write: &mut impl FnMut(&[u8]) -> Result<(), ()>,
) -> Result<(), ()> {
    let disposition = match disposition {
        super::AckDisposition::Unspecified => "unspecified",
        super::AckDisposition::Accepted => "accepted",
        super::AckDisposition::Installed => "installed",
        super::AckDisposition::AlreadyApplied => "alreadyApplied",
        super::AckDisposition::NotFound => "notFound",
        super::AckDisposition::Fenced => "fenced",
        super::AckDisposition::Released => "released",
        super::AckDisposition::Claimed => "claimed",
        super::AckDisposition::Discarded => "discarded",
        super::AckDisposition::Unavailable => "unavailable",
    };
    if attachment.is_some_and(|value| !super::valid_id(value.handle)) {
        return Err(());
    }
    write(b"{\"disposition\":")?;
    string_json(disposition, write)?;
    if let Some(attachment) = attachment {
        write(b",\"attachment\":{\"sessionHandle\":")?;
        string_json(attachment.handle, write)?;
        write(b",")?;
        binding_json(attachment.binding, write)?;
        write(b"}")?;
    }
    write(b"}")
}
fn receipt_json(
    value: &super::FormatResultReceipt,
    write: &mut impl FnMut(&[u8]) -> Result<(), ()>,
) -> Result<(), ()> {
    if value.published_generation.is_some() {
        return Err(());
    }
    let attachment = value.attachment.as_ref().map(|value| AttachmentView {
        handle: &value.session_handle,
        binding: binding_view(&value.worker, &value.source_reference, &value.source_access),
    });
    receipt_json_fields(value.disposition, attachment, write)
}
#[cfg(test)]
mod receipt_tests {
    use super::*;
    #[test]
    fn native_receipt_writer_matches_existing_rust_wire_dto() {
        for attached in [false, true] {
            let attachment = attached.then(|| crate::HostSessionAttachment {
                session_handle: "session-handle-abc".into(),
                worker: crate::WorkerPresentationBinding {
                    worker_group_id: "worker-group-1".into(),
                    entry_reference: "entry-1".into(),
                    epoch_reference: "worker-entry-actual:epoch-18446744073709551615".into(),
                },
                source_reference: "source-1".into(),
                source_access: crate::HostSessionSourceAccess::Direct,
            });
            let value = crate::FormatResultReceipt {
                disposition: super::super::AckDisposition::Claimed,
                attachment,
                published_generation: None,
            };
            let wire = crate::host_api::FormatJobReceipt {
                disposition: value.disposition.into(),
                attachment: value.attachment.clone(),
                published_generation: None,
            };
            let expected = serde_json::to_vec(&wire).unwrap();
            let mut actual = Vec::new();
            receipt_json(&value, &mut |part| {
                actual.extend_from_slice(part);
                Ok(())
            })
            .unwrap();
            assert_eq!(actual, expected);
        }
    }
}

/// Same exact borrowed presentation encoder for the real Rust DTO and the
/// source-only maximum: three bounded Worker references, one Host source ID,
/// fixed state/access tokens and two genuine u32 decimal counters.
fn presentation_json_fields(
    state: super::SessionPresentationState,
    binding: BindingView<'_>,
    (file_references, run_references): (u32, u32),
    write: &mut impl FnMut(&[u8]) -> Result<(), ()>,
) -> Result<(), ()> {
    fn decimal(mut value: u32, write: &mut impl FnMut(&[u8]) -> Result<(), ()>) -> Result<(), ()> {
        let mut span = [0u8; 10];
        let mut start = span.len();
        loop {
            start -= 1;
            span[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        write(&span[start..])
    }
    write(b"{\"state\":")?;
    string_json(
        match state {
            super::SessionPresentationState::Live => "live",
            super::SessionPresentationState::Lost => "lost",
        },
        write,
    )?;
    write(b",")?;
    binding_json(binding, write)?;
    write(b",\"fileReferences\":")?;
    decimal(file_references, write)?;
    write(b",\"runReferences\":")?;
    decimal(run_references, write)?;
    write(b"}")
}
fn presentation_json(
    value: &crate::host_api::SessionPresentationResponse,
    write: &mut impl FnMut(&[u8]) -> Result<(), ()>,
) -> Result<(), ()> {
    presentation_json_fields(
        value.state,
        binding_view(&value.worker, &value.source_reference, &value.source_access),
        (value.file_references, value.run_references),
        write,
    )
}
fn source_metadata_extents() -> Result<(usize, usize), NativeFrameError> {
    // These are the existing HOST_ID_PATTERN and HOST_REFERENCE_PATTERN byte
    // limits, not another Source/operation allowance. Validate the same fields
    // through the SAME encoder; no DTO/String/native owner is constructed.
    const MAXIMUM_ID: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
    let binding = BindingView {
        worker: [MAXIMUM_ID; 3],
        source: MAXIMUM_ID,
        access: &super::HostSessionSourceAccess::Direct,
    };
    let attachment = AttachmentView {
        handle: MAXIMUM_ID,
        binding,
    };
    let mut receipt = 0usize;
    for disposition in [
        super::AckDisposition::Unspecified,
        super::AckDisposition::Accepted,
        super::AckDisposition::Installed,
        super::AckDisposition::AlreadyApplied,
        super::AckDisposition::NotFound,
        super::AckDisposition::Fenced,
        super::AckDisposition::Released,
        super::AckDisposition::Claimed,
        super::AckDisposition::Discarded,
        super::AckDisposition::Unavailable,
    ] {
        let mut bytes = 0usize;
        receipt_json_fields(disposition, Some(attachment), &mut |part| {
            bytes = bytes.checked_add(part.len()).ok_or(())?;
            Ok(())
        })
        .map_err(|_| NativeFrameError::Capacity)?;
        receipt = receipt.max(bytes);
    }
    let mut presentation = 0usize;
    for state in [
        super::SessionPresentationState::Live,
        super::SessionPresentationState::Lost,
    ] {
        let mut bytes = 0usize;
        presentation_json_fields(state, binding, (u32::MAX, u32::MAX), &mut |part| {
            bytes = bytes.checked_add(part.len()).ok_or(())?;
            Ok(())
        })
        .map_err(|_| NativeFrameError::Capacity)?;
        presentation = presentation.max(bytes);
    }
    Ok((receipt, presentation))
}
#[cfg(test)]
mod presentation_tests {
    use super::*;
    #[test]
    fn native_presentation_matches_existing_rust_wire_with_full_counter_range() {
        for state in [
            crate::SessionPresentationState::Live,
            crate::SessionPresentationState::Lost,
        ] {
            for (file_references, run_references) in [(0, 0), (1, 8), (u32::MAX, u32::MAX)] {
                let dto = crate::host_api::SessionPresentationResponse {
                    state,
                    worker: crate::WorkerPresentationBinding {
                        worker_group_id: "worker-group-1".into(),
                        entry_reference: "entry-1".into(),
                        epoch_reference: "worker-entry-actual:epoch-18446744073709551615".into(),
                    },
                    source_reference: "source-1".into(),
                    source_access: crate::HostSessionSourceAccess::Direct,
                    file_references,
                    run_references,
                };
                let expected = serde_json::to_vec(&dto).unwrap();
                let mut actual = Vec::new();
                presentation_json(&dto, &mut |part| {
                    actual.extend_from_slice(part);
                    Ok(())
                })
                .unwrap();
                assert_eq!(actual, expected);
            }
        }
    }
}

#[cfg(test)]
mod bounded_metadata_encoding_tests {
    use super::*;
    fn attachment() -> crate::HostSessionAttachment {
        let epoch = format!("{}:epoch-{}", "e".repeat(69), u64::MAX);
        assert_eq!(epoch.len(), 96);
        crate::HostSessionAttachment {
            session_handle: "h".repeat(96),
            worker: crate::WorkerPresentationBinding {
                worker_group_id: "g".repeat(96),
                entry_reference: "e".repeat(96),
                epoch_reference: epoch,
            },
            source_reference: "s".repeat(96),
            source_access: crate::HostSessionSourceAccess::Direct,
        }
    }
    fn receipt(value: &crate::FormatResultReceipt) -> Result<Vec<u8>, ()> {
        let mut output = Vec::new();
        receipt_json(value, &mut |part| {
            output.extend_from_slice(part);
            Ok(())
        })?;
        Ok(output)
    }
    fn presentation(value: &crate::host_api::SessionPresentationResponse) -> Result<Vec<u8>, ()> {
        let mut output = Vec::new();
        presentation_json(value, &mut |part| {
            output.extend_from_slice(part);
            Ok(())
        })?;
        Ok(output)
    }
    #[test]
    fn maximum_real_metadata_fields_match_serde_and_the_shared_encoder_source_extent() {
        let attachment = attachment();
        let value = crate::FormatResultReceipt {
            disposition: super::super::AckDisposition::AlreadyApplied,
            attachment: Some(attachment.clone()),
            published_generation: None,
        };
        let wire = crate::host_api::FormatJobReceipt {
            disposition: value.disposition.into(),
            attachment: value.attachment.clone(),
            published_generation: None,
        };
        let encoded = receipt(&value).unwrap();
        assert_eq!(encoded, serde_json::to_vec(&wire).unwrap());
        let (receipt_maximum, presentation_maximum) = source_metadata_extents().unwrap();
        assert_eq!(encoded.len(), receipt_maximum);
        for state in [
            crate::SessionPresentationState::Live,
            crate::SessionPresentationState::Lost,
        ] {
            let dto = crate::host_api::SessionPresentationResponse {
                state,
                worker: attachment.worker.clone(),
                source_reference: attachment.source_reference.clone(),
                source_access: crate::HostSessionSourceAccess::Direct,
                file_references: u32::MAX,
                run_references: u32::MAX,
            };
            let encoded = presentation(&dto).unwrap();
            assert_eq!(encoded, serde_json::to_vec(&dto).unwrap());
            assert_eq!(encoded.len(), presentation_maximum);
        }
        for selected in prisena_format_plugin_contract::native_source_layouts::OPERATIONS {
            let source = source_output_layout(selected.kind, selected.max_response_bytes).unwrap();
            assert!(source.size() >= receipt_maximum && source.size() >= presentation_maximum);
        }
    }
    #[test]
    fn metadata_writers_refuse_each_over_bound_field_and_invalid_id_reference_grammar() {
        for index in 0..5 {
            let mut attachment = attachment();
            match index {
                0 => attachment.session_handle.push('h'),
                1 => attachment.worker.worker_group_id.push('g'),
                2 => attachment.worker.entry_reference.push('e'),
                3 => attachment.worker.epoch_reference.push('e'),
                4 => attachment.source_reference.push('s'),
                _ => unreachable!(),
            }
            let value = crate::FormatResultReceipt {
                disposition: super::super::AckDisposition::Claimed,
                attachment: Some(attachment.clone()),
                published_generation: None,
            };
            assert!(receipt(&value).is_err());
            if index != 0 {
                let dto = crate::host_api::SessionPresentationResponse {
                    state: crate::SessionPresentationState::Live,
                    worker: attachment.worker,
                    source_reference: attachment.source_reference,
                    source_access: crate::HostSessionSourceAccess::Direct,
                    file_references: 0,
                    run_references: 0,
                };
                assert!(presentation(&dto).is_err());
            }
        }
        for (handle, source, epoch) in [
            ("handle:foreign", "source-valid", "entry:epoch-1"),
            ("handle-valid", "source:foreign", "entry:epoch-1"),
            ("handle-valid", "source-valid", "entry\"epoch-1"),
            ("handle-valid", "source-valid", "entry\\epoch-1"),
            ("handle-valid", "source-valid", "entry\nepoch-1"),
            ("handle-valid", "source-valid", "entry..epoch-1"),
        ] {
            let mut attachment = attachment();
            attachment.session_handle = handle.into();
            attachment.source_reference = source.into();
            attachment.worker.epoch_reference = epoch.into();
            let value = crate::FormatResultReceipt {
                disposition: super::super::AckDisposition::Claimed,
                attachment: Some(attachment),
                published_generation: None,
            };
            assert!(receipt(&value).is_err());
        }
    }
}
