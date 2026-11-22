//! One callback's model construction and prior-paid immutable JSON output.
//! No source/Job/Query control or sealed Open account is borrowed here.
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterPayload, PayloadMemoryError, RetainedProjectionContext,
    RetainedProjectionPermit,
};
use prisena_model::document::{DOCUMENT_PAGE_SCHEMA_V1, DocumentPageResultV1, Page};
use serde_json::Value as Json;
use std::{
    alloc::Layout,
    fmt, io,
    sync::{Arc, atomic::AtomicUsize},
};

// Operational fixed control count, not price credit. A100-row page has
// fewer than24 independently paid constructors/row plus128 fixed requests.
const REQUESTS: usize = 100 * 24 + 128;
// Locked std BTree node upper:11 slots,12 edges and a <=64B audited
// header/alignment bound. For fresh <=3-key serde maps there is at most one
// node; ordered Map instead has <=4 bucket/index entries + control/storage.
// This is the same selected-source geometry as leaf allowance::node, evaluated
// with the actual model/JSON types. Pay one full request upper BEFORE each
// insertion; no object is cleared/removed or externally given spare capacity.
const JSON_BTREE: usize =
    11 * (size_of::<String>() + size_of::<Json>()) + 12 * size_of::<usize>() + 64;
const JSON_ORDERED: usize =
    4 * (size_of::<String>() + size_of::<Json>() + size_of::<usize>() + 16) + 64;
const JSON_INSERT: usize = if JSON_BTREE > JSON_ORDERED {
    JSON_BTREE
} else {
    JSON_ORDERED
};
const COLUMN_NODE: usize = 11 * size_of::<&str>() + 12 * size_of::<usize>() + 64;
pub(super) const OPEN_VALIDATION_NODE: usize =
    11 * size_of::<String>() + 12 * size_of::<usize>() + 64;
// One first native/model error: DocumentError clones at most64 bytes of our
// fixed built-in identity; AdapterFailure owns at most32-byte code +32-byte
// subject. No user path/detail is formatted. Reservation-refusal/cancellation
// mapping is the existing framework boundary when no native lease can mint.
const OUTPUT: usize = 8 * 1024 * 1024;
fn refusal() -> AdapterFailure {
    AdapterFailure::new("deltaProjectionBudgetExceeded", "action-cdf-model")
}
fn capture_memory(error: prisena_capture::CaptureFailure) -> AdapterFailure {
    match error {
        prisena_capture::CaptureFailure::Canceled => AdapterFailure::canceled(),
        prisena_capture::CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "delta")
        }
        _ => refusal(),
    }
}
fn memory(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        _ => refusal(),
    }
}

#[derive(Clone, Copy)]
enum Issuer<'a> {
    Projection(&'a RetainedProjectionContext),
    Open(&'a prisena_capture::CaptureRuntime),
}
enum Payment {
    Projection {
        _permit: RetainedProjectionPermit,
    },
    Open {
        _permit: prisena_capture::CaptureReservation,
    },
}
pub(super) struct Model<'a> {
    context: Issuer<'a>,
    // The fixed-capacity request is paid by controls before allocation.
    // Drop the complete permit Vec before that original control payment.
    payments: Vec<Payment>,
    controls: Option<Payment>,
}
impl<'a> Model<'a> {
    pub(super) fn new(context: &'a RetainedProjectionContext) -> Result<Self, AdapterFailure> {
        Self::create(Issuer::Projection(context), true)
    }
    pub(super) fn for_cdf(context: &'a RetainedProjectionContext) -> Result<Self, AdapterFailure> {
        Self::create(
            Issuer::Projection(context),
            !context.worker_memory_ceiling_active(),
        )
    }
    pub(super) fn for_open(
        context: &'a prisena_capture::CaptureRuntime,
    ) -> Result<Self, AdapterFailure> {
        Self::create(Issuer::Open(context), true)
    }
    fn checkpoint(context: Issuer<'_>) -> Result<(), AdapterFailure> {
        match context {
            Issuer::Projection(c) => c.checkpoint().map_err(memory),
            Issuer::Open(c) => c.check_live().map_err(capture_memory),
        }
    }
    fn reserve(context: Issuer<'_>, bytes: usize) -> Result<Payment, AdapterFailure> {
        Self::checkpoint(context)?;
        let bytes = u64::try_from(bytes).map_err(|_| refusal())?;
        Ok(match context {
            Issuer::Projection(c) => Payment::Projection {
                _permit: c.reserve(bytes).map_err(memory)?,
            },
            Issuer::Open(c) => Payment::Open {
                _permit: c
                    .reserve(prisena_capture::ResourceDelta::default().working_bytes(bytes))
                    .map_err(capture_memory)?,
            },
        })
    }
    fn create(context: Issuer<'a>, prepaid: bool) -> Result<Self, AdapterFailure> {
        if !prepaid {
            Self::checkpoint(context)?;
            return Ok(Self {
                context,
                payments: Vec::new(),
                controls: None,
            });
        }
        // Native bookkeeping is not free framework initialization. Its actual
        // bounded Vec request and fixed first-error mapping family are reserved
        // before allocating, without recursively storing a lease for itself.
        let bytes = Layout::array::<Payment>(REQUESTS)
            .map_err(|_| refusal())?
            .size()
            .checked_add(128)
            .ok_or_else(refusal)?;
        let controls = Self::reserve(context, bytes)?;
        let mut payments = Vec::new();
        payments
            .try_reserve_exact(REQUESTS)
            .map_err(|_| refusal())?;
        if payments.capacity() != REQUESTS {
            return Err(refusal());
        }
        Ok(Self {
            context,
            payments,
            controls: Some(controls),
        })
    }
    pub(super) fn pay(&mut self, bytes: usize) -> Result<(), AdapterFailure> {
        self.pay_quoted(|| Ok(bytes))
    }
    fn pay_quoted(
        &mut self,
        quote: impl FnOnce() -> Result<usize, AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        let bytes = if self.controls.is_some() { quote()? } else { 0 };
        Self::checkpoint(self.context)?;
        if bytes == 0 {
            return Ok(());
        }
        if self.payments.len() == REQUESTS {
            return Err(refusal());
        }
        let payment = Self::reserve(self.context, bytes)?;
        self.payments.push(payment);
        Ok(())
    }
    pub(super) fn vec<T>(&mut self, capacity: usize) -> Result<Vec<T>, AdapterFailure> {
        self.pay_quoted(|| Ok(Layout::array::<T>(capacity).map_err(|_| refusal())?.size()))?;
        let mut out = Vec::new();
        out.try_reserve_exact(capacity).map_err(|_| refusal())?;
        if size_of::<T>() != 0 && out.capacity() != capacity {
            return Err(refusal());
        }
        Ok(out)
    }
    pub(super) fn text(&mut self, text: &str) -> Result<String, AdapterFailure> {
        self.pay(text.len())?;
        let mut out = String::new();
        out.try_reserve_exact(text.len()).map_err(|_| refusal())?;
        out.push_str(text);
        Ok(out)
    }
    pub(super) fn formatted(&mut self, args: fmt::Arguments<'_>) -> Result<String, AdapterFailure> {
        // The longest built-in format is an action id with three decimal
        // integers, each at most twenty bytes on the supported platforms.
        const FORMAT_BYTES: usize = "action---byte-".len() + 3 * 20;
        let mut storage = [0; FORMAT_BYTES];
        let mut remaining = storage.as_mut_slice();
        io::Write::write_fmt(&mut remaining, args).map_err(|_| refusal())?;
        let length = FORMAT_BYTES - remaining.len();
        self.text(std::str::from_utf8(&storage[..length]).map_err(|_| refusal())?)
    }
    pub(super) fn hex(&mut self, bytes: &[u8]) -> Result<String, AdapterFailure> {
        let count = bytes.len().checked_mul(2).ok_or_else(refusal)?;
        self.pay(count)?;
        let mut out = String::new();
        out.try_reserve_exact(count).map_err(|_| refusal())?;
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for b in bytes {
            out.push(char::from(HEX[(b >> 4) as usize]));
            out.push(char::from(HEX[(b & 15) as usize]));
        }
        Ok(out)
    }
    pub(super) fn boxed<T>(&mut self, value: T) -> Result<Box<T>, AdapterFailure> {
        self.pay_quoted(|| Ok(Layout::new::<T>().size()))?;
        Ok(Box::new(value))
    }
    pub(super) fn json_number(&mut self, n: u64) -> Result<Json, AdapterFailure> {
        // Number's optional arbitrary-precision decimal constructor needs at
        // most20 bytes. Native's ordinary unit has no such feature; this named
        // alternative bound is independent of Map/other model requests.
        self.pay(20)?;
        Ok(Json::from(n))
    }
    pub(super) fn json_object<const N: usize>(
        &mut self,
        fields: [(&str, Json); N],
    ) -> Result<Json, AdapterFailure> {
        if N > 3 {
            return Err(refusal());
        }
        let mut out = serde_json::Map::new();
        for (key, value) in fields {
            let key = self.text(key)?;
            self.pay(JSON_INSERT)?;
            out.insert(key, value);
        }
        Ok(Json::Object(out))
    }
    pub(super) fn encode(mut self, page: Page) -> Result<AdapterPayload, AdapterFailure> {
        let context = match self.context {
            Issuer::Projection(c) => c,
            Issuer::Open(_) => return Err(refusal()),
        };
        let result = DocumentPageResultV1 {
            schema_version: self.text(DOCUMENT_PAGE_SCHEMA_V1)?,
            page,
        };
        // Table validation inserts each borrowed column ID in its BTreeSet.
        // Pay its named locked-source node upper per insert. Requests have a
        // distinct serializer scratch family below.
        if self.controls.is_some() {
            let (columns, requests) = validation_requests(&result.page)?;
            self.pay(columns.checked_mul(COLUMN_NODE).ok_or_else(refusal)?)?;
            // The <=3-field operation requests encode into the initial
            // 128-byte Vec without growth, with separate scratch credit.
            self.pay(requests.checked_mul(128).ok_or_else(refusal)?)?;
        } else {
            context.checkpoint().map_err(memory)?;
        }
        result
            .validate()
            .map_err(|e| AdapterFailure::new("invalidDocument", e.code))?;
        // serde's CompactFormatter streams these derived immutable model
        // primitives to Write; this length pass creates no output Vec/String.
        let mut count = EncodedLength(0);
        serde_json::to_writer(&mut count, &result).map_err(|_| refusal())?;
        if count.0 > OUTPUT {
            return Err(AdapterFailure::new("resultTooLarge", "delta-page"));
        }
        let control = Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<Encoded>())
            .map_err(|_| refusal())?
            .0
            .pad_to_align()
            .size();
        let bytes = count.0.checked_add(control).ok_or_else(refusal)?;
        #[cfg(feature = "test-support")]
        if std::env::var_os("PRISENA_DELTA_CDF_PAGE_EVIDENCE").is_some() {
            eprintln!(
                "CDF model/control reserves {} with one encoded-owner reserve",
                self.payments.len() + usize::from(self.controls.is_some())
            );
        }
        let permit = context.reserve(bytes as u64).map_err(memory)?;
        context.validate_permit(&permit).map_err(memory)?;
        let mut writer = FixedJson { bytes: Vec::new() };
        writer
            .bytes
            .try_reserve_exact(count.0)
            .map_err(|_| refusal())?;
        if writer.bytes.capacity() != count.0 {
            return Err(refusal());
        }
        serde_json::to_writer(&mut writer, &result).map_err(|_| refusal())?;
        if writer.bytes.len() != count.0 {
            return Err(refusal());
        }
        context.checkpoint().map_err(memory)?;
        drop(result);
        drop(self);
        Ok(AdapterPayload::from_shared_owner(Arc::new(Encoded {
            bytes: writer.bytes,
            _payment: permit,
        })))
    }
}
pub(super) struct EncodedLength(pub(super) usize);
impl io::Write for EncodedLength {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FixedJson {
    bytes: Vec<u8>,
}
impl io::Write for FixedJson {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.bytes.capacity() - self.bytes.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Encoded {
    bytes: Vec<u8>,
    _payment: RetainedProjectionPermit,
}
impl AsRef<[u8]> for Encoded {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
fn validation_requests(page: &Page) -> Result<(usize, usize), AdapterFailure> {
    use prisena_model::document::{Block, LinkTarget, Value};
    fn value(v: &Value) -> usize {
        usize::from(matches!(
            v,
            Value::Link {
                target: LinkTarget::DeferredPage { .. },
                ..
            }
        ))
    }
    let (mut columns, mut requests) = (0usize, page.actions.iter().map(value).sum::<usize>());
    for block in &page.blocks {
        match block {
            Block::Table {
                columns: cs,
                rows,
                more,
                previous,
                ..
            } => {
                columns = columns.checked_add(cs.len()).ok_or_else(refusal)?;
                requests = requests
                    .checked_add(
                        rows.iter().flatten().map(value).sum::<usize>()
                            + usize::from(more.is_some())
                            + usize::from(previous.is_some()),
                    )
                    .ok_or_else(refusal)?;
            }
            Block::KeyValues { rows, .. } => {
                requests = requests
                    .checked_add(rows.iter().map(|r| value(&r.value)).sum::<usize>())
                    .ok_or_else(refusal)?
            }
            Block::Code { .. } | Block::Warnings { .. } => {}
            _ => return Err(refusal()),
        }
    }
    Ok((columns, requests))
}
