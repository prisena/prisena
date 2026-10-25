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
            .schema_only(&mut Control::planning(self.execution.clone()))?;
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
        let batches = self.prepared.inner.reader_with_schema(
            self.schema,
            &selected[..n],
            batch_rows,
            Control::working(self.prepared.execution.clone()),
        )?;
        Ok(ClosedFile {
            descriptor,
            schema,
            batches: SchemaBatches { inner: batches },
            owner,
        })
    }
}
type Inner = SchemaRangeBatches<HeldMember, Control, Permit, QuerySource, Permit>;
pub struct SchemaBatches {
    inner: Inner,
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
