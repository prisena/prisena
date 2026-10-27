//! One Query's value-only payment and retirement. There is no source, Session,
//! provider, Job or TaskContext here. Constructor footprints are admitted before
//! allocation. Opaque Schema/Fields/RecordBatch containers keep ADR-0198's
//! framework boundary; this is neither complete P/W nor RSS/account-zero proof.
//! The canonical erased std Arc shell is bounded/prepaid administrative storage,
//! with no production Weak/raw escape. Its final allocator epilogue is a separate
//! framework boundary: a payload-held lease cannot prove the outer Arc has freed.
//! The real Job zero fence runs only after complete owner Drop returns. Source
//! Buffer/Array/Field/timezone controls do not use this shell exclusion.
use std::alloc::Layout;
use std::fmt;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use datafusion::arrow::datatypes::{DataType, FieldRef, SchemaRef};
use datafusion::error::{DataFusionError, Result as DataFusionResult};
use prisena_duckdb::{Error as LeafError, ScanValueRetirement};
use prisena_model::document::{MAX_QUERY_CATALOG_COLUMNS, MAX_QUERY_CATALOG_TABLES};
use prisena_plugin_sdk::query_funding::{
    PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};

pub(super) const MAX_PLANS: usize = 128;
pub(super) const MAX_EXECUTIONS: usize = 128;
pub(super) const MAX_COLUMNS: usize = 64;
const MAX_SCHEMAS: usize = MAX_QUERY_CATALOG_TABLES + MAX_PLANS;
// Rust1.98.1 macOS64 std Mutex allocates this native object on first lock.
pub(super) const NATIVE_MUTEX_BYTES: usize = 64;

pub(super) fn budget_error() -> DataFusionError {
    DataFusionError::ResourcesExhausted("DuckDB source allowance refused".into())
}
pub(super) fn checked_sum(values: impl IntoIterator<Item = usize>) -> DataFusionResult<usize> {
    values.into_iter().try_fold(0usize, |sum, value| {
        sum.checked_add(value).ok_or_else(budget_error)
    })
}
pub(super) fn arc_bytes<T>() -> DataFusionResult<usize> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| budget_error())
}
fn reserve(planning: &QueryPlanningOwner, bytes: usize) -> DataFusionResult<PlanningLease> {
    planning.reserve(bytes).map_err(|_| budget_error())
}

struct SchemaValue {
    schema: Option<SchemaRef>,
    // Held until all observable Field payloads have physically retired, even
    // after the Schema anchor itself has been destroyed.
    credit: Option<PlanningLease>,
}
struct ExecutionValue {
    native: Option<ScanValueRetirement>,
    error: Option<Arc<LeafError>>,
    // Iterator/error controls stay paid past producer EOF through the actual
    // post-consumer fence. This value cannot retain the iterator or its source.
    _external: WorkingLease,
}
struct Values {
    schemas: [Option<SchemaValue>; MAX_SCHEMAS],
    schema_count: usize,
    fields: [Option<FieldRef>; MAX_QUERY_CATALOG_COLUMNS],
    field_count: usize,
    timezones: [Option<Arc<str>>; MAX_QUERY_CATALOG_COLUMNS],
    timezone_count: usize,
    executions: [Option<ExecutionValue>; MAX_EXECUTIONS],
    execution_count: usize,
}
impl Values {
    fn new() -> Self {
        Self {
            schemas: std::array::from_fn(|_| None),
            schema_count: 0,
            fields: std::array::from_fn(|_| None),
            field_count: 0,
            timezones: std::array::from_fn(|_| None),
            timezone_count: 0,
            executions: std::array::from_fn(|_| None),
            execution_count: 0,
        }
    }
    fn drop_in_payment_order(&mut self) {
        for value in self.schemas.iter_mut().flatten() {
            drop(value.schema.take());
        }
        for field in &mut self.fields {
            drop(field.take());
        }
        for timezone in &mut self.timezones {
            drop(timezone.take());
        }
        for value in &mut self.schemas {
            if let Some(mut value) = value.take() {
                drop(value.credit.take());
            }
        }
        for value in &mut self.executions {
            drop(value.take());
        }
    }
}

struct ValueState {
    closed: AtomicBool,
    values: Mutex<Values>,
    planning: QueryPlanningOwner,
    _construction: PlanningLease,
}
pub(super) struct ValueRegistry {
    state: Option<ValueState>,
}
impl ValueRegistry {
    pub fn construction_bytes() -> DataFusionResult<usize> {
        checked_sum([arc_bytes::<Self>()?, NATIVE_MUTEX_BYTES])
    }
    pub fn new(planning: QueryPlanningOwner) -> DataFusionResult<Arc<Self>> {
        let construction = reserve(&planning, Self::construction_bytes()?)?;
        let state = ValueState {
            closed: AtomicBool::new(false),
            values: Mutex::new(Values::new()),
            planning,
            _construction: construction,
        };
        // Warm the native Mutex only after its constructor footprint is paid.
        drop(state.values.lock().map_err(|_| budget_error())?);
        Ok(Arc::new(Self { state: Some(state) }))
    }
    fn state(&self) -> DataFusionResult<&ValueState> {
        self.state.as_ref().ok_or_else(budget_error)
    }
    pub fn planning(&self) -> DataFusionResult<&QueryPlanningOwner> {
        Ok(&self.state()?.planning)
    }
    pub fn reserve_planning(&self, bytes: usize) -> DataFusionResult<PlanningLease> {
        let state = self.state()?;
        if state.closed.load(Ordering::Acquire) {
            return Err(budget_error());
        }
        reserve(&state.planning, bytes)
    }

    /// The caller reserves before constructing this schema. Full schemas own
    /// native name/Field payloads; projections only clone those same FieldRefs.
    pub fn keep_schema(
        &self,
        schema: SchemaRef,
        credit: PlanningLease,
        full: bool,
    ) -> DataFusionResult<()> {
        let value = SchemaValue {
            schema: Some(schema),
            credit: Some(credit),
        };
        let state = self.state()?;
        let mut values = state.values.lock().map_err(|_| budget_error())?;
        let schema = value.schema.as_ref().ok_or_else(budget_error)?;
        if state.closed.load(Ordering::Acquire)
            || values.schema_count == MAX_SCHEMAS
            || (full
                && values
                    .field_count
                    .checked_add(schema.fields().len())
                    .is_none_or(|n| n > MAX_QUERY_CATALOG_COLUMNS))
            || !schema.metadata().is_empty()
            || schema
                .fields()
                .iter()
                .any(|field| !field.metadata().is_empty())
            || (full
                && values
                    .timezone_count
                    .checked_add(
                        schema
                            .fields()
                            .iter()
                            .filter(|field| {
                                matches!(field.data_type(), DataType::Timestamp(_, Some(_)))
                            })
                            .count(),
                    )
                    .is_none_or(|n| n > MAX_QUERY_CATALOG_COLUMNS))
        {
            return Err(budget_error());
        }
        if full {
            for field in schema.fields() {
                let index = values.field_count;
                values.fields[index] = Some(Arc::clone(field));
                values.field_count += 1;
                if let DataType::Timestamp(_, Some(timezone)) = field.data_type() {
                    let index = values.timezone_count;
                    values.timezones[index] = Some(Arc::clone(timezone));
                    values.timezone_count += 1;
                }
            }
        }
        let index = values.schema_count;
        values.schemas[index] = Some(value);
        values.schema_count += 1;
        Ok(())
    }

    /// Called after SDK W admission, before any cursor/native connection. The
    /// fixed slot and original external credit are never a new W allowance.
    pub fn execution(
        &self,
        working: &QueryWorkingOwner,
        external_bytes: usize,
    ) -> DataFusionResult<usize> {
        let state = self.state()?;
        let mut values = state.values.lock().map_err(|_| budget_error())?;
        if state.closed.load(Ordering::Acquire) || values.execution_count == MAX_EXECUTIONS {
            return Err(budget_error());
        }
        let external = working
            .reserve(external_bytes)
            .map_err(|_| budget_error())?;
        let index = values.execution_count;
        values.executions[index] = Some(ExecutionValue {
            native: None,
            error: None,
            _external: external,
        });
        values.execution_count += 1;
        Ok(index)
    }
    pub fn attach(&self, index: usize, native: ScanValueRetirement) -> DataFusionResult<()> {
        let state = self.state()?;
        let mut values = state.values.lock().map_err(|_| budget_error())?;
        if state.closed.load(Ordering::Acquire) {
            return Err(budget_error());
        }
        let entry = values
            .executions
            .get_mut(index)
            .and_then(Option::as_mut)
            .ok_or_else(budget_error)?;
        if entry.native.is_some() {
            return Err(budget_error());
        }
        entry.native = Some(native);
        Ok(())
    }
    pub fn error_bytes() -> DataFusionResult<usize> {
        checked_sum([arc_bytes::<LeafError>()?, size_of::<ErrorValue>()])
    }
    /// Keep the original inline native cause, not a formatted/unbounded error.
    /// Its anchor detects source-error aliases at the same value fence.
    pub fn native_error(&self, index: usize, error: LeafError) -> DataFusionError {
        let Ok(state) = self.state() else {
            return budget_error();
        };
        let Ok(mut values) = state.values.lock() else {
            return budget_error();
        };
        let Some(entry) = values.executions.get_mut(index).and_then(Option::as_mut) else {
            return budget_error();
        };
        if state.closed.load(Ordering::Acquire) || entry.error.is_some() {
            return budget_error();
        }
        let error = Arc::new(error);
        let result = DataFusionError::External(Box::new(ErrorValue(Arc::clone(&error))));
        entry.error = Some(error);
        result
    }

    fn retire(&self) -> Result<(), RetirementFailure> {
        let state = self.state().map_err(|_| retirement_error())?;
        state.closed.store(true, Ordering::Release);
        let mut values = state.values.lock().map_err(|_| retirement_error())?;
        // Do not destroy a live source/control node. All source weak stop
        // handles must have dropped before this independent value-only fence.
        for entry in values.executions.iter_mut().flatten() {
            if let Some(native) = &entry.native {
                native.retire().map_err(|_| retirement_error())?;
            }
            if entry
                .error
                .as_mut()
                .is_some_and(|error| Arc::get_mut(error).is_none())
            {
                return Err(retirement_error());
            }
        }
        for schema in values.schemas.iter_mut().flatten() {
            if schema
                .schema
                .as_mut()
                .is_some_and(|schema| Arc::get_mut(schema).is_none())
            {
                return Err(retirement_error());
            }
        }
        // Schema/Fields containers are an opaque framework boundary. Destroy
        // our unique Schema anchors first; then individual FieldRef anchors
        // detect escaped nonempty Fields and strong/weak Field aliases.
        for schema in values.schemas.iter_mut().flatten() {
            drop(schema.schema.take());
        }
        for field in values.fields.iter_mut().flatten() {
            if Arc::get_mut(field).is_none() {
                return Err(retirement_error());
            }
        }
        // DataType::Timestamp can escape as an independent clone while every
        // Schema/Field is already unique. Destroy Field payloads first, then
        // require the separately paid timezone payload/control to be unique.
        for field in &mut values.fields {
            drop(field.take());
        }
        for timezone in values.timezones.iter_mut().flatten() {
            if Arc::get_mut(timezone).is_none() {
                return Err(retirement_error());
            }
        }
        // All controlled payload/observable anchors above can synchronously
        // retire. This does not claim private container/RSS or Job zero.
        values.drop_in_payment_order();
        Ok(())
    }
}
impl Drop for ValueRegistry {
    fn drop(&mut self) {
        // Before binding publication, Construction destroys every temporary
        // provider/name/schema holder first; no producer or native scan exists.
        // After publication the one canonical RetainedValueOwner outlives all
        // Query source/runtime/provider consumers, including error/unwind.
        // No second callback, poison API, source or background reaper is used.
        let retired = self.retire().is_ok();
        let Some(mut state) = self.state.take() else {
            return;
        };
        if retired {
            state
                .values
                .get_mut()
                .unwrap_or_else(|p| p.into_inner())
                .drop_in_payment_order();
        } else {
            // A final alias/control invariant refused. Conservatively retain
            // ALL original value/P/W/construction state. This bounded state
            // contains no source, native handle, Session, Job or runtime. The
            // actual Job account remains nonzero and its existing fence faults
            // and reaps the Worker; unsafe reusable credit is never returned.
            // Taking the entire state prevents default field Drop from
            // refunding even a zero-schema/zero-execution construction lease.
            std::mem::forget(state);
        }
    }
}
#[derive(Debug)]
struct RetirementFailure;
fn retirement_error() -> RetirementFailure {
    RetirementFailure
}
struct ErrorValue(Arc<LeafError>);
impl fmt::Display for ErrorValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.0.as_ref(), f)
    }
}
impl fmt::Debug for ErrorValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0.as_ref(), f)
    }
}
impl std::error::Error for ErrorValue {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::datatypes::{DataType, Field, Schema, TimeUnit};
    use datafusion::execution::TaskContext;

    fn registry(task: &TaskContext) -> Arc<ValueRegistry> {
        ValueRegistry::new(QueryPlanningOwner::admit(task, 1024 * 1024).unwrap()).unwrap()
    }

    #[test]
    fn field_and_schema_aliases_refuse_retirement_without_returning_payment() {
        let task = TaskContext::default();
        let values = registry(&task);
        let credit = values.reserve_planning(4096).unwrap();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "quoted\"列",
            DataType::Utf8,
            true,
        )]));
        let field = Arc::clone(&schema.fields()[0]);
        let weak_field = Arc::downgrade(&field);
        values
            .keep_schema(Arc::clone(&schema), credit, true)
            .unwrap();
        let payment = task.memory_pool().reserved();
        assert!(values.retire().is_err(), "live Schema alias must refuse");
        assert_eq!(task.memory_pool().reserved(), payment);
        drop(schema);
        assert!(values.retire().is_err(), "live Field payload must refuse");
        assert_eq!(task.memory_pool().reserved(), payment);
        drop(field);
        assert!(
            values.retire().is_err(),
            "weak Field control must also refuse"
        );
        assert_eq!(task.memory_pool().reserved(), payment);
        drop(weak_field);
        values.retire().unwrap();
        values.retire().unwrap();
        assert!(
            values.reserve_planning(1).is_err(),
            "publication stays closed"
        );
        assert_eq!(
            task.memory_pool().reserved(),
            payment,
            "registry still owns original P"
        );
        drop(values);
        assert_eq!(
            task.memory_pool().reserved(),
            0,
            "this fixture's P reservation retired"
        );
    }

    #[test]
    fn partial_construction_destroys_all_temporary_field_aliases_before_p() {
        struct Partial {
            temporary_schema: SchemaRef,
            values: Arc<ValueRegistry>,
        }
        let task = TaskContext::default();
        let values = registry(&task);
        let credit = values.reserve_planning(4096).unwrap();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "paid-name",
            DataType::Int64,
            true,
        )]));
        values
            .keep_schema(Arc::clone(&schema), credit, true)
            .unwrap();
        let partial = Partial {
            temporary_schema: schema,
            values,
        };
        assert_eq!(partial.temporary_schema.field(0).name(), "paid-name");
        assert!(partial.values.reserve_planning(2 * 1024 * 1024).is_err());
        // Models refusal before any binding/producer/value owner was published.
        // Field order drops the temporary alias first; ValueRegistry then
        // destroys Schema/Field anchors before its original P controls.
        drop(partial);
        assert_eq!(task.memory_pool().reserved(), 0);
    }

    #[test]
    fn timezone_datatype_and_weak_aliases_keep_original_p_after_fields_drop() {
        let task = TaskContext::default();
        let values = registry(&task);
        let credit = values.reserve_planning(4096).unwrap();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "time",
            DataType::Timestamp(TimeUnit::Microsecond, Some(Arc::<str>::from("UTC"))),
            true,
        )]));
        let escaped = schema.field(0).data_type().clone();
        let DataType::Timestamp(_, Some(timezone)) = &escaped else {
            unreachable!()
        };
        let weak = Arc::downgrade(timezone);
        values.keep_schema(schema, credit, true).unwrap();
        let payment = task.memory_pool().reserved();
        assert!(
            values.retire().is_err(),
            "independent timezone datatype still owns its payload"
        );
        assert_eq!(task.memory_pool().reserved(), payment);
        drop(escaped);
        assert!(
            values.retire().is_err(),
            "weak timezone control also stays paid"
        );
        assert_eq!(task.memory_pool().reserved(), payment);
        drop(weak);
        values.retire().unwrap();
        drop(values);
        assert_eq!(task.memory_pool().reserved(), 0);
    }
}
