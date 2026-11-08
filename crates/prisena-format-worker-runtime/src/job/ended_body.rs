//! ONE actual known original's pre-existing bounded body owner. It is created
//! and paid while that original is current; discard callbacks cannot allocate
//! a body, DTO, working reservation or replacement payer after cancellation.
use crate::{HdfsBootstrapLoan, HdfsBootstrapScope, HdfsExecutionError};
use prisena_format_plugin_contract::{
    native_job_request_decode as decoder, native_job_request_prefix as wire,
    native_protobuf_view::{Error as WireError, Fields},
};
use sha2::{Digest, Sha256};
use std::{alloc::Layout, mem::ManuallyDrop};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Identity,
    Capacity,
    Extent,
    Digest,
    Body,
    Replay,
}
// The Node contains only this inline owner. Its independently paid Box and
// Vec are both physically freed BEFORE this owner's original loan retires.
pub(crate) struct EndedBodyOwner {
    storage: Option<Box<EndedBodyStorage>>,
    original: crate::HdfsExecutionHandle,
    payment: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
struct EndedBodyStorage {
    bytes: Vec<u8>,
    digest: Option<Sha256>,
    used: usize,
    expected: usize,
    expected_sha: [u8; 32],
    active: bool,
    verified: bool,
    release: bool,
}
impl EndedBodyOwner {
    /// Exact independent source extents, to be in THIS original's pre-144
    /// profile. Header/selector or another original's first ticket pays none.
    pub(crate) fn requested_layouts() -> [Layout; 3] {
        [
            Layout::array::<u8>(wire::MAX_BODY_BYTES).expect("fixed body extent"),
            Layout::new::<EndedBodyStorage>(),
            decoder::validation_working_layout()
                .extend(
                    super::native_controls::native_control_source_working_layout()
                        .expect("fixed native control source"),
                )
                .expect("fixed ended-body source working")
                .0
                .pad_to_align(),
        ]
    }
    pub(crate) fn new_before_cancel(
        scope: &HdfsBootstrapScope,
        original: &crate::HdfsExecutionHandle,
    ) -> Result<Self, HdfsExecutionError> {
        if !scope.belongs_to_original(original) {
            return Err(HdfsExecutionError::Authority);
        }
        original.check_current()?;
        let layouts = Self::requested_layouts();
        let bytes = layouts
            .iter()
            .try_fold(0usize, |n, layout| n.checked_add(layout.size()))
            .ok_or(HdfsExecutionError::Capacity)?;
        let alignment = layouts.iter().map(Layout::align).max().unwrap_or(1);
        let layout =
            Layout::from_size_align(bytes, alignment).map_err(|_| HdfsExecutionError::Capacity)?;
        let payment = scope.reserve(layout, wire::MAX_BODY_BYTES)?;
        original.check_current()?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(wire::MAX_BODY_BYTES)
            .map_err(|_| HdfsExecutionError::Capacity)?;
        if bytes.capacity() != wire::MAX_BODY_BYTES {
            return Err(HdfsExecutionError::Invariant);
        }
        bytes.resize(wire::MAX_BODY_BYTES, 0);
        Ok(Self {
            storage: Some(Box::new(EndedBodyStorage {
                bytes,
                digest: None,
                used: 0,
                expected: 0,
                expected_sha: [0; 32],
                active: false,
                verified: false,
                release: false,
            })),
            original: original.clone(),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    // Return only the moved value. The actual Box cannot escape this
    // outlined frame and is physically freed before its caller can credit.
    #[inline(never)]
    fn take_storage(&mut self) -> Option<EndedBodyStorage> {
        self.storage.take().map(|storage| *storage)
    }
    fn storage(&mut self) -> Result<&mut EndedBodyStorage, Error> {
        self.storage.as_deref_mut().ok_or(Error::Capacity)
    }
    pub(crate) fn is_release(&self) -> Result<bool, Error> {
        let storage = self.storage.as_deref().ok_or(Error::Capacity)?;
        if !storage.active || !storage.verified {
            return Err(Error::Replay);
        }
        Ok(storage.release)
    }
    pub(crate) fn begin(&mut self, prefix: &wire::Prefix<'_>) -> Result<(), Error> {
        let this = self.storage()?;
        if this.active {
            return Err(Error::Replay);
        }
        let expected = prefix.body_bytes as usize;
        if expected == 0 || expected > wire::MAX_BODY_BYTES {
            return Err(Error::Extent);
        }
        this.used = 0;
        this.expected = expected;
        this.expected_sha = prefix.body_sha256;
        this.digest = Some(Sha256::new());
        this.active = true;
        this.verified = false;
        Ok(())
    }
    pub(crate) fn append(&mut self, chunk: &[u8]) -> Result<(), Error> {
        let this = self.storage()?;
        if !this.active || this.verified {
            return Err(Error::Replay);
        }
        let end = this
            .used
            .checked_add(chunk.len())
            .filter(|end| *end <= this.expected)
            .ok_or(Error::Extent)?;
        this.bytes[this.used..end].copy_from_slice(chunk);
        this.digest.as_mut().ok_or(Error::Body)?.update(chunk);
        this.used = end;
        Ok(())
    }
    pub(crate) fn verify(
        &mut self,
        prefix: &wire::Prefix<'_>,
        actual_context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<Option<&str>, Error> {
        let this = self.storage()?;
        if !this.active
            || this.verified
            || this.used != this.expected
            || this.expected != prefix.body_bytes as usize
            || this.expected_sha != prefix.body_sha256
        {
            return Err(Error::Extent);
        }
        let sha: [u8; 32] = this.digest.take().ok_or(Error::Body)?.finalize().into();
        if sha != this.expected_sha {
            return Err(Error::Digest);
        }
        let raw = &this.bytes[..this.used];
        // Complete actual canonical validation of ALL 21 reachable types and
        // fields, including the end of a full 64KiB body. No DTO constructor.
        let _quote = decoder::preflight(raw).map_err(|_| Error::Body)?;
        let identity = known_identity(raw).map_err(|_| Error::Body)?;
        if identity.request != prefix.request
            || Some(identity.job) != prefix.registered_id
            || identity.context.is_some_and(|(epoch, connection)| {
                Some(epoch) != actual_context.worker_epoch.as_deref()
                    || connection != actual_context.connection_epoch
            })
            || (identity.kind != 7 && identity.context.is_none())
        {
            return Err(Error::Identity);
        }
        if identity.kind == 4
            && identity.nonce.is_none_or(|nonce| {
                !prisena_format_plugin_contract::grpc::valid_wire_id(nonce, 128)
            })
        {
            return Err(Error::Identity);
        }
        this.verified = true;
        this.release = identity.kind == 7;
        Ok(identity.descriptor_ticket)
    }
    pub(crate) fn consume(&mut self) -> Result<(), Error> {
        let this = self.storage()?;
        if !this.active || !this.verified {
            return Err(Error::Replay);
        }
        // No borrowed identity escapes. Retain same pre-existing capacity and
        // original invoice; clear data rather than minting a free/new buffer.
        this.bytes[..this.used].fill(0);
        this.used = 0;
        this.expected = 0;
        this.expected_sha = [0; 32];
        this.active = false;
        this.verified = false;
        Ok(())
    }
}
impl Drop for EndedBodyOwner {
    fn drop(&mut self) {
        if let Some(storage) = self.take_storage() {
            // The consuming outlined frame has physically freed the Box.
            let EndedBodyStorage {
                mut bytes, digest, ..
            } = storage;
            bytes.fill(0);
            {
                let _retired_bytes = bytes;
            }
            {
                let _retired_digest = digest;
            }
        }
        if std::thread::panicking() {
            self.original.poison_account();
        }
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
    }
}
struct Identity<'a> {
    request: u64,
    kind: u32,
    job: &'a str,
    context: Option<(&'a str, u64)>,
    nonce: Option<&'a str>,
    descriptor_ticket: Option<&'a str>,
}
fn known_identity(raw: &[u8]) -> Result<Identity<'_>, WireError> {
    let mut fields = Fields::new(raw)?;
    let mut request = 0;
    let mut body = None;
    while let Some(field) = fields.next_field()? {
        match field.number {
            1 => request = field.varint()?,
            3..=10 => body = Some((field.number, field.bytes()?)),
            _ => return Err(WireError::Unknown),
        }
    }
    let (kind, raw) = body.ok_or(WireError::Value)?;
    let mut fields = Fields::new(raw)?;
    let mut context = None;
    let mut job = None;
    let mut nonce = None;
    let mut descriptor_ticket = None;
    while let Some(field) = fields.next_field()? {
        if kind == 7 {
            if field.number == 1 {
                job = Some(field.text()?);
            }
            continue;
        }
        if field.number == 1 {
            let mut values = Fields::new(field.bytes()?)?;
            let mut epoch = None;
            let mut connection = 0;
            while let Some(value) = values.next_field()? {
                match value.number {
                    1 => epoch = Some(value.text()?),
                    2 => connection = value.varint()?,
                    _ => return Err(WireError::Unknown),
                }
            }
            context = Some((epoch.ok_or(WireError::Value)?, connection));
        } else if field.number == if kind == 4 { 3 } else { 2 } {
            let mut values = Fields::new(field.bytes()?)?;
            while let Some(value) = values.next_field()? {
                if value.number == 1 {
                    job = Some(value.text()?);
                }
            }
        } else if kind == 4 && field.number == 4 {
            nonce = Some(field.text()?);
        } else if kind == 8 && field.number == 3 {
            descriptor_ticket = Some(field.text()?);
        }
    }
    Ok(Identity {
        request,
        kind,
        job: job.ok_or(WireError::Value)?,
        context,
        nonce,
        descriptor_ticket,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_execution::{
        HdfsExecutionOwner,
        tests::{info, profile, sender_deallocation},
    };
    use prisena_format_plugin_contract::grpc_wire::{
        CallContext, CredentialMaterial, JobReference, JobRequest, SupplyCredentialsRequest,
        job_request,
    };
    use prost::Message;
    use tokio_util::sync::CancellationToken;
    std::thread_local! {
        static BODY_CREDITS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static BODY_FEE:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
    }
    struct Observe;
    impl Drop for Observe {
        fn drop(&mut self) {
            crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        }
    }
    fn before_credit(live: usize, ipc: usize) {
        if ipc == wire::MAX_BODY_BYTES && live == BODY_FEE.with(|value| value.get()) {
            assert!(
                sender_deallocation::both_freed(),
                "actual body Vec AND outlined Box free before their original fee"
            );
            BODY_CREDITS.with(|value| value.set(value.get() + 1));
        }
    }
    fn original() -> (HdfsExecutionOwner, CancellationToken) {
        // Exact enlarged COMPONENT fixture only. These getters do not qualify
        // a production source, alter a hard cap or turn an old32K profileSome.
        let layouts = EndedBodyOwner::requested_layouts();
        let mut info = info();
        let mut profile = profile();
        profile.bootstrap.live_bytes = layouts.iter().map(Layout::size).sum::<usize>()
            + HdfsBootstrapScope::requested_layout().unwrap().size();
        profile.bootstrap.ipc_bytes = wire::MAX_BODY_BYTES;
        info.bootstrap_values_predebited_bytes = profile.bootstrap.live_bytes;
        info.bootstrap_ipc_predebited_bytes = profile.bootstrap.ipc_bytes;
        let call = CancellationToken::new();
        let owner = HdfsExecutionOwner::import_prejob_original_open(
            profile,
            &info,
            call.clone(),
            CancellationToken::new(),
        )
        .unwrap();
        (owner, call)
    }
    #[test]
    fn actual_prior_body_retains_full64k_after_cancel_validates_tail_and_frees_before_credit() {
        let (original, call) = original();
        let handle = original.handle();
        let scope = handle.bootstrap_scope().unwrap();
        let mut owner = EndedBodyOwner::new_before_cancel(&scope, &handle).unwrap();
        let storage = owner.storage.as_ref().unwrap();
        let box_address = &**storage as *const EndedBodyStorage as usize;
        let vec_address = storage.bytes.as_ptr() as usize;
        let _watch = sender_deallocation::watch_two(box_address, vec_address);
        let context = CallContext {
            worker_epoch: Some("epoch-original".into()),
            connection_epoch: 1,
        };
        let mut request = JobRequest {
            request: 9,
            body: Some(job_request::Body::Credentials(SupplyCredentialsRequest {
                context: Some(context.clone()),
                job: Some(JobReference {
                    job_id: Some("job-original".into()),
                }),
                material: Some(CredentialMaterial {
                    secret_access_key: vec![1; wire::MAX_BODY_BYTES - 128],
                    ..Default::default()
                }),
                ..Default::default()
            })),
        };
        let size = request.encoded_len();
        let Some(job_request::Body::Credentials(credentials)) = request.body.as_mut() else {
            panic!("actual credentials")
        };
        let secret = &mut credentials.material.as_mut().unwrap().secret_access_key;
        secret.resize(secret.len() + wire::MAX_BODY_BYTES - size, 1);
        let raw = request.encode_to_vec();
        assert_eq!(raw.len(), wire::MAX_BODY_BYTES);
        let prefix = wire::Prefix {
            selector: wire::Selector::KnownJob,
            request: 9,
            connection_epoch: 1,
            body_bytes: raw.len() as u32,
            body_sha256: Sha256::digest(&raw).into(),
            metadata_ticket: None,
            registered_id: Some("job-original"),
        };
        let before = scope.observed_source_subloans();
        let parent = handle.usage().bootstrap_values_bytes;
        call.cancel();
        assert!(handle.check_current().is_err());
        owner.begin(&prefix).unwrap();
        for chunk in raw.chunks(113) {
            owner.append(chunk).unwrap();
        }
        assert!(owner.verify(&prefix, &context).unwrap().is_none());
        assert!(!owner.is_release().unwrap());
        owner.consume().unwrap();
        assert_eq!(
            before,
            scope.observed_source_subloans(),
            "drain/verify/consume cannot reserve another byte after cancel"
        );
        let Some(job_request::Body::Credentials(credentials)) = request.body.as_mut() else {
            panic!("actual credentials")
        };
        credentials
            .material
            .as_mut()
            .unwrap()
            .secret_access_key
            .pop();
        let mut malformed = request.encode_to_vec();
        assert_eq!(malformed.len(), wire::MAX_BODY_BYTES - 1);
        // Full64K hash matches, but zero at the actual outer message boundary
        // is a noncanonical/unknown protobuf field, after the long byte value.
        malformed.push(0);
        let mut wrong = prefix;
        wrong.body_sha256 = Sha256::digest(&malformed).into();
        owner.begin(&wrong).unwrap();
        owner.append(&malformed).unwrap();
        assert!(
            owner.begin(&wrong).is_err(),
            "an active raw body cannot be replaced"
        );
        assert_eq!(owner.verify(&wrong, &context), Err(Error::Body));
        assert_eq!(before, scope.observed_source_subloans());
        BODY_FEE.with(|value| {
            value.set(
                EndedBodyOwner::requested_layouts()
                    .iter()
                    .map(Layout::size)
                    .sum(),
            )
        });
        BODY_CREDITS.with(|value| value.set(0));
        crate::hdfs_bootstrap::set_subloan_credit_observer(Some(before_credit));
        let _observe = Observe;
        drop(owner);
        assert_eq!(BODY_CREDITS.with(|value| value.get()), 1);
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            parent,
            "parent remains prior-paid while same real scope lives"
        );
        assert_eq!(
            scope.observed_source_subloans().0,
            HdfsBootstrapScope::requested_layout().unwrap().size()
        );
        drop(scope);
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_body_owner_refuses_old32k_before_ctor_and_panic_keeps_original_debt() {
        let small_info = info();
        let small = HdfsExecutionOwner::import_prejob_original_open(
            profile(),
            &small_info,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle = small.handle();
        let scope = handle.bootstrap_scope().unwrap();
        let before = scope.observed_source_subloans();
        assert!(EndedBodyOwner::new_before_cancel(&scope, &handle).is_err());
        assert_eq!(before, scope.observed_source_subloans());
        assert!(!handle.usage().fault);
        let (original, _call) = original();
        let handle = original.handle();
        let scope = handle.bootstrap_scope().unwrap();
        let owner = EndedBodyOwner::new_before_cancel(&scope, &handle).unwrap();
        let parent = handle.usage().bootstrap_values_bytes;
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _owner = owner;
            panic!("actual body owner unwind");
        }));
        assert!(panic.is_err());
        assert!(handle.usage().fault);
        assert_eq!(handle.usage().bootstrap_values_bytes, parent);
        drop(scope);
        assert_eq!(handle.usage().bootstrap_values_bytes, parent);
    }
}
