//! One actual funded execution; every file is freshly prepared under that W.
use super::ranges::{Control, HeldRange, Permit, ReadError, ReadState};
use super::read_allocation::ReadAllocation;
use super::value_alias;
use arrow_array::RecordBatch;
use datafusion::error::{DataFusionError, Result};
use datafusion::execution::TaskContext;
use prisena_parquet_admission::physical::{
    OwnedArrowSchema, PhysicalError, PhysicalLimits, PhysicalOptions, RangeBatchLease,
    RangeBatches, RangeLimits, prepare_ranges_with_options,
};
use prisena_plugin_sdk::blocking_source::{BlockingBatches, ScanCheckpoint};
use prisena_plugin_sdk::local_table::TableMemberId;
use prisena_plugin_sdk::query_funding::{FundingError, QueryWorkingOwner, WorkingLease};
use std::fmt;
use std::mem::size_of;
use std::sync::{Arc, Weak};

type Reader = RangeBatches<HeldRange, Control, Permit, QueryWorkingOwner>;
type Lease = RangeBatchLease<HeldRange, Permit, Permit, QueryWorkingOwner>;
pub(super) type Values = Arc<OwnedArrowSchema<Permit>>;

pub(super) fn member(scope: &ReadAllocation<ReadState>, index: usize) -> Option<TableMemberId> {
    match &scope.get().session.cow {
        crate::cow_capture::CowScope::Frozen(recipe) => recipe.selected_members.get(index).copied(),
        crate::cow_capture::CowScope::MetadataOnly { .. } => None,
    }
}

#[derive(Debug)]
enum Cause {
    Read(ReadError),
    Physical(PhysicalError<ReadError>),
    Alias(AliasFailure),
    Schema,
    Incomplete,
}
#[derive(Debug)]
enum AliasFailure {
    Limit(&'static str),
    Unsupported(&'static str),
    Allocation,
    Arrow,
}
fn physical(error: PhysicalError<ReadError>) -> Cause {
    match error {
        PhysicalError::Interrupted(error) => Cause::Read(error),
        PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(error)) => {
            Cause::Read(error)
        }
        error => Cause::Physical(error),
    }
}
fn alias(error: value_alias::AliasError<ReadError>) -> Cause {
    match error {
        value_alias::AliasError::Interrupted(error) => Cause::Read(error),
        value_alias::AliasError::Limit(axis) => Cause::Alias(AliasFailure::Limit(axis)),
        value_alias::AliasError::Unsupported(axis) => Cause::Alias(AliasFailure::Unsupported(axis)),
        value_alias::AliasError::Allocation => Cause::Alias(AliasFailure::Allocation),
        value_alias::AliasError::Arrow(_) => Cause::Alias(AliasFailure::Arrow),
    }
}
impl Cause {
    fn classification(&self) -> super::failure::NativeFailure {
        use super::failure::NativeFailure as N;
        match self {
            Self::Read(ReadError::Funding(_)) => N::BudgetStorage,
            Self::Read(ReadError::Closed) => N::Closed,
            Self::Read(_) => N::Binding,
            Self::Physical(error) => super::failure::physical(error),
            Self::Alias(AliasFailure::Limit(_)) => N::BudgetAlias,
            Self::Alias(AliasFailure::Unsupported(_)) => N::UnsupportedAlias,
            Self::Alias(AliasFailure::Allocation) => N::Allocation,
            Self::Alias(AliasFailure::Arrow) => N::MalformedAlias,
            Self::Schema => N::Schema,
            Self::Incomplete => N::Incomplete,
        }
    }
}
#[derive(Debug)]
struct PaidError {
    cause: Cause,
    _original: WorkingLease,
}
impl fmt::Display for PaidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Read(ReadError::Source(source)) => fmt::Display::fmt(source, f),
            Cause::Read(ReadError::Funding(error)) => fmt::Display::fmt(error, f),
            Cause::Physical(error) => fmt::Display::fmt(error, f),
            Cause::Alias(AliasFailure::Limit(axis)) => {
                write!(f, "Hudi Arrow alias limit exceeded: {axis}")
            }
            Cause::Alias(AliasFailure::Unsupported(axis)) => {
                write!(f, "Hudi Arrow alias shape is unsupported: {axis}")
            }
            _ => f.write_str("Hudi checked COW scan refused"),
        }
    }
}
impl std::error::Error for PaidError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Cause::Read(ReadError::Source(source)) => Some(source),
            _ => None,
        }
    }
}
/// Before any native decoder/error constructor, funding refusals use the same
/// bounded framework admission-failure boundary as the funded SDK source itself.
/// This does not claim a failed admission manufactured a native W permit.
fn admission() -> DataFusionError {
    DataFusionError::ResourcesExhausted("Hudi checked source admission refused".into())
}

struct Batches {
    reader: Option<Reader>,
    alias_control: Option<Control>,
    leaves: Vec<usize>,
    values: Values,
    scope: ReadAllocation<ReadState>,
    actual_task: Weak<TaskContext>,
    working: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
    member_index: usize,
    // The selected members this execution reads end here: every member for
    // the whole snapshot, the next one alone for a file slice.
    member_end: usize,
    batch_rows: usize,
    failed: bool,
    error: Option<WorkingLease>,
    // Native Box + all-leaf Vec were admitted before either constructor.
    _native: WorkingLease,
}
impl Batches {
    fn open_next(&mut self) -> std::result::Result<bool, Cause> {
        (self.checkpoint)().map_err(|e| Cause::Read(ReadError::Checkpoint(e)))?;
        if self.member_index >= self.member_end {
            return Ok(false);
        }
        let Some(id) = member(&self.scope, self.member_index) else {
            return Ok(false);
        };
        let task = self
            .actual_task
            .upgrade()
            .ok_or(Cause::Read(ReadError::Closed))?;
        // The source/control pairs are consumed HERE, not returned as a provider
        // binding surface that could mix another scope or another execution W.
        let (source, mut control) = HeldRange::execution(
            &self.scope,
            id,
            self.working.clone(),
            &task,
            self.checkpoint.clone(),
        )
        .map_err(Cause::Read)?;
        let prepared = prepare_ranges_with_options(
            source,
            self.working.clone(),
            RangeLimits::bounded_columns(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
        .map_err(physical)?;
        let count = prepared.schema().num_columns();
        if count == 0 || count > self.leaves.capacity() {
            return Err(Cause::Schema);
        }
        self.leaves.clear();
        self.leaves.extend(0..count);
        let reader = prepared
            .reader(&self.leaves, self.batch_rows, control)
            .map_err(physical)?;
        let (_, alias_control) = HeldRange::execution(
            &self.scope,
            id,
            self.working.clone(),
            &task,
            self.checkpoint.clone(),
        )
        .map_err(Cause::Read)?;
        self.alias_control = Some(alias_control);
        self.reader = Some(reader);
        self.member_index += 1;
        Ok(true)
    }
    fn next_checked(&mut self) -> std::result::Result<Option<RecordBatch>, Cause> {
        loop {
            if self.reader.is_none() && !self.open_next()? {
                return Ok(None);
            }
            let reader = self.reader.as_mut().ok_or(Cause::Incomplete)?;
            match reader.next() {
                Some(Ok(physical)) => {
                    let (batch, _physical_row, lease) = physical.into_parts();
                    let control = self.alias_control.as_mut().ok_or(Cause::Incomplete)?;
                    // Preflight the actual complete graph before comparisons or
                    // Arrow reconstruction. This is the same finite bridge walk.
                    value_alias::quote::<Lease, _>(&batch, value_alias::Limits::default(), control)
                        .map_err(alias)?;
                    if batch.schema_ref().as_ref() != self.values.schema().as_ref() {
                        return Err(Cause::Schema);
                    }
                    // Reuse the EXACT original-P SchemaRef, including empty
                    // batches. with_schema moves the existing columns and makes
                    // no allocation on this already-proved equal-schema path.
                    let batch = batch
                        .with_schema(self.values.schema().clone())
                        .map_err(|_| Cause::Schema)?;
                    let result = value_alias::attach(
                        value_alias::Input::new(batch, lease),
                        value_alias::Limits::default(),
                        control,
                    )
                    .map_err(alias)?;
                    return Ok(Some(result));
                }
                Some(Err(error)) => {
                    return Err(physical(error));
                }
                None => {
                    if !reader.is_complete() {
                        return Err(Cause::Incomplete);
                    }
                    self.reader = None;
                    self.alias_control = None;
                }
            }
        }
    }
    fn failure(&mut self, cause: Cause) -> DataFusionError {
        self.failed = true;
        // Actual source/decoder/receiver state drains before publishing failure.
        self.reader = None;
        self.alias_control = None;
        if let Cause::Read(ReadError::Checkpoint(original)) = cause {
            return original;
        }
        if let Cause::Read(error) = &cause
            && super::ranges::is_closed(error)
            && let Err(original) = (self.checkpoint)()
        {
            return original;
        }
        self.scope.get().record_native(cause.classification());
        let Some(original) = self.error.take() else {
            return admission();
        };
        DataFusionError::External(Box::new(PaidError {
            cause,
            _original: original,
        }))
    }
}
impl Iterator for Batches {
    type Item = Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.next_checked() {
            Ok(Some(batch)) => Some(Ok(batch)),
            Ok(None) => None,
            Err(cause) => Some(Err(self.failure(cause))),
        }
    }
}

/// Native iterator/leaf-index/error controls plus the actual SDK driver quote.
/// Does not claim to cover helper metadata/Arrow/aliases or their retained peaks.
pub(crate) fn working_control_quote() -> std::result::Result<usize, FundingError> {
    let native = size_of::<Batches>()
        .checked_add(
            PhysicalLimits::default()
                .max_leaves
                .checked_mul(size_of::<usize>())
                .ok_or(FundingError::Arithmetic)?,
        )
        .and_then(|n| n.checked_add(size_of::<PaidError>()))
        .ok_or(FundingError::Arithmetic)?;
    native
        .checked_add(prisena_plugin_sdk::blocking_source::funded_source_execution_control_bytes()?)
        .ok_or(FundingError::Arithmetic)
}

/// Reads the selected members in `members`, in recipe order.
pub(super) fn start(
    scope: ReadAllocation<ReadState>,
    values: Values,
    members: std::ops::Range<usize>,
    batch_rows: usize,
    checkpoint: ScanCheckpoint,
    working: QueryWorkingOwner,
    actual_task: &Arc<TaskContext>,
) -> Result<BlockingBatches> {
    scope
        .get()
        .validate_task(actual_task)
        .map_err(|_| admission())?;
    drop(
        scope
            .get()
            .reads
            .execution(working.clone())
            .map_err(|_| admission())?,
    );
    let max_leaves = PhysicalLimits::default().max_leaves;
    let native_bytes = size_of::<Batches>()
        .checked_add(
            max_leaves
                .checked_mul(size_of::<usize>())
                .ok_or_else(admission)?,
        )
        .ok_or_else(admission)?;
    // One error is preadmitted before any helper/alias constructor. Its original
    // SDK source cause keeps its separate original payload grant; native errors
    // use fixed alternatives and static Display, never source excerpts.
    let error = working
        .reserve(size_of::<PaidError>())
        .map_err(|_| admission())?;
    let native = working.reserve(native_bytes).map_err(|_| admission())?;
    let mut leaves = Vec::new();
    leaves
        .try_reserve_exact(max_leaves)
        .map_err(|_| admission())?;
    if leaves.capacity() > max_leaves {
        return Err(admission());
    }
    Ok(Box::new(Batches {
        reader: None,
        alias_control: None,
        leaves,
        values,
        scope,
        actual_task: Arc::downgrade(actual_task),
        working,
        checkpoint,
        member_index: members.start,
        member_end: members.end,
        batch_rows: batch_rows.min(PhysicalLimits::default().max_batch_rows),
        failed: false,
        error: Some(error),
        _native: native,
    }))
}
