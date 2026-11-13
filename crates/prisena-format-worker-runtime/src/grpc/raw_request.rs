//! Actual Incoming reader for the private same-RunJobs raw route.
//! Transport must attach the genuine original before constructing DATA.
use std::{alloc::Layout, mem::ManuallyDrop, pin::Pin, sync::Arc};

use bytes::{Buf, Bytes};
use http_body::Body;
use hyper::body::Incoming;
use prisena_format_plugin_contract::{
    grpc_wire::JobRequest,
    native_job_request_decode::DecodedRequest,
    native_job_request_prefix::{self as wire, Prefix},
};
use prost::Message;
use sha2::{Digest, Sha256};

use crate::{
    NativeJobEventOriginal,
    job::{JobRuntime, request_registration::RawRequestAuthority},
    native_job_events::{NativeInputPayment, NativeRequestPayment},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReadError {
    Closed,
    Transport,
    Header,
    Authority,
    UnpaidTransport,
    Capacity,
    Digest,
    Body,
}
/// Admission borrows this affine native DTO until the moved children have a
/// separately proved physical custodian. ACK cannot release its payment.
pub(super) enum VerifiedRequest {
    Native {
        request: DecodedRequest<NativeRequestPayment>,
        original: NativeJobEventOriginal,
    },
    Ordinary(JobRequest),
    KnownEnded(crate::job::request_registration::CompletedDiscard),
}
/// Fixed stream control, made after the actual epoch original exists. Its
/// invoice covers this inline state/scratch, independently of H2 and bodies.
pub(super) struct RawRequestReader {
    body: Option<Incoming>,
    pending: Option<Bytes>,
    structure: [u8; 5 + wire::PREFIX_BYTES],
    jobs: Arc<JobRuntime>,
    channel: u64,
    last_request: u64,
    failed: bool,
    // Per-message carried source only; never a payer or source issuer. The
    // actual full prefix independently resolves its original before body copy.
    header_scope: Option<bytes::native_funding::ScopeRef>,
    header_started: bool,
    // Independent first-original fixed-control loan, NOT an EventState alias.
    payment: ManuallyDrop<Option<super::raw_control::RawControlLoan>>,
}
impl RawRequestReader {
    /// Independent concrete source getter for the pre-144 Reading plan.
    pub(crate) fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    /// Ordinary-born fixed control in the SAME initial RunJobs task. Before
    /// native input its complete exact layout must have been independently
    /// prepaid/adopted by the source's first-original pre-144 plan.
    pub(super) fn new_source_control(
        body: Incoming,
        jobs: Arc<JobRuntime>,
        channel: u64,
        payment: super::raw_control::RawControlLoan,
    ) -> Self {
        Self {
            body: Some(body),
            pending: None,
            structure: [0; 5 + wire::PREFIX_BYTES],
            jobs,
            channel,
            last_request: 0,
            failed: false,
            header_scope: None,
            header_started: false,
            payment: ManuallyDrop::new(Some(payment)),
        }
    }
    pub(super) async fn next_request(&mut self) -> Result<Option<VerifiedRequest>, ReadError> {
        if self.failed {
            return Err(ReadError::Closed);
        }
        let result = self.read_request().await;
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    async fn read_request(&mut self) -> Result<Option<VerifiedRequest>, ReadError> {
        drop(self.header_scope.take());
        self.header_started = false;
        let body = self.body.as_mut().ok_or(ReadError::Closed)?;
        let present = read_structure(
            body,
            &mut self.pending,
            &mut self.structure,
            &self.jobs,
            &mut self.header_scope,
            &mut self.header_started,
            (self.channel, self.last_request),
        )
        .await?;
        match present {
            StructureRead::Eof => return Ok(None),
            StructureRead::KnownEnded(receipt) => {
                self.last_request = receipt.request();
                return Ok(Some(VerifiedRequest::KnownEnded(receipt)));
            }
            StructureRead::Present => {}
        }
        if self.structure[0] != 0 {
            return Err(ReadError::Header);
        }
        let length = u32::from_be_bytes(
            self.structure[1..5]
                .try_into()
                .map_err(|_| ReadError::Header)?,
        ) as usize;
        let prefix = Prefix::decode(&self.structure[5..]).map_err(|_| ReadError::Header)?;
        if length != wire::PREFIX_BYTES + prefix.body_bytes as usize {
            return Err(ReadError::Header);
        }
        let authority = self
            .jobs
            .claim_raw_request_authority(self.channel, self.last_request, &prefix)
            .map_err(|_| ReadError::Authority)?;
        self.last_request = prefix.request;
        let request = match &authority {
            RawRequestAuthority::Native(original) => {
                original
                    .check_request_current()
                    .map_err(|_| ReadError::Authority)?;
                let expected = original.native_scope();
                if self
                    .header_scope
                    .as_ref()
                    .is_none_or(|carried| !carried.is_same_scope(&expected))
                {
                    return Err(ReadError::UnpaidTransport);
                }
                check_pending_scope(&self.pending, Some(&expected))?;
                let mut raw = NativeInputBody::new(original, prefix.body_bytes as usize)?;
                read_exact(
                    body,
                    &mut self.pending,
                    raw.bytes_mut(),
                    Some(&expected),
                    Some(original),
                    false,
                )
                .await?;
                if raw.sha256() != prefix.body_sha256 {
                    return Err(ReadError::Digest);
                }
                original
                    .check_request_current()
                    .map_err(|_| ReadError::Authority)?;
                let decoded = original
                    .decode_request(raw.bytes())
                    .map_err(|_| ReadError::Body)?;
                #[cfg(test)]
                tests::before_match(prefix.request);
                if !self.jobs.raw_request_matches(
                    self.channel,
                    &prefix,
                    decoded.request(),
                    &authority,
                ) {
                    return Err(ReadError::Authority);
                }
                drop(raw);
                VerifiedRequest::Native {
                    request: decoded,
                    original: original.clone(),
                }
            }
            RawRequestAuthority::OrdinaryRegistration(_) | RawRequestAuthority::OrdinaryJob => {
                if self.header_scope.is_some() {
                    return Err(ReadError::UnpaidTransport);
                }
                check_pending_scope(&self.pending, None)?;
                #[cfg(test)]
                tests::ordinary_body_ctor();
                let mut raw = Vec::new();
                raw.try_reserve_exact(prefix.body_bytes as usize)
                    .map_err(|_| ReadError::Capacity)?;
                raw.resize(prefix.body_bytes as usize, 0);
                read_exact(body, &mut self.pending, &mut raw, None, None, false).await?;
                if <[u8; 32]>::from(Sha256::digest(&raw)) != prefix.body_sha256 {
                    return Err(ReadError::Digest);
                }
                let decoded = JobRequest::decode(raw.as_slice()).map_err(|_| ReadError::Body)?;
                if !self
                    .jobs
                    .raw_request_matches(self.channel, &prefix, &decoded, &authority)
                {
                    return Err(ReadError::Authority);
                }
                drop(raw);
                VerifiedRequest::Ordinary(decoded)
            }
        };
        // Consumed management payload/digest storage dies after BOTH checks.
        drop(authority);
        // Structural scope is per message, never an epoch custodian. Release
        // the completely consumed backing and carried reference now, before a
        // report/retirement wait can retain the last request's EventState.
        if self.pending.as_ref().is_some_and(Bytes::is_empty) {
            drop(self.pending.take());
        }
        drop(self.header_scope.take());
        self.header_started = false;
        Ok(Some(request))
    }
}
impl Drop for RawRequestReader {
    fn drop(&mut self) {
        drop(self.pending.take());
        drop(self.body.take());
        drop(self.header_scope.take());
        // Its same-original fault-aware payment retains whole debt on unwind.
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
    }
}
/// Vec and actual SHA working object are quoted before constructor, separately
/// from the generated DTO's exact heap/construction work. No extra Box/Arc.
struct NativeInputBody {
    bytes: Option<Vec<u8>>,
    digest: Option<Sha256>,
    payment: ManuallyDrop<Option<NativeInputPayment>>,
}
impl NativeInputBody {
    fn new(original: &NativeJobEventOriginal, length: usize) -> Result<Self, ReadError> {
        if length == 0 || length > wire::MAX_BODY_BYTES {
            return Err(ReadError::Header);
        }
        let live = Layout::new::<Self>()
            .size()
            .checked_add(length)
            .ok_or(ReadError::Capacity)?;
        let layout = Layout::from_size_align(live, Layout::new::<Self>().align())
            .map_err(|_| ReadError::Capacity)?;
        let payment = original
            .reserve_request_input(layout, length)
            .map_err(|_| ReadError::Capacity)?;
        #[cfg(test)]
        tests::native_body_ctor(original);
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| ReadError::Capacity)?;
        if bytes.capacity() != length {
            return Err(ReadError::Capacity);
        }
        bytes.resize(length, 0);
        Ok(Self {
            bytes: Some(bytes),
            digest: Some(Sha256::new()),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    fn bytes(&self) -> &[u8] {
        self.bytes.as_deref().expect("paid input")
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        self.bytes.as_deref_mut().expect("paid input")
    }
    fn sha256(&mut self) -> [u8; 32] {
        let mut digest = self.digest.take().expect("paid SHA working state");
        digest.update(self.bytes.as_deref().expect("paid input"));
        digest.finalize().into()
    }
}
impl Drop for NativeInputBody {
    fn drop(&mut self) {
        drop(self.bytes.take());
        let _ = self.digest.take();
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
    }
}
fn check_pending_scope(
    pending: &Option<Bytes>,
    expected: Option<&bytes::native_funding::ScopeRef>,
) -> Result<(), ReadError> {
    let Some(bytes) = pending.as_ref().filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    match expected {
        Some(expected) if bytes.has_only_native_scope(expected) => Ok(()),
        None if !bytes.is_native_funded() => Ok(()),
        _ => Err(ReadError::UnpaidTransport),
    }
}
async fn read_exact(
    body: &mut Incoming,
    pending: &mut Option<Bytes>,
    out: &mut [u8],
    expected: Option<&bytes::native_funding::ScopeRef>,
    live_original: Option<&NativeJobEventOriginal>,
    allow_eof: bool,
) -> Result<bool, ReadError> {
    let mut offset = 0;
    while offset < out.len() {
        if let Some(original) = live_original {
            original
                .check_request_current()
                .map_err(|_| ReadError::Authority)?;
        }
        if pending.as_ref().is_none_or(Bytes::is_empty) {
            drop(pending.take());
            let frame = std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await;
            match frame {
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(data) => *pending = Some(data),
                    Err(_) => return Err(ReadError::Transport),
                },
                Some(Err(_)) => return Err(ReadError::Transport),
                None if allow_eof && offset == 0 => return Ok(false),
                None => return Err(ReadError::Closed),
            }
        }
        if let Some(original) = live_original {
            original
                .check_request_current()
                .map_err(|_| ReadError::Authority)?;
        }
        check_pending_scope(pending, expected)?;
        let data = pending.as_mut().ok_or(ReadError::Transport)?;
        let count = (out.len() - offset).min(data.len());
        if count == 0 {
            continue;
        }
        out[offset..offset + count].copy_from_slice(&data[..count]);
        data.advance(count);
        offset += count;
    }
    Ok(true)
}

enum StructureRead {
    Eof,
    Present,
    KnownEnded(crate::job::request_registration::CompletedDiscard),
}
async fn read_structure(
    body: &mut Incoming,
    pending: &mut Option<Bytes>,
    out: &mut [u8],
    jobs: &JobRuntime,
    header_scope: &mut Option<bytes::native_funding::ScopeRef>,
    header_started: &mut bool,
    position: (u64, u64),
) -> Result<StructureRead, ReadError> {
    let (channel, last_request) = position;
    let mut offset = 0;
    while offset < out.len() {
        if pending.as_ref().is_none_or(Bytes::is_empty) {
            drop(pending.take());
            // Register before checking the inline receipt so a complete
            // metadata-only drain cannot be lost between check and IO poll.
            let changed = jobs.state_changed().notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if offset == 0
                && let Some(receipt) = jobs
                    .claim_raw_known_discard(channel, last_request)
                    .map_err(|_| ReadError::Authority)?
            {
                return Ok(StructureRead::KnownEnded(receipt));
            }
            let frame = tokio::select! {
                biased;
                ()=&mut changed=>continue,
                frame=std::future::poll_fn(|cx|Pin::new(&mut *body).poll_frame(cx))=>frame,
            };
            match frame {
                Some(Ok(frame)) => {
                    *pending = Some(frame.into_data().map_err(|_| ReadError::Transport)?)
                }
                Some(Err(_)) => return Err(ReadError::Transport),
                None if offset == 0 => return Ok(StructureRead::Eof),
                None => return Err(ReadError::Closed),
            }
        }
        let data = pending.as_ref().ok_or(ReadError::Transport)?;
        if !data.is_empty() && !*header_started {
            // Read-only observation of the held source-owned Bytes. It cannot
            // issue a Scope or select a payer. A mixed/missing native invoice
            // refuses; actual prefix->Runtime authority joins it below.
            let carried = data.native_funding_scope();
            if data.is_native_funded() && carried.is_none() {
                return Err(ReadError::UnpaidTransport);
            }
            *header_scope = carried.cloned();
            *header_started = true;
        }
        check_pending_scope(pending, header_scope.as_ref())?;
        let data = pending.as_mut().ok_or(ReadError::Transport)?;
        let count = (out.len() - offset).min(data.len());
        if count == 0 {
            continue;
        }
        out[offset..offset + count].copy_from_slice(&data[..count]);
        data.advance(count);
        offset += count;
    }
    Ok(StructureRead::Present)
}

#[cfg(test)]
#[path = "raw_request_tests.rs"]
pub(crate) mod tests;

/// Exact per-message input container; the fixed persistent Reader is paid by
/// the process source separately and is intentionally absent here.
pub(crate) fn native_input_body_source_layout() -> Layout {
    Layout::new::<NativeInputBody>()
}
