//! Fixed native epilogues for actual rejected-before-publication cleanup.
//! No task, descriptor, heap allocation, account or balance is created here.
use super::*;
use prisena_format_plugin_contract::{
    grpc_wire::SubmitJobRequest,
    reader_retirement::{JobBinding, Kind, Message, RETIREMENT_FRAME_BYTES, Role},
};

#[derive(Clone, Copy)]
struct Id {
    bytes: [u8; 128],
    len: u8,
}
impl Id {
    fn new(value: &str) -> Option<Self> {
        if !valid_wire_id(value, 128) {
            return None;
        }
        let mut bytes = [0; 128];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Some(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("admitted native ID")
    }
}
pub(crate) struct RejectedRole {
    role: Role,
    epoch: Id,
    source: Id,
    pregrant: [u8; 32],
    release: [u8; 32],
    stage: u8,
}
impl RejectedRole {
    fn capture(
        request: &SubmitJobRequest,
        context: &CallContext,
        descriptor: &std::os::fd::OwnedFd,
    ) -> Option<[Self; 2]> {
        use prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES;
        let authority = request.source_authority.as_ref()?;
        let Some(source_authority::Scope::ReaderRange(_)) = authority.scope.as_ref() else {
            return None;
        };
        let mut header = [0; MAX_HEADER_BYTES];
        let view = crate::source_metadata::claimed_header(descriptor, &mut header).ok()?;
        let spec = view.spec();
        let epoch = context.worker_epoch.as_deref()?;
        let source = authority.source_reference.as_deref()?;
        if spec.source.worker_epoch != epoch
            || spec.source.source_reference != source
            || request.source_reference.as_deref() != Some(source)
            || request.owner.as_ref()?.window_id.as_deref() != Some(spec.operation.window_id)
            || request.operation_key.as_deref() != Some(spec.operation.operation_key)
        {
            return None;
        }
        let epoch = Id::new(epoch)?;
        let source = Id::new(source)?;
        let release = spec.source.release_nonce;
        Some([
            Self {
                role: Role::SourceRoot,
                epoch,
                source,
                pregrant: spec.source.initial_source_pregrant_nonce,
                release,
                stage: 0,
            },
            Self {
                role: Role::OpenImport,
                epoch,
                source,
                pregrant: spec.operation.operation_pregrant_nonce,
                release,
                stage: 0,
            },
        ])
    }
    pub(crate) fn frame(&self) -> Result<[u8; RETIREMENT_FRAME_BYTES], Status> {
        let mut frame = [0; RETIREMENT_FRAME_BYTES];
        Message {
            role: self.role,
            kind: match (self.role, self.stage) {
                (_, 0) => Kind::NoAcceptedJobRetired,
                (Role::OpenImport, 1) => Kind::BootstrapValuesRetired,
                _ => Kind::ControlRetired,
            },
            ordinal: self.stage + 1,
            job: JobBinding::NoAcceptedJob,
            worker_epoch: self.epoch.get(),
            source_reference: self.source.get(),
            pregrant_nonce: self.pregrant,
            role_nonce: if self.role == Role::SourceRoot {
                self.release
            } else {
                self.pregrant
            },
            payload: &[],
        }
        .encode(&mut frame)
        .map_err(|_| Status::internal("invalid fixed rejected-source epilogue"))?;
        Ok(frame)
    }
    pub(crate) fn fact_sent(&mut self) {
        self.stage += 1;
    }
    pub(crate) fn control(&self) -> bool {
        self.stage == if self.role == Role::OpenImport { 2 } else { 1 }
    }
}
impl JobRuntime {
    /// This caller already authorized the actual native request and claimed its
    /// metadata right. A rejected ACK alone cannot enter this cleanup path.
    pub(crate) fn submit_claimed_with_retirement(
        self: &Arc<Self>,
        channel: u64,
        request: SubmitJobRequest,
        descriptors: SubmissionDescriptors,
    ) -> (Result<String, Status>, Option<[RejectedRole; 2]>) {
        let candidate = descriptors
            .source
            .as_ref()
            .and_then(|descriptor| RejectedRole::capture(&request, &self.context, descriptor));
        let claimed = descriptors.source.is_some();
        let result = self.submit_claimed_on_channel(channel, request, descriptors);
        if result.is_ok() || !claimed {
            return (result, None);
        }
        let Some(candidate) = candidate else {
            return (result, None);
        };
        let key = &candidate[0];
        let Ok(state) = self.lock() else {
            return (result, None);
        };
        // Before publication all partial reader/account/FD/control owners are
        // local to submit_claimed_on_channel and have actually dropped before
        // its Err return. No adapter/producer runs before Job insertion. A late
        // failure after insertion, poison or a surviving sender is Unknown.
        let published = state
            .jobs
            .values()
            .any(|job| job.source_reference.as_deref() == Some(key.source.get()))
            || state
                .session_owners
                .values()
                .any(|session| session.source.source_reference() == key.source.get())
            || state.reader_retirements.iter().flatten().any(|group| {
                [Role::SourceRoot, Role::OpenImport, Role::Format]
                    .into_iter()
                    .any(|role| {
                        group
                            .actor(role)
                            .is_some_and(|actor| actor.source_reference() == key.source.get())
                    })
            });
        drop(state);
        if published {
            (result, None)
        } else {
            (result, Some(candidate))
        }
    }
}
