//! Concrete original-P schema / original-W checked row adapter.
//!
//! The consumer keeps the entire closed file until private file/transform
//! schema aliases are dead and publishes only its same-root paid expected
//! schema. This is not a factory, automatic naked-Arc owner, or whole P/W quote.
use std::any::Any;
use std::sync::Arc;

use arrow_schema::SchemaRef;
use datafusion::parquet::schema::types::SchemaDescriptor;
use prisena_parquet_admission::physical::{PhysicalError, PhysicalSchema, SchemaRangeBatches};

use super::ranges::{
    Batch, BatchLease, Control, HeldMember, InnerPrepared, Permit, Prepared, QuerySource,
    RangeError,
};

pub struct PreparedSchema {
    prepared: Prepared,
    schema: PhysicalSchema<Permit, InnerPrepared>,
}
impl Prepared {
    /// Reserve schema/descriptor/control construction on this execution's same
    /// P before creating any Arrow schema, including a no-Row-Group file.
    pub fn with_schema(self) -> Result<PreparedSchema, PhysicalError<RangeError>> {
        let schema = self
            .inner
            .schema_only_flat_owned(&mut Control::planning(self.execution.clone()))?;
        Ok(PreparedSchema {
            prepared: self,
            schema,
        })
    }
}
/// Source-audited closed consumption only. Declaration order drops every raw
/// file schema and decoder before its original schema owner. Never publish
/// these file-schema aliases as output; use the paid same-root expected schema.
/// Each raw batch additionally needs its real RangeBatchLease through all array
/// aliases; only a qualified buffer forwarder may move it into the official
/// pipeline. These fields grant no missing processing/alias/factory authority.
pub struct ClosedFile {
    pub descriptor: Arc<SchemaDescriptor>,
    pub schema: SchemaRef,
    pub batches: SchemaBatches,
    pub owner: Arc<dyn Any + Send + Sync>,
}
impl PreparedSchema {
    /// Read all admitted physical leaves. No empty user projection invents
    /// physical rows, and a zero-Row-Group file still yields zero batches.
    pub fn into_closed_file(
        self,
        batch_rows: usize,
    ) -> Result<ClosedFile, PhysicalError<RangeError>> {
        let n = self.prepared.inner.schema().num_columns();
        let mut selected = [0usize; 512];
        if n > selected.len() {
            return Err(PhysicalError::Limit("closed schema leaves"));
        }
        for (i, value) in selected[..n].iter_mut().enumerate() {
            *value = i;
        }
        let (descriptor, schema, owner) = self.schema.clone().into_shared_parts();
        let batches = self.prepared.inner.reader_with_schema_flat_owned(
            self.schema,
            &selected[..n],
            batch_rows,
            Control::working(self.prepared.execution.clone()),
        )?;
        Ok(ClosedFile {
            descriptor,
            schema,
            batches: SchemaBatches {
                inner: batches,
                execution: self.prepared.execution.clone(),
            },
            owner,
        })
    }
}
type Inner = SchemaRangeBatches<HeldMember, Control, Permit, QuerySource, Permit>;
pub struct SchemaBatches {
    inner: Inner,
    execution: super::ranges::ExecutionSource,
}
impl SchemaBatches {
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
    pub fn stats(&self) -> prisena_parquet_admission::physical::PhysicalReadStats {
        self.inner.stats()
    }
    pub fn io_stats(&self) -> prisena_parquet_admission::physical::RangeIoStats {
        self.inner.io_stats()
    }
}
impl Iterator for SchemaBatches {
    type Item = Result<Batch, PhysicalError<RangeError>>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|value| {
            value.map(|value| {
                let (batch, first_physical_row, lease) = value.into_parts();
                Batch {
                    batch,
                    first_physical_row,
                    lease: BatchLease { _inner: lease },
                }
            })
        })
    }
}

struct FilePayment {
    _execution: super::ranges::ExecutionSource,
    _payment: prisena_plugin_sdk::query_funding::PlanningLease,
}
struct FileFailure {
    cause: PhysicalError<RangeError>,
    _schema: Arc<dyn Any + Send + Sync>,
    _payment: Arc<FilePayment>,
}
impl std::fmt::Debug for FileFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.cause, f)
    }
}
impl std::fmt::Display for FileFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, f)
    }
}
impl std::error::Error for FileFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(super::ranges::physical_cause(&self.cause))
    }
}
fn arc_bytes<T>() -> Result<usize, PhysicalError<RangeError>> {
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .map(|(v, _)| v.pad_to_align().size())
        .map_err(|_| PhysicalError::Limit("native checked iterator control"))
}
struct FileIterator {
    inner: Inner,
    schema: SchemaRef,
    schema_owner: Arc<dyn Any + Send + Sync>,
    control: Control,
    stopped: bool,
    // Original P survives both iterator and the first owning error.
    payment: Arc<FilePayment>,
}
impl Iterator for FileIterator {
    type Item = iceberg::Result<iceberg::arrow::CheckedPhysicalBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped {
            return None;
        }
        let physical = match self.inner.next() {
            Some(value) => value,
            None => {
                self.stopped = true;
                return None;
            }
        };
        let next = physical.and_then(|batch| batch.forward(self.schema.clone(), &mut self.control));
        Some(match next {
            Ok(batch) => {
                let (batch, first_physical_row) = batch.into_parts();
                Ok(iceberg::arrow::CheckedPhysicalBatch {
                    batch,
                    first_physical_row,
                })
            }
            Err(cause) => {
                self.stopped = true;
                // One first failure per iterator, with its shell prepaid before
                // any stream/error constructor. Source causes are moved intact.
                Err(iceberg::Error::from_shared_source(
                    iceberg::ErrorKind::DataInvalid,
                    Arc::new(FileFailure {
                        cause,
                        _schema: self.schema_owner.clone(),
                        _payment: self.payment.clone(),
                    }),
                ))
            }
        })
    }
}
impl ClosedFile {
    /// Hand this exact native source to the official checked pipeline. Box/error
    /// controls are paid on the original P first; every physical output buffer
    /// independently retains the actual helper lease and same-W forwarding
    /// permit. This does not pay official delete/predicate/transform storage or
    /// qualify a production factory. The closed core publishes its own paid
    /// expected schema, never this private file schema.
    pub fn into_core(
        self,
    ) -> Result<iceberg::arrow::CheckedParquetFile, PhysicalError<RangeError>> {
        let failure = arc_bytes::<FileFailure>()?;
        let fixed = iceberg::arrow::CheckedParquetFile::iterator_control_bytes::<FileIterator>()
            .checked_add(arc_bytes::<FilePayment>()?)
            .and_then(|n| n.checked_add(failure))
            .ok_or(PhysicalError::Limit("native checked iterator control"))?;
        let execution = self.batches.execution;
        let payment = execution
            .query_source()
            .planning()
            .reserve(fixed)
            .map_err(RangeError::from)
            .map_err(PhysicalError::Interrupted)?;
        let control = Control::working(execution.clone());
        let payment = Arc::new(FilePayment {
            _execution: execution,
            _payment: payment,
        });
        let iterator = FileIterator {
            inner: self.batches.inner,
            schema: self.schema.clone(),
            schema_owner: self.owner.clone(),
            control,
            stopped: false,
            payment,
        };
        Ok(iceberg::arrow::CheckedParquetFile::from_iterator(
            self.descriptor,
            self.schema,
            self.owner,
            iterator,
        ))
    }
}
