//! Concrete SAME Host raw FIFO source. The structural original never pays a
//! request's body; each NativeRawBodyData retains its own canonical event scope.
use super::{WorkerConnectionError as E, job_channel::JobChannel};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, RequestedLayout, Role, ScopeRef, SourceAllocationRequest,
    SourceOperation,
};
use std::alloc::Layout;
use tokio::sync::mpsc;
use tonic::transport::server::NativeRawBodyData;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum NativeRawJobChannelSourceFamily {
    QueueArc,
    QueueBlock,
    QueueWork,
    Container,
    ContainerWork,
    ReaderWork,
    ReaderThread,
    ReaderParker,
    MetadataWire,
    MetadataContentTypeValue,
    MetadataModeName,
    MetadataModeValue,
    MetadataMap,
    MetadataRecvHeaders,
}
pub(super) struct Sender {
    inner: mpsc::UnboundedSender<NativeRawBodyData>,
    scope: Option<ScopeRef>,
}
struct Construction {
    sender: Sender,
    receiver: mpsc::UnboundedReceiver<NativeRawBodyData>,
}
impl Sender {
    pub(super) fn structural_scope(&self) -> Option<&ScopeRef> {
        self.scope.as_ref()
    }

    #[cfg(test)]
    pub(super) fn ordinary_for_test(inner: mpsc::UnboundedSender<NativeRawBodyData>) -> Self {
        Self { inner, scope: None }
    }
    pub(super) fn send(&self, data: NativeRawBodyData) -> Result<(), E> {
        // SAFETY: this is the actual private fixed source, with one serialized
        // Host ChannelState sender and its independently enforced64 Pending.
        #[cfg(test)]
        if self.scope.is_none() {
            return self.inner.send(data).map_err(|_| E::WorkerLost);
        }
        unsafe {
            self.inner
                .send_source_native(data, self.scope.as_ref().ok_or(E::FailedPrecondition)?)
        }
        .map_err(|(error, _)| match error {
            bytes::native_funding::Error::Capacity | bytes::native_funding::Error::Refused => {
                E::CapacityExceeded
            }
            _ => E::WorkerLost,
        })
    }
}
pub fn native_raw_job_queue_requested_layouts() -> Result<[[RequestedLayout; 2]; 2], E> {
    mpsc::native_unbounded_source_requested_layouts::<NativeRawBodyData>()
        .map_err(|_| E::CapacityExceeded)
}
pub fn native_raw_job_queue_construction_requested_layouts() -> [RequestedLayout; 4] {
    let work = mpsc::native_unbounded_source_constructor_working_layouts::<NativeRawBodyData>();
    [
        RequestedLayout {
            role: Role::Backing,
            layout: work[0],
        },
        RequestedLayout {
            role: Role::Backing,
            layout: work[1],
        },
        RequestedLayout {
            role: Role::Backing,
            layout: work[2],
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Construction>(),
        },
    ]
}
pub fn native_raw_job_queue_max_live_blocks() -> Result<usize, E> {
    mpsc::native_serialized_source_max_live_blocks(
        super::job_channel::native_job_channel_max_outstanding_requests(),
    )
    .map_err(|_| E::CapacityExceeded)
}
pub fn classify_native_raw_job_channel_source_request(
    source: SourceAllocationRequest<'_>,
) -> Option<NativeRawJobChannelSourceFamily> {
    use NativeRawJobChannelSourceFamily as F;
    if matches!(
        source.operation(),
        SourceOperation::H2RawResponseMetadata(_)
    ) {
        return super::native_raw_open::classify_native_raw_metadata_source_request(source);
    }
    if source.request().ipc != IpcCharge::Control {
        return None;
    }
    let same = |expected: &[RequestedLayout]| {
        source.request().actual.len() == expected.len()
            && source
                .request()
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    match source.operation() {
        SourceOperation::TokioNativeParker => {
            super::native_job_reader::native_raw_job_reader_parker_requested_layouts()
                .ok()
                .filter(|(layouts, n)| same(&layouts[..*n]))
                .map(|_| F::ReaderParker)
        }
        SourceOperation::TokioMpscBlock => native_raw_job_queue_requested_layouts()
            .ok()
            .filter(|layouts| same(&layouts[1]))
            .map(|_| F::QueueBlock),
        SourceOperation::TokioMpscChannel => {
            if native_raw_job_queue_requested_layouts().is_ok_and(|layouts| same(&layouts[0])) {
                Some(F::QueueArc)
            } else if same(&native_raw_job_queue_construction_requested_layouts()) {
                Some(F::QueueWork)
            } else if JobChannel::raw_container_requested_layouts()
                .is_ok_and(|layouts| same(&layouts))
            {
                Some(F::Container)
            } else if same(&JobChannel::raw_container_construction_requested_layouts()) {
                Some(F::ContainerWork)
            } else if same(
                &super::native_job_reader::native_raw_job_reader_working_requested_layouts(),
            ) {
                Some(F::ReaderWork)
            } else if super::source_thread::native_raw_reader_thread_requested_layouts()
                .is_ok_and(|layouts| same(&layouts))
            {
                Some(F::ReaderThread)
            } else {
                None
            }
        }
        _ => None,
    }
}
pub(super) fn reserve(scope: &ScopeRef, actual: &[RequestedLayout]) -> Result<Charge, E> {
    // SAFETY: actual enclosing fixed source chose its compiled literal family;
    // classification/getters are data only, not original/source qualification.
    scope
        .reserve_source_request(unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::TokioMpscChannel,
                AllocationRequest {
                    actual,
                    ipc: IpcCharge::Control,
                },
            )
        })
        .map_err(|_| E::CapacityExceeded)
}
pub(super) fn channel(
    scope: &ScopeRef,
) -> Result<(Sender, mpsc::UnboundedReceiver<NativeRawBodyData>), E> {
    let work = reserve(
        scope,
        &native_raw_job_queue_construction_requested_layouts(),
    )?;
    // SAFETY: true original already owns the raw physical domain; actual
    // concrete source and all enclosing work were prepaid before constructor.
    let (sender, receiver) = unsafe {
        mpsc::unbounded_channel_source_native::<NativeRawBodyData>(
            scope,
            super::job_channel::native_job_channel_max_outstanding_requests(),
        )
    }
    .map_err(|_| E::CapacityExceeded)?;
    let Construction { sender, receiver } = Construction {
        sender: Sender {
            inner: sender,
            scope: Some(scope.clone()),
        },
        receiver,
    };
    drop(work);
    Ok((sender, receiver))
}
