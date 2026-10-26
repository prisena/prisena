//! Native format-owned Complete OCF to official checked-record importer.
//!
//! Derived from the independently tested source bridge, without a binary decoder
//! or alternate normalizer. Every caller must provide its original account and
//! a source-derived official constructor allowance before header construction.
//! This module supplies no production quota/profile or source authority.
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;
mod values;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
pub use values::{ShapeError, ValueCost};

use apache_avro::Schema;
use apache_avro::types::Value;
use iceberg::spec::{
    FormatVersion, Manifest, ManifestFile, ManifestList, ManifestMetadata, checked_records,
};
use prisena_ocf::OcfInspection;
use prisena_ocf::complete::{
    CompleteCause, CompleteCheck, CompleteCodec, CompleteControl, CompleteFailure,
    CompleteObservation, check_complete,
};

/// The initial list ceiling is checked in the Header before official Schema,
/// Value roots or DTO constructors; this is separate from the Complete4096-row
/// physical ceiling and the SDK's total source/member budgets.
pub const MAX_MANIFEST_LIST_ROWS: usize = 128;

/// Borrowed original input at its actual official constructor. Header parsing
/// is paid from captured Header bytes; normalization is paid from the complete
/// already-funded Value forest after real EOF, not stored/compressed bytes.
#[derive(Clone, Copy, Debug)]
pub enum OfficialInput<'a> {
    TableMetadata {
        source: &'a [u8],
        inspection: &'a prisena_iceberg::IcebergInspection,
    },
    WriterSchema {
        header: &'a OcfInspection,
    },
    ManifestMetadata {
        header: &'a OcfInspection,
    },
    ManifestList {
        writer: &'a Schema,
        values: &'a [Value],
        version: FormatVersion,
    },
    Manifest {
        writer: &'a Schema,
        metadata: &'a ManifestMetadata,
        values: &'a [Value],
        parent: &'a ManifestFile,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Constructor {
    TableMetadata,
    WriterSchema,
    ManifestMetadata,
    SchemaCache,
    ValueRoot { rows: usize, bytes: usize },
    ValueBatch(ValueCost),
    Normalize,
}
/// One format-owned trusted caller. reserve_official confirms a separately prepaid
/// complete finite constructor/error scope; it is not inferred from dimensions.
/// A concrete native caller must derive this full allowance from its admitted input.
/// A pool ceiling or the historical96MiB fixture scope is not that bound.
pub trait Control: CompleteControl {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Self::Error>;
    fn constructor(&mut self, _point: Constructor) {}
}

#[derive(Debug)]
pub(super) enum Semantic<E> {
    Shape(ShapeError),
    Current(E),
    Apache(apache_avro::Error),
    Iceberg(iceberg::Error),
    Json(prisena_json::JsonError<E>),
    Cache(super::schema_cache::CacheFailure<E>),
    Bootstrap(super::official_quote::bootstrap::BootstrapError),
}
impl<E: fmt::Display> fmt::Display for Semantic<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(e) => fmt::Display::fmt(e, f),
            Self::Current(e) => fmt::Display::fmt(e, f),
            Self::Apache(e) => fmt::Display::fmt(e, f),
            Self::Iceberg(e) => fmt::Display::fmt(e, f),
            Self::Json(e) => fmt::Display::fmt(e, f),
            Self::Cache(e) => fmt::Display::fmt(e, f),
            Self::Bootstrap(e) => fmt::Display::fmt(e, f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Semantic<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shape(e) => Some(e),
            Self::Current(e) => Some(e),
            Self::Apache(e) => Some(e),
            Self::Iceberg(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Cache(e) => Some(e),
            Self::Bootstrap(e) => Some(e),
        }
    }
}
struct Permits<P> {
    items: Vec<P>,
    // The Vec allocation and every element are destroyed before its own permit.
    slots: Option<P>,
}
impl<P> Default for Permits<P> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            slots: None,
        }
    }
}
impl<P> Permits<P> {
    fn push(&mut self, permit: P) -> Result<(), ShapeError> {
        if self.items.len() == self.items.capacity() {
            return Err(ShapeError::Capacity);
        }
        self.items.push(permit);
        Ok(())
    }
}
struct State<E, P> {
    first: Option<Semantic<E>>,
    writer: Option<Schema>,
    metadata: Option<ManifestMetadata>,
    values: Vec<Value>,
    declared: usize,
    // These original permits outlive all schemas, partial Values and failures.
    permits: Permits<P>,
}
impl<E, P> Default for State<E, P> {
    fn default() -> Self {
        Self {
            first: None,
            writer: None,
            metadata: None,
            values: Vec::new(),
            declared: 0,
            permits: Permits::default(),
        }
    }
}
/// No public construction/extraction or Clone. A failure payload's exact Box
/// Layout is paid before capture, then allocated only if needed. If that prior
/// split itself refuses, no Box is constructed and the original source owner
/// stays with the callback's original error until its last Drop. Callback error
/// allocations still require the caller's own original allowance.
pub struct Failure<E, P, O> {
    inner: FailureKind<E, P, O>,
}
enum FailureKind<E, P, O> {
    BeforeCapture {
        cause: E,
        _source_owner: O,
    },
    Captured {
        payload: Box<FailureContents<E, P>>,
        // Payload/partial objects and causes are destroyed BEFORE this permit.
        _wrapper: P,
    },
}
struct FailureContents<E, P> {
    semantic: Option<Semantic<E>>,
    complete: Option<CompleteFailure<E, P>>,
    _partial: State<E, P>,
}
impl<E, P, O> Failure<E, P, O> {
    fn before_capture(cause: E, source_owner: O) -> Self {
        Self {
            inner: FailureKind::BeforeCapture {
                cause,
                _source_owner: source_owner,
            },
        }
    }
    fn captured(payload: FailureContents<E, P>, wrapper: P) -> Self {
        Self {
            inner: FailureKind::Captured {
                payload: Box::new(payload),
                _wrapper: wrapper,
            },
        }
    }
    fn semantic(&self) -> Option<&Semantic<E>> {
        match &self.inner {
            FailureKind::BeforeCapture { .. } => None,
            FailureKind::Captured { payload, .. } => payload.semantic.as_ref(),
        }
    }
    fn complete(&self) -> Option<&CompleteFailure<E, P>> {
        match &self.inner {
            FailureKind::BeforeCapture { .. } => None,
            FailureKind::Captured { payload, .. } => payload.complete.as_ref(),
        }
    }
    #[cfg(test)]
    fn partial_values(&self) -> &[Value] {
        match &self.inner {
            FailureKind::BeforeCapture { .. } => &[],
            FailureKind::Captured { payload, .. } => &payload._partial.values,
        }
    }
}
impl<E: fmt::Debug, P, O> fmt::Debug for Failure<E, P, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.inner {
            FailureKind::BeforeCapture { cause, .. } => f
                .debug_struct("IcebergOcfBeforeCapture")
                .field("cause", cause)
                .finish_non_exhaustive(),
            FailureKind::Captured { payload, .. } => f
                .debug_struct("IcebergOcfFailure")
                .field("semantic", &payload.semantic)
                .field("complete", &payload.complete)
                .finish_non_exhaustive(),
        }
    }
}
impl<E: fmt::Display, P, O> fmt::Display for Failure<E, P, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let FailureKind::BeforeCapture { cause, .. } = &self.inner {
            return cause.fmt(f);
        }
        if let Some(error) = self.semantic() {
            return error.fmt(f);
        }
        if let Some(error) = self.complete() {
            return error.fmt(f);
        }
        f.write_str("Iceberg checked OCF import refused")
    }
}
impl<E: std::error::Error + 'static, P: 'static, O: 'static> std::error::Error
    for Failure<E, P, O>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let FailureKind::BeforeCapture { cause, .. } = &self.inner {
            return Some(cause);
        }
        if let Some(error) = self.semantic() {
            return Some(error);
        }
        self.complete()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}
/// This wrapper keeps output and original constructor/Value permits together.
/// A caller cloning a bare nested entry/schema must also retain this owner;
/// no lease is magically attached to stock ManifestEntryRef or Datum clones.
pub struct Owned<T, P> {
    value: T,
    observation: CompleteObservation,
    _permits: Permits<P>,
}
/// Original importer payments, moved as one opaque guard during the concrete
/// pre-paid retained transition. They cannot be extracted individually.
pub(super) struct ImportWorkingOwners<P> {
    _permits: Permits<P>,
}
impl<T, P> Owned<T, P> {
    /// Only snapshot publication can construct this proof, after its original
    /// account has reserved the complete destination and transition storage.
    pub(super) fn into_retained(
        self,
        _paid: &super::snapshot_capture::RetainedTransfer,
    ) -> (T, ImportWorkingOwners<P>) {
        (
            self.value,
            ImportWorkingOwners {
                _permits: self._permits,
            },
        )
    }
    pub fn get(&self) -> &T {
        &self.value
    }
    pub fn observation(&self) -> CompleteObservation {
        self.observation
    }
}
impl<T: fmt::Debug, P> fmt::Debug for Owned<T, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnedIcebergOcf")
            .field("value", &self.value)
            .field("observation", &self.observation)
            .finish_non_exhaustive()
    }
}
struct CheckedValues<E, P> {
    state: State<E, P>,
    observation: CompleteObservation,
    // Prepaid potential failure Box; never creates another account or credit.
    wrapper: P,
}
type CheckedResult<C, O> = Result<
    CheckedValues<<C as CompleteControl>::Error, <C as CompleteControl>::Permit>,
    Failure<<C as CompleteControl>::Error, <C as CompleteControl>::Permit, O>,
>;
type Imported<T, C, O> = Result<
    Owned<T, <C as CompleteControl>::Permit>,
    Failure<<C as CompleteControl>::Error, <C as CompleteControl>::Permit, O>,
>;
#[derive(Clone, Copy)]
enum Kind {
    List,
    Manifest,
}
fn check<C: CompleteControl>(
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CompleteCause<C::Error>> {
    control.checkpoint().map_err(CompleteCause::Interrupted)?;
    alive().map_err(CompleteCause::Interrupted)
}
fn semantic<E, P>(state: &mut State<E, P>, error: Semantic<E>) -> CompleteCause<E> {
    if state.first.is_none() {
        state.first = Some(error);
    }
    CompleteCause::Unsupported("Iceberg bridge stopped; original typed semantic cause retained")
}
fn shape<E, P>(state: &mut State<E, P>, error: ShapeError) -> CompleteCause<E> {
    semantic(state, Semantic::Shape(error))
}
fn json<C: Control>(
    bytes: &[u8],
    control: &mut C,
) -> Result<(), prisena_json::JsonError<C::Error>> {
    // Explicit finite consumer syntax profile. This preflight is not semantic
    // schema/default expansion admission; the original official permit covers it.
    prisena_json::preflight_with_rejected_keys(
        bytes,
        &prisena_json::JsonLimits {
            max_input_bytes: 256 * 1024,
            max_depth: 32,
            max_nodes: 65_536,
            max_string_bytes: 256 * 1024,
            max_total_string_bytes: 256 * 1024,
            max_container_items: 65_536,
            max_total_container_items: 65_536,
            max_number_bytes: 128,
            max_work_steps: 256 * 1024 * 64,
        },
        &[
            "$serde_json::private::RawValue",
            "$serde_json::private::Number",
        ],
        &mut || control.checkpoint(),
    )
    .map(|_| ())
}
fn header<C: Control>(
    state: &mut State<C::Error, C::Permit>,
    inspection: &OcfInspection,
    kind: Kind,
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CompleteCause<C::Error>> {
    let declared =
        usize::try_from(inspection.total_rows).map_err(|_| shape(state, ShapeError::Arithmetic))?;
    if matches!(kind, Kind::List) && declared > MAX_MANIFEST_LIST_ROWS {
        return Err(shape(state, ShapeError::Range));
    }
    // The real reader may flush at every physical OCF block. Total rows/64 is
    // not an upper bound for many small blocks; prepay each possible batch slot.
    let batches = inspection.blocks.iter().try_fold(0usize, |n, block| {
        let rows = usize::try_from(block.record_count)
            .map_err(|_| shape(state, ShapeError::Arithmetic))?;
        n.checked_add(rows.div_ceil(64))
            .ok_or_else(|| shape(state, ShapeError::Arithmetic))
    })?;
    // Per-batch Value payments, the Value root, each actual Header constructor
    // and the later EOF normalization payment coexist in this one owner.
    let official_slots = if matches!(kind, Kind::List) { 3 } else { 4 };
    let count = batches
        .checked_add(official_slots)
        .ok_or_else(|| shape(state, ShapeError::Arithmetic))?;
    let bytes = values::array_layout::<C::Permit>(count).map_err(|e| shape(state, e))?;
    let container = control
        .reserve_working(bytes as u64)
        .map_err(CompleteCause::Resource)?;
    check(control, alive)?;
    state.permits.items = Vec::with_capacity(count);
    state.permits.slots = Some(container);
    let original = control
        .reserve_official(OfficialInput::WriterSchema { header: inspection })
        .map_err(CompleteCause::Resource)?;
    state.permits.push(original).map_err(|e| shape(state, e))?;
    check(control, alive)?;
    // Complete's captured writer schema has already passed its bounded raw JSON
    // preflight. Repeat no OCF parser; the following is the official Schema ctor.
    control.constructor(Constructor::WriterSchema);
    check(control, alive)?;
    let writer = {
        let _constructor = super::official_quote::bootstrap::enter_constructor()
            .map_err(|error| semantic(state, Semantic::Bootstrap(error)))?;
        // Recheck this original input after waiting; the gate admits no read.
        check(control, alive)?;
        Schema::parse_str(&inspection.writer_schema)
            .map_err(|e| semantic(state, Semantic::Apache(e)))?
    };
    checked_records::validate_writer_profile(&writer)
        .map_err(|e| semantic(state, Semantic::Iceberg(e)))?;
    if !matches!(writer, Schema::Record(_)) {
        return Err(shape(state, ShapeError::Root));
    }
    state.writer = Some(writer);
    if matches!(kind, Kind::Manifest) {
        // Covers domain JSON checks/errors and the official Header metadata
        // copies/constructor before any of them run on this original account.
        let original = control
            .reserve_official(OfficialInput::ManifestMetadata { header: inspection })
            .map_err(CompleteCause::Resource)?;
        state.permits.push(original).map_err(|e| shape(state, e))?;
        check(control, alive)?;
        for key in ["schema", "partition-spec"] {
            let entry = inspection
                .metadata
                .iter()
                .find(|entry| entry.key == key)
                .ok_or_else(|| shape(state, ShapeError::Fields))?;
            match json(&entry.value, control) {
                Ok(()) => {}
                Err(prisena_json::JsonError::Interrupted(error)) => {
                    return Err(CompleteCause::Interrupted(error));
                }
                Err(error) => return Err(semantic(state, Semantic::Json(error))),
            }
        }
        check(control, alive)?;
        control.constructor(Constructor::ManifestMetadata);
        check(control, alive)?;
        let metadata: HashMap<String, Vec<u8>> = inspection
            .metadata
            .iter()
            .map(|entry| (entry.key.clone(), entry.value.clone()))
            .collect();
        state.metadata = Some(
            ManifestMetadata::parse(&metadata)
                .map_err(|e| semantic(state, Semantic::Iceberg(e)))?,
        );
        if let Err(error) = super::schema_cache::schema(
            &state
                .metadata
                .as_ref()
                .expect("private parsed metadata")
                .schema,
            control,
            alive,
        ) {
            return Err(semantic(state, Semantic::Cache(error)));
        }
    }
    let slots = values::array_layout::<Value>(declared).map_err(|e| shape(state, e))?;
    let permit = control
        .reserve_working(slots as u64)
        .map_err(CompleteCause::Resource)?;
    state.permits.push(permit).map_err(|e| shape(state, e))?;
    check(control, alive)?;
    control.constructor(Constructor::ValueRoot {
        rows: declared,
        bytes: slots,
    });
    check(control, alive)?;
    state.values = Vec::with_capacity(declared);
    state.declared = declared;
    Ok(())
}
fn read<C: Control, O>(
    source: Arc<[u8]>,
    source_owner: O,
    codec: CompleteCodec,
    control: &mut C,
    alive: CompleteCheck<C::Error>,
    kind: Kind,
) -> CheckedResult<C, O> {
    let wrapper = match control.reserve_working(
        std::alloc::Layout::new::<FailureContents<C::Error, C::Permit>>().size() as u64,
    ) {
        Ok(permit) => permit,
        Err(cause) => {
            return Err(Failure::before_capture(cause, source_owner));
        }
    };
    if let Err(cause) = check(control, &alive) {
        // Source storage must die BEFORE its source-specific original owner,
        // even on this new branch before ownership enters the Complete leaf.
        drop(source);
        drop(source_owner);
        return Err(current_failure(State::default(), cause, wrapper));
    }
    let state = RefCell::new(State::default());
    let current = Arc::clone(&alive);
    let complete = check_complete(
        source,
        source_owner,
        codec,
        control,
        alive,
        |inspection, control| header(&mut state.borrow_mut(), inspection, kind, control, &current),
        |batch, control| {
            let mut state = state.borrow_mut();
            let measured = values::measure(
                state
                    .writer
                    .as_ref()
                    .ok_or(CompleteCause::Unsupported("missing checked writer"))?,
                batch,
            )
            .map_err(|e| shape(&mut state, e))?;
            let permit = control
                .reserve_working(measured.heap as u64)
                .map_err(CompleteCause::Resource)?;
            state
                .permits
                .push(permit)
                .map_err(|e| shape(&mut state, e))?;
            check(control, &current)?;
            control.constructor(Constructor::ValueBatch(measured));
            check(control, &current)?;
            let State { writer, values, .. } = &mut *state;
            values::append(
                writer
                    .as_ref()
                    .ok_or(CompleteCause::Unsupported("missing checked writer"))?,
                batch,
                values,
            )
            .map_err(|e| shape(&mut state, e))
        },
    );
    let mut state = state.into_inner();
    match complete {
        Ok(complete) => {
            let observation = complete.observation();
            if observation.rows != state.values.len() as u64 || state.values.len() != state.declared
            {
                return Err(Failure::captured(
                    FailureContents {
                        semantic: Some(Semantic::Shape(ShapeError::Range)),
                        complete: None,
                        _partial: state,
                    },
                    wrapper,
                ));
            }
            // All Arrow visitor data was borrowed and copied. No raw Arrow alias
            // escapes this bridge; release Complete only after real full EOF.
            drop(complete);
            Ok(CheckedValues {
                state,
                observation,
                wrapper,
            })
        }
        Err(complete) => Err(Failure::captured(
            FailureContents {
                semantic: state.first.take(),
                complete: Some(complete),
                _partial: state,
            },
            wrapper,
        )),
    }
}
pub fn manifest_list<C: Control, O>(
    source: Arc<[u8]>,
    owner: O,
    codec: CompleteCodec,
    control: &mut C,
    alive: CompleteCheck<C::Error>,
    version: FormatVersion,
) -> Imported<ManifestList, C, O> {
    let checked = read(
        source,
        owner,
        codec,
        control,
        Arc::clone(&alive),
        Kind::List,
    )?;
    let CheckedValues {
        mut state,
        observation,
        wrapper,
    } = checked;
    if let Err(cause) = check(control, &alive) {
        // Keep original typed current failure in the existing owning Complete
        // vocabulary without constructing another source reader.
        return Err(current_failure(state, cause, wrapper));
    }
    // These are the actual complete writer Values copied under prior exact
    // payments. Deflate stored length is not a bound for this constructor tree.
    let prior = match control.reserve_official(OfficialInput::ManifestList {
        writer: state.writer.as_ref().expect("private checked writer"),
        values: &state.values,
        version,
    }) {
        Ok(prior) => prior,
        Err(error) => {
            return Err(current_failure(
                state,
                CompleteCause::Resource(error),
                wrapper,
            ));
        }
    };
    if let Err(error) = state.permits.push(prior) {
        return Err(Failure::captured(
            FailureContents {
                semantic: Some(Semantic::Shape(error)),
                complete: None,
                _partial: state,
            },
            wrapper,
        ));
    }
    if let Err(cause) = check(control, &alive) {
        return Err(current_failure(state, cause, wrapper));
    }
    control.constructor(Constructor::Normalize);
    if let Err(cause) = check(control, &alive) {
        return Err(current_failure(state, cause, wrapper));
    }
    // Keep the ACTUAL V1 Eq/OnceLock/official normalization under the same
    // constructor-only gate. All I/O and Complete decoding already finished.
    let _constructor = if version == FormatVersion::V1 {
        match super::official_quote::bootstrap::enter_constructor() {
            Ok(guard) => Some(guard),
            Err(error) => {
                return Err(Failure::captured(
                    FailureContents {
                        semantic: Some(Semantic::Bootstrap(error)),
                        complete: None,
                        _partial: state,
                    },
                    wrapper,
                ));
            }
        }
    } else {
        None
    };
    // The V1 gate can wait while this original Job/alive source is canceled,
    // expired or revoked. Recheck AFTER acquisition before moving any Values or
    // entering the genuine normalizer; owning refusal retains the original fee.
    if version == FormatVersion::V1
        && let Err(cause) = check(control, &alive)
    {
        return Err(current_failure(state, cause, wrapper));
    }
    let values = std::mem::take(&mut state.values);
    match checked_records::manifest_list(
        state.writer.as_ref().expect("private checked writer"),
        values,
        version,
    ) {
        Ok(value) => Ok(Owned {
            value,
            observation,
            _permits: state.permits,
        }),
        Err(error) => Err(Failure::captured(
            FailureContents {
                semantic: Some(Semantic::Iceberg(error)),
                complete: None,
                _partial: state,
            },
            wrapper,
        )),
    }
}
pub fn manifest<C: Control, O>(
    source: Arc<[u8]>,
    owner: O,
    codec: CompleteCodec,
    control: &mut C,
    alive: CompleteCheck<C::Error>,
    parent: &ManifestFile,
) -> Imported<Manifest, C, O> {
    let checked = read(
        source,
        owner,
        codec,
        control,
        Arc::clone(&alive),
        Kind::Manifest,
    )?;
    let CheckedValues {
        mut state,
        observation,
        wrapper,
    } = checked;
    if let Err(cause) = check(control, &alive) {
        return Err(current_failure(state, cause, wrapper));
    }
    let prior = match control.reserve_official(OfficialInput::Manifest {
        writer: state.writer.as_ref().expect("private checked writer"),
        metadata: state
            .metadata
            .as_ref()
            .expect("private checked manifest metadata"),
        values: &state.values,
        parent,
    }) {
        Ok(prior) => prior,
        Err(error) => {
            return Err(current_failure(
                state,
                CompleteCause::Resource(error),
                wrapper,
            ));
        }
    };
    if let Err(error) = state.permits.push(prior) {
        return Err(Failure::captured(
            FailureContents {
                semantic: Some(Semantic::Shape(error)),
                complete: None,
                _partial: state,
            },
            wrapper,
        ));
    }
    if let Err(cause) = check(control, &alive) {
        return Err(current_failure(state, cause, wrapper));
    }
    control.constructor(Constructor::Normalize);
    if let Err(cause) = check(control, &alive) {
        return Err(current_failure(state, cause, wrapper));
    }
    let values = std::mem::take(&mut state.values);
    let metadata = state
        .metadata
        .take()
        .expect("private checked manifest metadata");
    match checked_records::manifest(
        state.writer.as_ref().expect("private checked writer"),
        metadata,
        values,
        parent,
    ) {
        Ok(value) => Ok(Owned {
            value,
            observation,
            _permits: state.permits,
        }),
        Err(error) => Err(Failure::captured(
            FailureContents {
                semantic: Some(Semantic::Iceberg(error)),
                complete: None,
                _partial: state,
            },
            wrapper,
        )),
    }
}
fn current_failure<E, P, O>(
    mut state: State<E, P>,
    cause: CompleteCause<E>,
    wrapper: P,
) -> Failure<E, P, O> {
    // No fake CompleteFailure constructor: that type belongs to the OCF leaf.
    // Preserve the original current cause in our own typed field instead.
    let semantic = match cause {
        CompleteCause::Interrupted(error) | CompleteCause::Resource(error) => {
            Semantic::Current(error)
        }
        CompleteCause::Invalid(_) | CompleteCause::Unsupported(_) => {
            Semantic::Shape(ShapeError::Type)
        }
    };
    state.first = None;
    Failure::captured(
        FailureContents {
            semantic: Some(semantic),
            complete: None,
            _partial: state,
        },
        wrapper,
    )
}

#[cfg(test)]
pub(crate) fn observe_test_requests<T>(action: impl FnOnce() -> T) -> (T, usize, usize) {
    tests::observe_requested(action)
}

#[cfg(test)]
pub(crate) fn exact_quote_test_runtime(bytes: u64) -> prisena_capture::CaptureRuntime {
    tests::exact_source_quote_runtime(bytes)
}
