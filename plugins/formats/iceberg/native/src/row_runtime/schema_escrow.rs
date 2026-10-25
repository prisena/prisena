//! Prepaid current-Query result schema escrow. Private payloads contain only
//! immutable schema/P owners, original P subdivisions and their registry.
//! No active source, Job, Task, provider, plan or runtime is retained here.
use std::alloc::Layout;
use std::sync::{Arc, Mutex};

use super::expected_schema::{ProjectedExpected, ProjectedSchemaOwner};
use super::ranges::RangeError;
use crate::official_quote::layout_math as m;
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};

struct Entry {
    _owner: Arc<ProjectedSchemaOwner>,
    next: Option<Box<Entry>>,
    _payment: PlanningLease,
}
/// Construct/register only from the one private current-Query binding. This
/// is an immutable result-payment owner, not a replacement source/account or
/// permission to claim a naked SchemaRef owns its payment automatically.
pub struct SchemaEscrow {
    head: Mutex<Option<Box<Entry>>>,
    planning: QueryPlanningOwner,
    _payment: PlanningLease,
}
impl prisena_plugin_sdk::adapter::QueryResultOwner for SchemaEscrow {}

impl SchemaEscrow {
    /// Exact typed Arc plus the selected std1.98.1 Darwin pthread OnceBox
    /// bootstrap: its pal::Mutex is one 64-byte native allocation. This source
    /// family is separately qualified; it is not a general allocator margin.
    pub fn control_bytes() -> Result<usize, RangeError> {
        if !cfg!(all(
            target_os = "macos",
            target_arch = "aarch64",
            target_pointer_width = "64"
        )) {
            return Err(RangeError::Refused(
                "Result escrow requires the checked Darwin Mutex source cohort",
            ));
        }
        m::arc(Layout::new::<Self>())
            .and_then(|n| m::add(n, 64))
            .map_err(|_| RangeError::Refused("Result escrow layout overflow"))
    }
    pub(super) fn new(planning: QueryPlanningOwner) -> Result<Arc<Self>, RangeError> {
        let payment = planning.reserve(Self::control_bytes()?)?;
        let owner = Arc::new(Self {
            head: Mutex::new(None),
            planning,
            _payment: payment,
        });
        // Initialize this one already-paid native mutex before publication.
        // No first schema/row pays a hidden bootstrap or allocator correction.
        drop(
            owner
                .head
                .lock()
                .map_err(|_| RangeError::Refused("Result escrow lock poisoned"))?,
        );
        Ok(owner)
    }
    /// Called only by that same closed Query binding after its source/expected
    /// ownership check. Each link pays its ACTUAL Box before allocation; no
    /// input-derived scan count, unbounded Vec, fixed allowance or cache reuse.
    pub(super) fn retain(&self, expected: &ProjectedExpected) -> Result<(), RangeError> {
        let payment = self.planning.reserve(Layout::new::<Entry>().size())?;
        let mut head = self
            .head
            .lock()
            .map_err(|_| RangeError::Refused("Result escrow lock poisoned"))?;
        *head = Some(Box::new(Entry {
            _owner: expected.result_owner().clone(),
            next: head.take(),
            _payment: payment,
        }));
        Ok(())
    }
}
impl Drop for SchemaEscrow {
    fn drop(&mut self) {
        // Iterative unlink: even a long bounded Query does not recursively Drop
        // a source-controlled chain. Payload fields drop before each link fee.
        let head = self
            .head
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(mut entry) = head.take() {
            *head = entry.next.take();
        }
    }
}

/// Move/clone-only proof that THIS exact expected schema's P owner was placed
/// in the current Query result escrow. No public constructor or generic owner
/// can substitute for the real prior insertion; cloning these Arcs allocates
/// nothing and does not issue another payment or source/read permission.
#[derive(Clone)]
pub struct RegisteredExpected {
    expected: Arc<ProjectedExpected>,
    _escrow: Arc<SchemaEscrow>,
}
impl RegisteredExpected {
    pub fn schema(&self) -> &arrow_schema::SchemaRef {
        self.expected.schema()
    }
    pub(super) fn result_owner(&self) -> &Arc<ProjectedSchemaOwner> {
        self.expected.result_owner()
    }
    pub(super) fn matches(&self, source: &super::ranges::QuerySource) -> bool {
        self.expected.matches(source)
    }
}

/// One private current-Query pairing of the active source and the result-only
/// schema escrow. The result token is escrow() alone; this wrapper MUST NOT
/// cross source retirement. It is not an inspection Session or an executor.
pub struct QuerySchemas {
    source: super::ranges::QuerySource,
    escrow: Arc<SchemaEscrow>,
}
impl QuerySchemas {
    pub fn new(source: &super::ranges::QuerySource) -> Result<Self, RangeError> {
        Ok(Self {
            source: source.clone(),
            escrow: SchemaEscrow::new(source.planning())?,
        })
    }
    /// Enforce the same private source pairing before accepting a projected
    /// product. A different provider/account cannot supply a result alias.
    pub fn expected(
        &self,
        provider: &super::bootstrap::PaidProvider,
        projection: Option<&[usize]>,
    ) -> Result<RegisteredExpected, super::expected_schema::ProjectionError> {
        if !provider.payment().matches(&self.source) {
            return Err(super::expected_schema::ProjectionError::Source(
                RangeError::Refused("Different Query schema escrow source"),
            ));
        }
        let expected = provider.expected(projection)?;
        self.escrow
            .retain(&expected)
            .map_err(super::expected_schema::ProjectionError::Source)?;
        Ok(RegisteredExpected {
            expected,
            _escrow: self.escrow.clone(),
        })
    }
    /// Only the native current-Query factory passes the ACTUAL official
    /// SourceBuilder schema and its earlier source-only construction payment.
    pub(super) fn actual_scan(
        &self,
        provider: &super::bootstrap::PaidProvider,
        schema: arrow_schema::SchemaRef,
        payment: Arc<super::query_execution::ScanPayment>,
    ) -> Result<RegisteredExpected, super::expected_schema::ProjectionError> {
        if !provider.payment().matches(&self.source) {
            return Err(super::expected_schema::ProjectionError::Source(
                RangeError::Refused("Different actual scan schema source"),
            ));
        }
        let expected = ProjectedExpected::actual_scan(provider.payment().clone(), schema, payment)?;
        self.escrow
            .retain(&expected)
            .map_err(super::expected_schema::ProjectionError::Source)?;
        Ok(RegisteredExpected {
            expected,
            _escrow: self.escrow.clone(),
        })
    }
    pub fn escrow(&self) -> &Arc<SchemaEscrow> {
        &self.escrow
    }
}
