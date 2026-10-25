//! A projected expected schema keeps its own original P and the exact source
//! BootstrapPayment. This closed-consumer owner is distinct from a naked
//! SchemaRef and never retroactively funds a DataSourceBuilder allocation.
use std::alloc::Layout;
use std::fmt;
use std::sync::Arc;

use arrow_schema::{ArrowError, Field, Schema, SchemaRef};
use prisena_plugin_sdk::query_funding::PlanningLease;

use super::bootstrap::{BootstrapPayment, BootstrapSchemaOwner};
use super::ranges::{QuerySource, RangeError};
use crate::official_quote::layout_math as m;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Required {
    Arithmetic,
    Projection,
    MetadataHistory,
}
impl From<m::Overflow> for Required {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectionQuote {
    total: usize,
}
impl ProjectionQuote {
    pub fn total(&self) -> usize {
        self.total
    }
}

/// Pure prior quote. Official schema_to_arrow_schema creates an empty root
/// metadata map; a different/history-carrying root map has no allowance here.
/// Source Fields are immutable aliases paid by BootstrapPayment, not new Field
/// objects. A zero-column public batch carries no buffer receipt. Its actual native
/// use additionally requires QuerySchemas to register this owner in the paid
/// result escrow; constructing this projection alone grants no read authority.
pub fn quote_borrowed(
    schema: &Schema,
    indices: Option<&[usize]>,
) -> Result<ProjectionQuote, Required> {
    if schema.metadata().capacity() != 0 {
        return Err(Required::MetadataHistory);
    }
    let n = indices.map_or(schema.fields().len(), <[usize]>::len);
    if n > 16 || indices.is_some_and(|p| p.iter().any(|&i| i >= schema.fields().len())) {
        return Err(Required::Projection);
    }
    let mut total = m::sum(&[
        m::arc(Layout::new::<ProjectedExpected>())?,
        m::arc(Layout::new::<ProjectedSchemaOwner>())?,
        m::arc(Layout::new::<ProjectionFailure>())?,
    ])?;
    if indices.is_some() {
        total = m::add(
            total,
            m::sum(&[
                m::arc(Layout::new::<Schema>())?,
                m::vector(n, Layout::new::<Arc<Field>>())?,
                m::arc(Layout::array::<Arc<Field>>(n).map_err(|_| Required::Arithmetic)?)?,
            ])?,
        )?;
    }
    Ok(ProjectionQuote { total })
}

/// Schema and all internal Field aliases die before their original debit.
/// The concrete native reader and each output/error receipt retain this owner.
/// Borrowing schema() alone does not make arbitrary external naked clones paid.
/// Result-safe concrete payload: immutable Arrow schema, the original base
/// schema/P payload, and its actual projection debit only. No active source,
/// Job, Task, provider, physical plan or runtime is retained by this owner.
pub struct ProjectedSchemaOwner {
    schema: SchemaRef,
    _base: Arc<BootstrapSchemaOwner>,
    // Same-root actual SourceBuilder schema storage has its own prior debit.
    _scan: Option<Arc<super::query_execution::ScanPayment>>,
    _payment: PlanningLease,
}
impl ProjectedSchemaOwner {
    pub fn schema(&self) -> &SchemaRef {
        &self.schema
    }
}
pub struct ProjectedExpected {
    owner: Arc<ProjectedSchemaOwner>,
    bootstrap: Arc<BootstrapPayment>,
}
impl ProjectedExpected {
    pub fn new(
        bootstrap: Arc<BootstrapPayment>,
        indices: Option<&[usize]>,
    ) -> Result<Arc<Self>, ProjectionError> {
        let quote = quote_borrowed(bootstrap.expected_schema(), indices)
            .map_err(ProjectionError::Before)?;
        let payment = bootstrap
            .query_source()
            .planning()
            .reserve(quote.total)
            .map_err(|e| ProjectionError::Source(e.into()))?;
        let schema = match indices {
            None => bootstrap.expected_schema().clone(),
            Some(indices) => match bootstrap.expected_schema().project(indices) {
                Ok(schema) => Arc::new(schema),
                Err(cause) => {
                    return Err(ProjectionError::Official(Arc::new(ProjectionFailure {
                        cause,
                        _bootstrap: bootstrap,
                        _payment: payment,
                    })));
                }
            },
        };
        let owner = Arc::new(ProjectedSchemaOwner {
            schema,
            _base: bootstrap.schema_owner().clone(),
            _scan: None,
            _payment: payment,
        });
        Ok(Arc::new(Self { owner, bootstrap }))
    }
    /// Closed official SourceBuilder handoff. Its schema/Fields constructors
    /// have already been paid by this exact scan's source-only payment. The
    /// native wrapper rejects metadata/history and checks every field is an
    /// original bootstrap alias before adopting that ACTUAL Schema Arc.
    pub(super) fn actual_scan(
        bootstrap: Arc<BootstrapPayment>,
        schema: SchemaRef,
        scan: Arc<super::query_execution::ScanPayment>,
    ) -> Result<Arc<Self>, ProjectionError> {
        let base = bootstrap.expected_schema();
        if schema.metadata().capacity() != 0
            || schema.fields().len() > 16
            || schema.fields().iter().any(|field| {
                !base
                    .fields()
                    .iter()
                    .any(|original| Arc::ptr_eq(original, field))
            })
        {
            return Err(ProjectionError::Before(Required::Projection));
        }
        // Only native owner/error shells here. Raw SourceBuilder storage is
        // not paid retroactively: scan was obtained before its constructors.
        let quote = quote_borrowed(base, None).map_err(ProjectionError::Before)?;
        let payment = bootstrap
            .query_source()
            .planning()
            .reserve(quote.total)
            .map_err(|e| ProjectionError::Source(e.into()))?;
        let owner = Arc::new(ProjectedSchemaOwner {
            schema,
            _base: bootstrap.schema_owner().clone(),
            _scan: Some(scan),
            _payment: payment,
        });
        Ok(Arc::new(Self { owner, bootstrap }))
    }
    pub fn schema(&self) -> &SchemaRef {
        self.owner.schema()
    }
    pub fn result_owner(&self) -> &Arc<ProjectedSchemaOwner> {
        &self.owner
    }
    pub(super) fn matches(&self, source: &QuerySource) -> bool {
        self.bootstrap.matches(source)
    }
}
impl fmt::Debug for ProjectedExpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalProjectedExpectedSchema")
    }
}
pub struct ProjectionFailure {
    cause: ArrowError,
    _bootstrap: Arc<BootstrapPayment>,
    _payment: PlanningLease,
}
impl fmt::Debug for ProjectionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for ProjectionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for ProjectionFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
#[derive(Debug)]
pub enum ProjectionError {
    Before(Required),
    Source(RangeError),
    Official(Arc<ProjectionFailure>),
}
impl fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(_) => f.write_str("Original paid expected-schema projection required"),
            Self::Source(e) => e.fmt(f),
            Self::Official(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for ProjectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Before(_) => None,
            Self::Source(e) => Some(e),
            Self::Official(e) => Some(e.as_ref()),
        }
    }
}
