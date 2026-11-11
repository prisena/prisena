//! The actual Host RunJobs request constructor. One immutable frame is frozen
//! in the existing pending slot; management registration never carries Submit.
use super::WorkerConnectionError as E;
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role, ScopeRef,
};
use bytes::{Buf, Bytes};
use prisena_format_plugin_contract::{
    grpc_wire::{JobRequest, TransferChunk, job_request, source_authority},
    native_job_request_prefix::{self as wire, OrdinaryRole, Prefix, Registration, Selector},
};
use prost::Message;
use sha2::{Digest, Sha256};
use std::{alloc::Layout, mem::ManuallyDrop};
use tonic::transport::server::{NativeRawBodyData, NativeRawFrameOwner};
const FRAME_CAPACITY: usize = 5 + wire::PREFIX_BYTES + wire::MAX_BODY_BYTES;

#[cfg(test)]
thread_local! {
    static NATIVE_PRECONSTRUCTOR_ALLOCATIONS: std::cell::Cell<Option<usize>> = const {
        std::cell::Cell::new(None)
    };
}
#[cfg(test)]
pub(super) fn observe_native_preconstructor_allocation() {
    let _ = NATIVE_PRECONSTRUCTOR_ALLOCATIONS.try_with(|counter| {
        if let Some(count) = counter.get() {
            counter.set(Some(count.saturating_add(1)));
        }
    });
}
#[cfg(test)]
struct NativePreconstructorCapture;
#[cfg(test)]
impl NativePreconstructorCapture {
    fn start() -> Self {
        NATIVE_PRECONSTRUCTOR_ALLOCATIONS
            .with(|counter| assert!(counter.replace(Some(0)).is_none()));
        Self
    }
    fn finish(self) -> usize {
        NATIVE_PRECONSTRUCTOR_ALLOCATIONS.with(|counter| counter.replace(None).unwrap())
    }
}
#[cfg(test)]
impl Drop for NativePreconstructorCapture {
    fn drop(&mut self) {
        let _ = NATIVE_PRECONSTRUCTOR_ALLOCATIONS.try_with(|counter| counter.set(None));
    }
}
struct FrameOwner {
    bytes: Vec<u8>,
    offset: usize,
    scope: ScopeRef,
    payment: ManuallyDrop<Charge>,
    construction: Option<ManuallyDrop<Charge>>,
    route: super::native_job_reply::AliasRoute,
}
impl Buf for FrameOwner {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }
    fn chunk(&self) -> &[u8] {
        &self.bytes[self.offset..]
    }
    fn advance(&mut self, count: usize) {
        assert!(count <= self.remaining());
        self.offset += count;
    }
    fn native_funding_scope(&self) -> Option<&ScopeRef> {
        Some(&self.scope)
    }
}
// SAFETY: the actual immutable frame has the same canonical original throughout
// every queue/partial DATA/EOF alias. No advance can relinquish its debt.
unsafe impl NativeRawFrameOwner for FrameOwner {
    fn native_scope(&self) -> &ScopeRef {
        &self.scope
    }
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            let _ = self.scope.mark_source_fault();
            std::mem::forget(self);
            return;
        }
        let FrameOwner {
            bytes,
            offset: _,
            scope,
            payment,
            construction,
            route,
        } = unbox(self);
        drop(bytes);
        drop(scope);
        drop(ManuallyDrop::into_inner(payment));
        drop(construction.map(ManuallyDrop::into_inner));
        route.finish();
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
/// Pure actual source layouts, including the independent affine outer Box.
/// The complete existing protobuf cap is preserved; wire prefix/header are extra.
pub fn native_job_request_frame_requested_layouts() -> [RequestedLayout; 2] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<u8>(FRAME_CAPACITY).expect("fixed frame"),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<FrameOwner>(),
        },
    ]
}
pub fn matches_native_job_request_frame_request(request: AllocationRequest<'_>) -> bool {
    if matches_submit_work(request) {
        return true;
    }
    let expected = native_job_request_frame_requested_layouts();
    request.actual.len() == expected.len()
        && request
            .actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        && request.ipc
            == IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: FRAME_CAPACITY,
            }])
}
/// A transfer frame is fixed DATA ONLY. Its source role is selected here from
/// the actual typed Submit before any generic native attachment, never a tag.
pub(super) fn ordinary_registration(
    request: &JobRequest,
    epoch: u64,
    body_bytes: u32,
    body_sha256: [u8; 32],
) -> Result<[u8; wire::REGISTRATION_BYTES], E> {
    let Some(job_request::Body::Submit(submit)) = request.body.as_ref() else {
        return Err(E::InvalidRequest);
    };
    let (role, selector) = match submit
        .source_authority
        .as_ref()
        .and_then(|s| s.scope.as_ref())
    {
        Some(source_authority::Scope::Local(local)) => (
            OrdinaryRole::LocalDescriptor,
            local.descriptor_ticket.as_deref(),
        ),
        Some(source_authority::Scope::CapturedCopy(copy)) => (
            OrdinaryRole::CapturedCopyDescriptor,
            copy.descriptor_ticket.as_deref(),
        ),
        Some(source_authority::Scope::Remote(remote)) => {
            if submit
                .connection_revision
                .as_deref()
                .is_some_and(|revision| Some(revision) != remote.connection_revision.as_deref())
            {
                return Err(E::InvalidRequest);
            }
            (
                OrdinaryRole::RemoteGrant,
                remote.connection_revision.as_deref(),
            )
        }
        Some(source_authority::Scope::ReaderRange(_)) => return Err(E::PermissionDenied),
        None if submit.session.is_some() => (
            OrdinaryRole::ExistingSession,
            submit
                .session
                .as_ref()
                .and_then(|s| s.session_id.as_deref()),
        ),
        None if submit.source_reference.is_none() => (
            OrdinaryRole::SourceFree,
            submit
                .output_authority
                .as_ref()
                .and_then(|o| o.descriptor_ticket.as_deref()),
        ),
        None => return Err(E::InvalidRequest),
    };
    if submit.source_authority.as_ref().is_some_and(|authority| {
        authority.scope.is_none()
            || authority.source_reference.is_none()
            || submit
                .source_reference
                .as_deref()
                .is_some_and(|source| Some(source) != authority.source_reference.as_deref())
    }) {
        return Err(E::InvalidRequest);
    }
    if matches!(
        role,
        OrdinaryRole::LocalDescriptor | OrdinaryRole::CapturedCopyDescriptor
    ) && submit.connection_revision.is_some()
    {
        return Err(E::InvalidRequest);
    }
    // Existing Open semantics carry source/revision in the actual authority;
    // session requests retain their existing top-level correlation. This is
    // routing data only and cannot substitute for held authority validation.
    let source_reference = submit
        .source_authority
        .as_ref()
        .map_or(submit.source_reference.as_deref(), |authority| {
            authority.source_reference.as_deref()
        });
    let registration = Registration {
        role,
        request: request.request,
        connection_epoch: epoch,
        body_bytes,
        body_sha256,
        source_reference,
        selector,
        operation_key: submit.operation_key.as_deref(),
        window: submit.owner.as_ref().and_then(|o| o.window_id.as_deref()),
    };
    let mut frame = [0; wire::REGISTRATION_BYTES];
    registration
        .encode(&mut frame)
        .map_err(|_| E::InvalidRequest)?;
    Ok(frame)
}
/// This buffer remains in its actual existing Pending until it is ready. No
/// second queue/list/account or body copy is made while StageInput is awaited.
pub(super) struct FrozenRequest {
    pub(super) data: NativeRawBodyData,
    pub(super) registration: Option<[u8; wire::REGISTRATION_BYTES]>,
}
pub(super) fn freeze(
    request: &JobRequest,
    epoch: u64,
    known_job: Option<&str>,
    native: Option<&ScopeRef>,
    metadata_ticket: Option<&str>,
    registration_id: Option<&str>,
    route: super::native_job_reply::AliasRoute,
) -> Result<FrozenRequest, E> {
    let body_bytes = request.encoded_len();
    if body_bytes == 0 || body_bytes > wire::MAX_BODY_BYTES {
        return Err(E::RequestTooLarge);
    }
    let payment = native
        .map(|scope| {
            let actual = native_job_request_frame_requested_layouts();
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&[IpcSubshare {
                        layout_index: 0,
                        bytes: FRAME_CAPACITY,
                    }]),
                })
                .map_err(|_| E::CapacityExceeded)
        })
        .transpose()?;
    // Payment precedes the SAME fixed-capacity Vec and affine Box constructors.
    let mut bytes = Vec::with_capacity(FRAME_CAPACITY);
    bytes.resize(5 + wire::PREFIX_BYTES, 0);
    request.encode(&mut bytes).map_err(|_| E::ProtocolFailure)?;
    if bytes.len() != 5 + wire::PREFIX_BYTES + body_bytes {
        return Err(E::ProtocolFailure);
    }
    let body_sha256 = Sha256::digest(&bytes[5 + wire::PREFIX_BYTES..]).into();
    let (selector, registered_id) = match (known_job, native) {
        (Some(job), _) => (Selector::KnownJob, Some(job)),
        (None, Some(_)) => (Selector::NativeSubmit, None),
        (None, None) => (Selector::OrdinaryRegistered, registration_id),
    };
    let registration = if selector == Selector::OrdinaryRegistered {
        Some(ordinary_registration(
            request,
            epoch,
            body_bytes as u32,
            body_sha256,
        )?)
    } else {
        None
    };
    let prefix = Prefix {
        selector,
        request: request.request,
        connection_epoch: epoch,
        body_bytes: body_bytes as u32,
        body_sha256,
        metadata_ticket,
        registered_id,
    };
    prefix
        .encode(
            (&mut bytes[5..5 + wire::PREFIX_BYTES])
                .try_into()
                .map_err(|_| E::ProtocolFailure)?,
        )
        .map_err(|_| E::InvalidRequest)?;
    bytes[1..5].copy_from_slice(&((wire::PREFIX_BYTES + body_bytes) as u32).to_be_bytes());
    let data = match (native, payment) {
        (Some(scope), Some(payment)) => {
            let owner = Box::new(FrameOwner {
                bytes,
                offset: 0,
                scope: scope.clone(),
                payment: ManuallyDrop::new(payment),
                construction: None,
                route,
            });
            // SAFETY: actual canonical registry scope and payment precede both
            // physical constructors, and destroy consumes/free-orders the owner.
            unsafe { NativeRawBodyData::try_from_source_owned(owner, scope) }
                .map_err(|_| E::PermissionDenied)?
        }
        (None, None) => NativeRawBodyData::try_raw_ordinary(Bytes::from(bytes))
            .map_err(|_unchanged| E::PermissionDenied)?,
        _ => return Err(E::ProtocolFailure),
    };
    Ok(FrozenRequest { data, registration })
}
/// A fixed lifecycle Release body, borrowing the SAME authenticated Job ID.
/// Encoding consumes no JobReference/String clone before source prepayment.
#[cfg(feature = "hdfs-reader-test-barriers")]
fn borrowed_release_body(request: u64, job: &str, bytes: &mut Vec<u8>) {
    use prost::encoding::{WireType, encode_key, encode_varint};
    prost::encoding::uint64::encode(1, &request, bytes);
    let job_bytes = 1 + prost::encoding::encoded_len_varint(job.len() as u64) + job.len();
    encode_key(7, WireType::LengthDelimited, bytes);
    encode_varint(job_bytes as u64, bytes);
    encode_key(1, WireType::LengthDelimited, bytes);
    encode_varint(job.len() as u64, bytes);
    bytes.extend_from_slice(job.as_bytes());
}
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(super) fn freeze_borrowed_release(
    request: u64,
    epoch: u64,
    job: &str,
    scope: &ScopeRef,
    route: super::native_job_reply::AliasRoute,
) -> Result<FrozenRequest, E> {
    if request == 0 || epoch == 0 || !prisena_format_plugin_contract::grpc::valid_wire_id(job, 128)
    {
        return Err(E::PermissionDenied);
    }
    let actual = native_job_request_frame_requested_layouts();
    let payment = scope
        .reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: FRAME_CAPACITY,
            }]),
        })
        .map_err(|_| E::CapacityExceeded)?;
    let mut bytes = Vec::with_capacity(FRAME_CAPACITY);
    bytes.resize(5 + wire::PREFIX_BYTES, 0);
    borrowed_release_body(request, job, &mut bytes);
    let body_bytes = bytes.len() - 5 - wire::PREFIX_BYTES;
    if body_bytes == 0 || body_bytes > wire::MAX_BODY_BYTES {
        return Err(E::RequestTooLarge);
    }
    let hash = Sha256::digest(&bytes[5 + wire::PREFIX_BYTES..]).into();
    Prefix {
        selector: Selector::KnownJob,
        request,
        connection_epoch: epoch,
        body_bytes: body_bytes as u32,
        body_sha256: hash,
        metadata_ticket: None,
        registered_id: Some(job),
    }
    .encode(
        (&mut bytes[5..5 + wire::PREFIX_BYTES])
            .try_into()
            .map_err(|_| E::ProtocolFailure)?,
    )
    .map_err(|_| E::ProtocolFailure)?;
    bytes[0] = 0;
    bytes[1..5].copy_from_slice(&((wire::PREFIX_BYTES + body_bytes) as u32).to_be_bytes());
    let owner = Box::new(FrameOwner {
        bytes,
        offset: 0,
        scope: scope.clone(),
        payment: ManuallyDrop::new(payment),
        construction: None,
        route,
    });
    // SAFETY: complete actual backing/outer owner is reserved before either
    // constructor and the SAME canonical source lives through partial DATA.
    Ok(FrozenRequest {
        data: unsafe { NativeRawBodyData::try_from_source_owned(owner, scope) }
            .map_err(|_| E::PermissionDenied)?,
        registration: None,
    })
}

/// Actual source-private borrowed result metadata control. The immutable
/// ResultReference belongs to this real Job; field5/6 chosen at fixed methods.
pub(super) fn freeze_result_control(
    request: u64,
    connection_epoch: u64,
    job: &str,
    reference: &prisena_format_plugin_contract::grpc_wire::ResultReference,
    acknowledge: bool,
    scope: &ScopeRef,
    route: super::native_job_reply::AliasRoute,
) -> Result<FrozenRequest, E> {
    let body_tag = if acknowledge { 5 } else { 6 };
    let body_bytes = prost::encoding::uint64::encoded_len(1, &request)
        .checked_add(prost::encoding::message::encoded_len(body_tag, reference))
        .ok_or(E::CapacityExceeded)?;
    if body_bytes == 0 || body_bytes > wire::MAX_BODY_BYTES {
        return Err(E::RequestTooLarge);
    }
    let actual = native_job_request_frame_requested_layouts();
    let payment = scope
        .reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: FRAME_CAPACITY,
            }]),
        })
        .map_err(|_| E::CapacityExceeded)?;
    let mut bytes = Vec::with_capacity(FRAME_CAPACITY);
    bytes.resize(5 + wire::PREFIX_BYTES, 0);
    prost::encoding::uint64::encode(1, &request, &mut bytes);
    prost::encoding::message::encode(body_tag, reference, &mut bytes);
    if bytes.len() != 5 + wire::PREFIX_BYTES + body_bytes {
        return Err(E::ProtocolFailure);
    }
    let hash = Sha256::digest(&bytes[5 + wire::PREFIX_BYTES..]).into();
    let prefix = Prefix {
        selector: Selector::KnownJob,
        request,
        connection_epoch,
        body_bytes: body_bytes as u32,
        body_sha256: hash,
        metadata_ticket: None,
        registered_id: Some(job),
    };
    prefix
        .encode(
            (&mut bytes[5..5 + wire::PREFIX_BYTES])
                .try_into()
                .map_err(|_| E::ProtocolFailure)?,
        )
        .map_err(|_| E::ProtocolFailure)?;
    bytes[0] = 0;
    bytes[1..5].copy_from_slice(&((wire::PREFIX_BYTES + body_bytes) as u32).to_be_bytes());
    let owner = Box::new(FrameOwner {
        bytes,
        offset: 0,
        scope: scope.clone(),
        payment: ManuallyDrop::new(payment),
        construction: None,
        route,
    });
    Ok(FrozenRequest {
        data: unsafe { NativeRawBodyData::try_from_source_owned(owner, scope) }
            .map_err(|_| E::PermissionDenied)?,
        registration: None,
    })
}
impl super::WorkerConnection {
    /// Actual existing Bulk RPC; never called with ChannelState held. The
    /// fixed registration has no Submit or credential payload and no new RPC.
    pub(super) fn register_job_request(
        &self,
        transfer_id: String,
        frame: [u8; wire::REGISTRATION_BYTES],
    ) -> Result<(), E> {
        let digest: Vec<u8> = Sha256::digest(frame).to_vec();
        let chunk = TransferChunk {
            context: Some(self.inner.call_context.clone()),
            transfer_id: Some(transfer_id.clone()),
            ordinal: 0,
            offset: 0,
            encoded_total: wire::REGISTRATION_BYTES as u64,
            payload: frame.to_vec(),
            final_chunk: true,
            object_sha256: digest.clone(),
        };
        let receipt = self.bulk_rpc(self.transfer_timeout()?, |mut client, timeout| {
            let mut request = tonic::Request::new(tokio_stream::iter([chunk]));
            request.set_timeout(timeout);
            request.metadata_mut().insert(
                wire::REGISTRATION_METADATA,
                tonic::metadata::MetadataValue::from_static(wire::REGISTRATION_VERSION),
            );
            async move { client.stage_input(request).await }
        })?;
        let transfer = receipt.transfer.ok_or(E::ProtocolFailure)?;
        if receipt.chunks != 1
            || transfer.transfer_id.as_deref() != Some(&transfer_id)
            || transfer.encoded_bytes != wire::REGISTRATION_BYTES as u64
            || transfer.object_sha256 != digest
        {
            self.fail_protocol();
            return Err(E::ProtocolFailure);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{OwnerReference, SubmitJobRequest};
    #[test]
    fn ordinary_open_registration_uses_authority_correlation_without_top_level_session_fields() {
        use prisena_format_plugin_contract::grpc_wire::{
            LocalSourceAuthority, LocalSourceForm, OwnerKind, SourceAuthority,
        };
        let ticket = "0123456789abcdef0123456789abcdef";
        let request = JobRequest {
            request: 1,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                owner: Some(OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window".into()),
                    owner_id: Some("opening".into()),
                }),
                operation_key: Some("parquet.open".into()),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(SourceAuthority {
                    source_reference: Some("source".into()),
                    scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                        form: LocalSourceForm::StandaloneFile as i32,
                        descriptor_ticket: Some(ticket.into()),
                        ..Default::default()
                    })),
                }),
                ..Default::default()
            }))),
        };
        let frame = ordinary_registration(&request, 2, 1, [1; 32])
            .expect("ordinary Open correlation belongs to its actual authority");
        let role = Registration::decode(&frame).unwrap();
        assert_eq!(role.source_reference, Some("source"));
        assert_eq!(role.selector, Some(ticket));
        assert_eq!(role.role, OrdinaryRole::LocalDescriptor);
    }

    fn open_with_authority(scope: source_authority::Scope) -> JobRequest {
        use prisena_format_plugin_contract::grpc_wire::{OwnerKind, SourceAuthority};
        JobRequest {
            request: 1,
            body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
                owner: Some(OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window".into()),
                    owner_id: Some("opening".into()),
                }),
                operation_key: Some("format.open".into()),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(SourceAuthority {
                    source_reference: Some("source".into()),
                    scope: Some(scope),
                }),
                ..Default::default()
            }))),
        }
    }
    #[test]
    fn ordinary_open_registration_captured_copy_uses_actual_authority_correlation() {
        let request = open_with_authority(source_authority::Scope::CapturedCopy(Box::new(
            prisena_format_plugin_contract::grpc_wire::CapturedCopySourceAuthority {
                descriptor_ticket: Some("0123456789abcdef0123456789abcdef".into()),
                ..Default::default()
            },
        )));
        let frame = ordinary_registration(&request, 2, 1, [1; 32]).unwrap();
        let role = Registration::decode(&frame).unwrap();
        assert_eq!(role.role, OrdinaryRole::CapturedCopyDescriptor);
        assert_eq!(role.source_reference, Some("source"));
    }
    #[test]
    fn ordinary_open_registration_remote_uses_authority_revision_without_session_correlation() {
        let request = open_with_authority(source_authority::Scope::Remote(Box::new(
            prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority {
                connection_revision: Some("revision".into()),
                ..Default::default()
            },
        )));
        let frame = ordinary_registration(&request, 2, 1, [1; 32]).unwrap();
        let role = Registration::decode(&frame).unwrap();
        assert_eq!(role.role, OrdinaryRole::RemoteGrant);
        assert_eq!(role.source_reference, Some("source"));
        assert_eq!(role.selector, Some("revision"));
    }
    #[test]
    fn ordinary_open_registration_conflicts_missing_authority_and_reader_range_do_not_downgrade() {
        let local = source_authority::Scope::Local(
            prisena_format_plugin_contract::grpc_wire::LocalSourceAuthority {
                descriptor_ticket: Some("0123456789abcdef0123456789abcdef".into()),
                ..Default::default()
            },
        );
        let mut request = open_with_authority(local);
        let Some(job_request::Body::Submit(submit)) = request.body.as_mut() else {
            panic!("fixture submit")
        };
        submit.source_reference = Some("foreign-source".into());
        assert!(ordinary_registration(&request, 2, 1, [1; 32]).is_err());
        let mut request = open_with_authority(source_authority::Scope::Remote(Box::new(
            prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority {
                connection_revision: Some("revision".into()),
                ..Default::default()
            },
        )));
        let Some(job_request::Body::Submit(submit)) = request.body.as_mut() else {
            panic!("fixture submit")
        };
        submit.connection_revision = Some("foreign-revision".into());
        assert!(ordinary_registration(&request, 2, 1, [1; 32]).is_err());
        let mut local_open =
            open_with_authority(source_authority::Scope::Local(Default::default()));
        let Some(job_request::Body::Submit(submit)) = local_open.body.as_mut() else {
            panic!("fixture submit")
        };
        submit.connection_revision = Some("unexpected-local-revision".into());
        assert!(ordinary_registration(&local_open, 2, 1, [1; 32]).is_err());
        let mut missing = open_with_authority(source_authority::Scope::Local(Default::default()));
        let Some(job_request::Body::Submit(submit)) = missing.body.as_mut() else {
            panic!("fixture submit")
        };
        submit.source_authority = None;
        submit.source_reference = Some("source".into());
        assert!(ordinary_registration(&missing, 2, 1, [1; 32]).is_err());
        let request = open_with_authority(source_authority::Scope::ReaderRange(Box::default()));
        assert_eq!(
            ordinary_registration(&request, 2, 1, [1; 32]),
            Err(E::PermissionDenied)
        );
    }
    #[test]
    fn actual_source_free_submit_freezes_full_body_and_matching_management_record() {
        let submit = SubmitJobRequest {
            owner: Some(OwnerReference {
                window_id: Some("window".into()),
                ..Default::default()
            }),
            operation_key: Some("parquet.open.v1".into()),
            ..Default::default()
        };
        let request = JobRequest {
            request: 7,
            body: Some(job_request::Body::Submit(Box::new(submit))),
        };
        let frame = freeze(
            &request,
            2,
            None,
            None,
            None,
            Some("registration-7"),
            super::super::native_job_reply::AliasRoute::ordinary(),
        )
        .unwrap();
        let bytes = frame.data.chunk();
        let prefix = Prefix::decode(&bytes[5..5 + wire::PREFIX_BYTES]).unwrap();
        assert_eq!(prefix.selector, Selector::OrdinaryRegistered);
        assert_eq!(prefix.registered_id, Some("registration-7"));
        assert_eq!(
            JobRequest::decode(&bytes[5 + wire::PREFIX_BYTES..]).unwrap(),
            request
        );
        let registration = Registration::decode(frame.registration.as_ref().unwrap()).unwrap();
        assert_eq!(registration.role, OrdinaryRole::SourceFree);
        assert!(registration.matches_prefix(&prefix));
        assert_eq!(
            prefix.body_sha256,
            <[u8; 32]>::from(Sha256::digest(&bytes[5 + wire::PREFIX_BYTES..]))
        );
    }
    #[test]
    fn known_job_release_has_no_management_registration_or_submit_fallback() {
        let request = JobRequest {
            request: 8,
            body: Some(job_request::Body::Release(
                prisena_format_plugin_contract::grpc_wire::JobReference {
                    job_id: Some("job-actual".into()),
                },
            )),
        };
        let frame = freeze(
            &request,
            2,
            Some("job-actual"),
            None,
            None,
            None,
            super::super::native_job_reply::AliasRoute::ordinary(),
        )
        .unwrap();
        assert!(frame.registration.is_none());
        let prefix = Prefix::decode(&frame.data.chunk()[5..5 + wire::PREFIX_BYTES]).unwrap();
        assert_eq!(prefix.selector, Selector::KnownJob);
        assert_eq!(prefix.registered_id, Some("job-actual"));
        assert!(ordinary_registration(&request, 2, 1, [1; 32]).is_err());
    }
}

#[cfg(test)]
mod borrowed_result_tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{JobReference, ResultReference};
    #[test]
    fn borrowed_result_control_body_matches_generated_original_tags_without_ref_clone() {
        let reference = ResultReference {
            job: Some(JobReference {
                job_id: Some("job".into()),
            }),
            result_id: Some("result".into()),
            ..Default::default()
        };
        for (acknowledge, tag) in [(true, 5), (false, 6)] {
            let mut bytes = Vec::new();
            prost::encoding::uint64::encode(1, &17, &mut bytes);
            prost::encoding::message::encode(tag, &reference, &mut bytes);
            let generated = JobRequest {
                request: 17,
                body: Some(if acknowledge {
                    job_request::Body::Acknowledge(reference.clone())
                } else {
                    job_request::Body::Discard(reference.clone())
                }),
            };
            assert_eq!(bytes, generated.encode_to_vec());
        }
    }
}

struct SubmitBorrow<'a> {
    submit: &'a prisena_format_plugin_contract::grpc_wire::SubmitJobRequest,
    context: &'a prisena_format_plugin_contract::grpc_wire::CallContext,
}
impl<'a> SubmitBorrow<'a> {
    fn validate(&self) -> Result<&'a str, E> {
        let s = self.submit;
        if self.context.connection_epoch == 0
            || self
                .context
                .worker_epoch
                .as_deref()
                .is_none_or(str::is_empty)
            || s.context.as_ref().is_some_and(|v| v != self.context)
            || s.owner.as_ref().is_none_or(|owner| {
                owner.kind != prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32
            })
            || s.operation_key.is_none()
            || s.function_id.is_none()
            || s.session.is_some()
            || s.inline_private_json.as_slice() != b"{}"
            || s.staged_input.is_some()
            || s.connection_revision.is_some()
            || s.query_settings_json.is_some()
            || s.output_authority.is_some()
        {
            return Err(E::PermissionDenied);
        }
        let policy = s.policy.as_ref().ok_or(E::PermissionDenied)?;
        if policy.policy_schema_sha256.as_deref()
            != Some(prisena_format_plugin_contract::native_source_layouts::WORKER_JOB_POLICY_SCHEMA_SHA256)
            || !policy.settings_revision.as_deref().is_some_and(
                prisena_format_plugin_contract::worker_policy_revision_valid_native_v1,
            )
            || prisena_format_plugin_contract::decode_worker_job_policy_native_v1(&policy.values).is_none()
        {
            return Err(E::PermissionDenied);
        }
        let source = s.source_authority.as_ref().ok_or(E::PermissionDenied)?;
        if source.source_reference != s.source_reference {
            return Err(E::PermissionDenied);
        }
        let Some(source_authority::Scope::ReaderRange(range)) = source.scope.as_ref() else {
            return Err(E::PermissionDenied);
        };
        let ticket = range
            .metadata_descriptor_ticket
            .as_deref()
            .ok_or(E::PermissionDenied)?;
        if ticket.len() != 32
            || !ticket
                .bytes()
                .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        {
            return Err(E::PermissionDenied);
        }
        Ok(ticket)
    }
    fn encoded_len(&self) -> Result<usize, E> {
        use prost::encoding::{bytes, message, string};
        let s = self.submit;
        let mut len = message::encoded_len(1, self.context);
        if let Some(v) = s.owner.as_ref() {
            len = len
                .checked_add(message::encoded_len(3, v))
                .ok_or(E::CapacityExceeded)?;
        }
        for (tag, value) in [
            (5, s.operation_key.as_ref()),
            (6, s.function_id.as_ref()),
            (11, s.source_reference.as_ref()),
        ] {
            if let Some(v) = value {
                len = len
                    .checked_add(string::encoded_len(tag, v))
                    .ok_or(E::CapacityExceeded)?;
            }
        }
        len = len
            .checked_add(bytes::encoded_len(8, &s.inline_private_json))
            .ok_or(E::CapacityExceeded)?;
        if let Some(v) = s.policy.as_ref() {
            len = len
                .checked_add(message::encoded_len(10, v))
                .ok_or(E::CapacityExceeded)?;
        }
        if let Some(v) = s.source_authority.as_ref() {
            len = len
                .checked_add(message::encoded_len(13, v))
                .ok_or(E::CapacityExceeded)?;
        }
        Ok(len)
    }
    fn encode(&self, out: &mut Vec<u8>) {
        use prost::encoding::{bytes, message, string};
        let s = self.submit;
        message::encode(1, self.context, out);
        if let Some(v) = s.owner.as_ref() {
            message::encode(3, v, out);
        }
        for (tag, value) in [(5, s.operation_key.as_ref()), (6, s.function_id.as_ref())] {
            if let Some(v) = value {
                string::encode(tag, v, out);
            }
        }
        bytes::encode(8, &s.inline_private_json, out);
        if let Some(v) = s.policy.as_ref() {
            message::encode(10, v, out);
        }
        if let Some(v) = s.source_reference.as_ref() {
            string::encode(11, v, out);
        }
        if let Some(v) = s.source_authority.as_ref() {
            message::encode(13, v, out);
        }
    }
}
struct SubmitEncodeWork<'a> {
    borrow: SubmitBorrow<'a>,
    prefix: Prefix<'a>,
    hasher: Sha256,
}
/// Exact concrete native borrowed-submit constructor/crypto work, separate
/// from the actual body Vec and affine outer frame Box. No schema/amount grant.
pub fn native_job_submit_encode_working_requested_layouts() -> [RequestedLayout; 2] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<SubmitEncodeWork<'static>>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<sha2::digest::Output<Sha256>>(),
        },
    ]
}
fn matches_submit_work(request: AllocationRequest<'_>) -> bool {
    let expected = native_job_submit_encode_working_requested_layouts();
    request.ipc == IpcCharge::Control
        && request.actual.len() == expected.len()
        && request
            .actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
pub(super) fn freeze_borrowed_submit(
    submit: &prisena_format_plugin_contract::grpc_wire::SubmitJobRequest,
    context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    request: u64,
    scope: &ScopeRef,
    route: super::native_job_reply::AliasRoute,
) -> Result<FrozenRequest, E> {
    // Validate/size borrowed immutable values without constructing a DTO or
    // cloned Context/String/Policy/SubmitBox. Scope came from samePrepared.
    let borrowed = SubmitBorrow { submit, context };
    let ticket = borrowed.validate()?;
    let submit_len = borrowed.encoded_len()?;
    let body_len = prost::encoding::uint64::encoded_len(1, &request)
        .checked_add(1 + varint_size(submit_len as u64))
        .and_then(|n| n.checked_add(submit_len))
        .ok_or(E::CapacityExceeded)?;
    if request == 0 || body_len == 0 || body_len > wire::MAX_BODY_BYTES {
        return Err(E::RequestTooLarge);
    }
    let actual = native_job_submit_encode_working_requested_layouts();
    let construction = scope
        .reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        })
        .map_err(|_| E::CapacityExceeded)?;
    let actual = native_job_request_frame_requested_layouts();
    let payment = scope
        .reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: FRAME_CAPACITY,
            }]),
        })
        .map_err(|_| E::CapacityExceeded)?;
    let mut work = SubmitEncodeWork {
        borrow: borrowed,
        prefix: Prefix {
            selector: Selector::NativeSubmit,
            request,
            connection_epoch: context.connection_epoch,
            body_bytes: body_len as u32,
            body_sha256: [0; 32],
            metadata_ticket: Some(ticket),
            registered_id: None,
        },
        hasher: Sha256::new(),
    };
    let mut bytes = Vec::with_capacity(FRAME_CAPACITY);
    bytes.resize(5 + wire::PREFIX_BYTES, 0);
    prost::encoding::uint64::encode(1, &request, &mut bytes);
    prost::encoding::encode_key(2, prost::encoding::WireType::LengthDelimited, &mut bytes);
    prost::encoding::encode_varint(submit_len as u64, &mut bytes);
    work.borrow.encode(&mut bytes);
    if bytes.len() != 5 + wire::PREFIX_BYTES + body_len {
        return Err(E::ProtocolFailure);
    }
    work.hasher.update(&bytes[5 + wire::PREFIX_BYTES..]);
    work.prefix.body_sha256 = work.hasher.finalize().into();
    work.prefix
        .encode(
            (&mut bytes[5..5 + wire::PREFIX_BYTES])
                .try_into()
                .map_err(|_| E::ProtocolFailure)?,
        )
        .map_err(|_| E::ProtocolFailure)?;
    bytes[1..5].copy_from_slice(&((wire::PREFIX_BYTES + body_len) as u32).to_be_bytes());
    let owner = Box::new(FrameOwner {
        bytes,
        offset: 0,
        scope: scope.clone(),
        payment: ManuallyDrop::new(payment),
        construction: Some(ManuallyDrop::new(construction)),
        route,
    });
    Ok(FrozenRequest {
        data: unsafe { NativeRawBodyData::try_from_source_owned(owner, scope) }
            .map_err(|_| E::PermissionDenied)?,
        registration: None,
    })
}
fn varint_size(mut value: u64) -> usize {
    let mut n = 1;
    while value >= 128 {
        n += 1;
        value >>= 7;
    }
    n
}

#[cfg(test)]
mod borrowed_native_submit_source_tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{
        CallContext, JobPolicySnapshot, OwnerReference, ReaderRangeSourceAuthority,
        SourceAuthority, SubmitJobRequest,
    };
    #[test]
    fn actual_borrowed_native_submit_matches_generated_protobuf_and_keeps_original_context_unowned()
    {
        let context = CallContext {
            worker_epoch: Some("actual-worker".into()),
            connection_epoch: 7,
        };
        let submit = SubmitJobRequest {
            owner: Some(OwnerReference {
                kind: prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32,
                window_id: Some("window".into()),
                owner_id: Some("open".into()),
            }),
            operation_key: Some("native-open".into()),
            function_id: Some("native-function".into()),
            inline_private_json: b"{}".to_vec(),
            policy: Some(JobPolicySnapshot {
                settings_revision: Some(
                    prisena_format_plugin_contract::worker_policy_revision_native_v1(27),
                ),
                policy_schema_sha256: Some(
                    prisena_format_plugin_contract::native_source_layouts::WORKER_JOB_POLICY_SCHEMA_SHA256.into(),
                ),
                values: prisena_format_plugin_contract::encode_worker_job_policy_native_v1(
                    prisena_format_plugin_contract::WorkerJobPolicyV1::default(),
                ),
            }),
            source_reference: Some("source".into()),
            source_authority: Some(SourceAuthority {
                source_reference: Some("source".into()),
                scope: Some(source_authority::Scope::ReaderRange(Box::new(
                    ReaderRangeSourceAuthority {
                        metadata_descriptor_ticket: Some("0123456789abcdef0123456789abcdef".into()),
                    },
                ))),
            }),
            ..Default::default()
        };
        let borrowed = SubmitBorrow {
            submit: &submit,
            context: &context,
        };
        assert_eq!(
            borrowed.validate().unwrap(),
            "0123456789abcdef0123456789abcdef"
        );
        let mut encoded = Vec::with_capacity(borrowed.encoded_len().unwrap());
        borrowed.encode(&mut encoded);
        assert_eq!(encoded.len(), encoded.capacity());
        let mut generated = submit.clone();
        generated.context = Some(context.clone());
        assert_eq!(encoded, generated.encode_to_vec());
        assert!(submit.context.is_none());
        for bytes in [b"".as_slice(), b"{ }", b"null", b"{\"x\":1}"] {
            let mut invalid = submit.clone();
            invalid.inline_private_json = bytes.to_vec();
            assert_eq!(
                SubmitBorrow {
                    submit: &invalid,
                    context: &context
                }
                .validate(),
                Err(E::PermissionDenied)
            );
        }
        let wrong = CallContext {
            connection_epoch: 8,
            ..context
        };
        let mut mismatch = submit.clone();
        mismatch.context = Some(wrong);
        assert!(
            SubmitBorrow {
                submit: &mismatch,
                context: generated.context.as_ref().unwrap()
            }
            .validate()
            .is_err()
        );
    }
}

#[cfg(test)]
mod borrowed_native_submit_preconstructor_tests {
    use super::*;
    use bytes::native_funding::{AllocationScope, Error as FundingError};
    use prisena_format_plugin_contract::grpc_wire::{
        CallContext, JobPolicySnapshot, OwnerKind, OwnerReference, ReaderRangeSourceAuthority,
        SourceAuthority, SubmitJobRequest, policy_value,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct DeniedScope(AtomicUsize);
    // Negative caller oracle only: every request fails and no Charge can be
    // issued. This does not manufacture a native original or qualification.
    unsafe impl AllocationScope for DeniedScope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, FundingError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(FundingError::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            _: AllocationRequest<'_>,
        ) -> Result<Charge, FundingError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(FundingError::ScopeMismatch)
        }
    }
    fn source() -> (SubmitJobRequest, CallContext) {
        (
            SubmitJobRequest {
                owner: Some(OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window".into()),
                    owner_id: Some("open".into()),
                }),
                operation_key: Some("parquet.open.v1".into()),
                function_id: Some("parquet.open".into()),
                inline_private_json: b"{}".to_vec(),
                policy: Some(JobPolicySnapshot {
                    settings_revision: Some(prisena_format_plugin_contract::worker_policy_revision_native_v1(27)),
                    policy_schema_sha256: Some(prisena_format_plugin_contract::native_source_layouts::WORKER_JOB_POLICY_SCHEMA_SHA256.into()),
                    values: prisena_format_plugin_contract::encode_worker_job_policy_native_v1(prisena_format_plugin_contract::WorkerJobPolicyV1::default()),
                }),
                source_reference: Some("source".into()),
                source_authority: Some(SourceAuthority {
                    source_reference: Some("source".into()),
                    scope: Some(source_authority::Scope::ReaderRange(Box::new(ReaderRangeSourceAuthority {
                        metadata_descriptor_ticket: Some("0123456789abcdef0123456789abcdef".into()),
                    }))),
                }),
                ..Default::default()
            },
            CallContext { worker_epoch: Some("actual-worker".into()), connection_epoch: 7 },
        )
    }
    fn refused(
        submit: &SubmitJobRequest,
        context: &CallContext,
        request: u64,
        expected: E,
        attempts: usize,
    ) {
        let denied = Arc::new(DeniedScope(AtomicUsize::new(0)));
        let scope = unsafe { ScopeRef::from_prepaid_scope(denied.clone()) };
        let capture = NativePreconstructorCapture::start();
        let result = freeze_borrowed_submit(
            submit,
            context,
            request,
            &scope,
            super::super::native_job_reply::AliasRoute::ordinary(),
        );
        let allocations = capture.finish();
        assert_eq!(
            allocations, 0,
            "native borrowed preflight/refusal must allocate no heap owner"
        );
        match result {
            Err(error) => assert_eq!(error, expected),
            Ok(_) => panic!("denied original cannot construct a native frame"),
        }
        assert_eq!(denied.0.load(Ordering::SeqCst), attempts);
    }
    #[test]
    fn actual_native_borrowed_submit_refuses_unfunded_work_before_frame_or_request_materialization()
    {
        let (submit, context) = source();
        let before = submit.clone();
        refused(&submit, &context, 7, E::CapacityExceeded, 1);
        assert_eq!(submit, before);
        assert!(submit.context.is_none());
        let mut same = submit.clone();
        same.context = Some(context.clone());
        refused(&same, &context, 7, E::CapacityExceeded, 1);
        assert_eq!(same.context.as_ref(), Some(&context));
    }
    #[test]
    fn actual_native_borrowed_submit_rejects_foreign_context_or_zero_identity_before_reservation() {
        let (mut submit, context) = source();
        submit.context = Some(CallContext {
            connection_epoch: 8,
            ..context.clone()
        });
        refused(&submit, &context, 7, E::PermissionDenied, 0);
        let (submit, mut context) = source();
        context.connection_epoch = 0;
        refused(&submit, &context, 7, E::PermissionDenied, 0);
        context.connection_epoch = 7;
        context.worker_epoch = None;
        refused(&submit, &context, 7, E::PermissionDenied, 0);
        context.worker_epoch = Some(String::new());
        refused(&submit, &context, 7, E::PermissionDenied, 0);
        let (submit, context) = source();
        refused(&submit, &context, 0, E::RequestTooLarge, 0);
    }
    #[test]
    fn actual_native_borrowed_submit_rejects_each_unsupported_shape_before_reservation() {
        let mutations: &[fn(&mut SubmitJobRequest)] = &[
            |s| s.owner = None,
            |s| s.owner.as_mut().unwrap().kind = OwnerKind::Session as i32,
            |s| s.operation_key = None,
            |s| s.function_id = None,
            |s| s.session = Some(Default::default()),
            |s| s.inline_private_json.push(1),
            |s| s.staged_input = Some(Default::default()),
            |s| s.connection_revision = Some("foreign".into()),
            |s| s.query_settings_json = Some(Default::default()),
            |s| s.output_authority = Some(Default::default()),
            |s| s.source_authority = None,
            |s| s.source_authority.as_mut().unwrap().source_reference = Some("foreign".into()),
            |s| s.source_authority.as_mut().unwrap().scope = None,
        ];
        for mutate in mutations {
            let (mut submit, context) = source();
            mutate(&mut submit);
            refused(&submit, &context, 7, E::PermissionDenied, 0);
        }
        for ticket in [
            "",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdeF",
        ] {
            let (mut submit, context) = source();
            let Some(source_authority::Scope::ReaderRange(range)) =
                submit.source_authority.as_mut().unwrap().scope.as_mut()
            else {
                unreachable!()
            };
            range.metadata_descriptor_ticket = Some(ticket.into());
            refused(&submit, &context, 7, E::PermissionDenied, 0);
        }
    }
    #[test]
    fn actual_native_borrowed_submit_rejects_policy_schema_order_types_values_or_revision_before_reservation()
     {
        let mutations: &[fn(&mut JobPolicySnapshot)] = &[
            |p| p.policy_schema_sha256 = None,
            |p| p.policy_schema_sha256 = Some("0".repeat(64)),
            |p| p.settings_revision = None,
            |p| p.settings_revision = Some("settings-01".into()),
            |p| p.settings_revision = Some("settings-18446744073709551616".into()),
            |p| {
                p.values.pop();
            },
            |p| p.values.swap(0, 1),
            |p| p.values[0].key = p.values[1].key.clone(),
            |p| p.values[0].value = None,
            |p| p.values[0].value = Some(policy_value::Value::Unset(true)),
            |p| p.values[3].value = Some(policy_value::Value::Unset(false)),
            |p| p.values[0].value = Some(policy_value::Value::UnsignedInteger(0)),
            |p| p.values[8].value = Some(policy_value::Value::UnsignedInteger(86_401)),
        ];
        for mutate in mutations {
            let (mut submit, context) = source();
            mutate(submit.policy.as_mut().unwrap());
            refused(&submit, &context, 7, E::PermissionDenied, 0);
        }
        let (mut submit, context) = source();
        submit.policy = None;
        refused(&submit, &context, 7, E::PermissionDenied, 0);
    }
    #[test]
    fn actual_native_borrowed_submit_sizes_full_outer_protobuf_before_reservation() {
        let (mut submit, context) = source();
        let oversized_source = "x".repeat(wire::MAX_BODY_BYTES);
        submit.source_reference = Some(oversized_source.clone());
        submit.source_authority.as_mut().unwrap().source_reference = Some(oversized_source);
        refused(&submit, &context, 7, E::RequestTooLarge, 0);
        let (submit, context) = source();
        let borrowed = SubmitBorrow {
            submit: &submit,
            context: &context,
        };
        let mut body = Vec::new();
        prost::encoding::uint64::encode(1, &7, &mut body);
        prost::encoding::encode_key(2, prost::encoding::WireType::LengthDelimited, &mut body);
        prost::encoding::encode_varint(borrowed.encoded_len().unwrap() as u64, &mut body);
        borrowed.encode(&mut body);
        let mut generated = submit.clone();
        generated.context = Some(context.clone());
        assert_eq!(
            body,
            JobRequest {
                request: 7,
                body: Some(job_request::Body::Submit(Box::new(generated)))
            }
            .encode_to_vec()
        );
        assert!(submit.context.is_none());
    }
}

#[cfg(test)]
mod native_frozen_policy_system_tests {
    use super::super::FrozenHostJobPolicy;
    use super::*;
    use prisena_format_plugin_contract::{WorkerJobSettingsV1, WorkerOpenReadPolicyV1};
    #[test]
    fn native_policy_freeze_uses_no_heap_catalog_map_or_error_for_valid_and_invalid_scalars() {
        let defaults = WorkerJobSettingsV1::default();
        let open = WorkerOpenReadPolicyV1::default();
        for settings in [
            defaults,
            WorkerJobSettingsV1 {
                query_execution_seconds: Some(1),
                generate_execution_seconds: Some(86_400),
                ..defaults
            },
            WorkerJobSettingsV1 {
                queued_jobs: 1,
                queued_jobs_per_window: 2,
                ..defaults
            },
            WorkerJobSettingsV1 {
                query_execution_seconds: Some(0),
                ..defaults
            },
            WorkerJobSettingsV1 {
                result_payload_mib: u64::MAX,
                ..defaults
            },
        ] {
            let expected = FrozenHostJobPolicy::new(27, settings, open);
            let capture = NativePreconstructorCapture::start();
            let actual = FrozenHostJobPolicy::new_native(27, settings, open);
            let allocations = capture.finish();
            assert_eq!(actual, expected);
            assert_eq!(
                allocations, 0,
                "native freeze cannot construct catalog/map or an allocated diagnostic"
            );
        }
        let invalid_open = WorkerOpenReadPolicyV1 {
            evidence_window_rows: 0,
            ..open
        };
        let capture = NativePreconstructorCapture::start();
        let result = FrozenHostJobPolicy::new_native(27, defaults, invalid_open);
        let allocations = capture.finish();
        assert_eq!(result, Err(E::InvalidRequest));
        assert_eq!(allocations, 0);
    }
}

#[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
mod borrowed_release_tests {
    use super::*;
    #[test]
    fn actual_borrowed_release_matches_generated_tag7_and_widest_id_without_deep_clone() {
        let widest = "a".repeat(128);
        for id in ["job-actual", widest.as_str()] {
            let mut bytes = Vec::with_capacity(256);
            let observe = NativePreconstructorCapture::start();
            borrowed_release_body(127, id, &mut bytes);
            assert_eq!(
                observe.finish(),
                0,
                "no pre-funding DTO/String construction"
            );
            let expected = JobRequest {
                request: 127,
                body: Some(job_request::Body::Release(
                    prisena_format_plugin_contract::grpc_wire::JobReference {
                        job_id: Some(id.to_owned()),
                    },
                )),
            };
            assert_eq!(bytes, expected.encode_to_vec());
        }
    }
}
