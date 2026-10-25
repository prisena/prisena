//! Genuine reconciled scans only evaluate paid in-memory metadata. A fallback
//! cannot quietly reopen logs or select a stock Parquet reader. Every returned
//! denied handler retains its original planning payment independently. The
//! sealed metadata producer/plan retains the evaluator and its output payment
//! until its actual cleanup; this is not a general escaping-engine interface.
use super::{FixtureError, constructor_candidate_refusal, constructor_sum};
use delta_kernel::{
    DeltaResult, DeltaResultIterator, DeltaResultIteratorStatic, Engine, EngineData,
    EvaluationHandler, FileDataReadResultIterator, FileMeta, FileSize, FilteredEngineData,
    JsonHandler, ParquetFooter, ParquetHandler, PredicateRef, StorageHandler,
    engine::arrow_expression::ArrowEvaluationHandler, schema::SchemaRef,
};
use deltalake_core::delta_datafusion::native_layout;
use prisena_plugin_sdk::{
    query_funding::{PlanningLease, QueryPlanningOwner},
    table_source_test_support::Bytes,
};
use std::{ops::Range, sync::Arc};
use url::Url;

struct Payment {
    _planning: QueryPlanningOwner,
    _lease: PlanningLease,
}
impl std::fmt::Debug for Payment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalDeltaEvaluatorPayment")
    }
}
#[derive(Debug)]
pub(super) struct EvaluationOnly {
    evaluation: Arc<ArrowEvaluationHandler>,
    denied: Arc<Denied>,
    _payment: Arc<Payment>,
}
impl EvaluationOnly {
    pub(super) fn controls() -> Result<usize, FixtureError> {
        constructor_sum([
            native_layout::arc_bytes::<Self>().map_err(constructor_candidate_refusal)?,
            native_layout::arc_bytes::<Payment>().map_err(constructor_candidate_refusal)?,
            native_layout::arc_bytes::<ArrowEvaluationHandler>()
                .map_err(constructor_candidate_refusal)?,
            native_layout::arc_bytes::<Denied>().map_err(constructor_candidate_refusal)?,
        ])
    }
    pub(super) fn new(planning: &QueryPlanningOwner) -> Result<Arc<Self>, FixtureError> {
        let lease = planning
            .reserve(Self::controls()?)
            .map_err(FixtureError::Funding)?;
        let payment = Arc::new(Payment {
            _planning: planning.clone(),
            _lease: lease,
        });
        Ok(Arc::new(Self {
            evaluation: Arc::new(ArrowEvaluationHandler {}),
            denied: Arc::new(Denied {
                _payment: payment.clone(),
            }),
            _payment: payment,
        }))
    }
}
#[derive(Debug)]
struct Denied {
    _payment: Arc<Payment>,
}
fn refused<T>() -> DeltaResult<T> {
    Err(delta_kernel::Error::generic(
        "Reconciled checked scan forbids metadata I/O fallback",
    ))
}
impl Engine for EvaluationOnly {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        self.evaluation.clone()
    }
    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        self.denied.clone()
    }
    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        self.denied.clone()
    }
    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        self.denied.clone()
    }
}
impl StorageHandler for Denied {
    fn list_from(&self, _: &Url) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<FileMeta>>>> {
        refused()
    }
    fn read_files(
        &self,
        _: Vec<(Url, Option<Range<u64>>)>,
    ) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<Bytes>>>> {
        refused()
    }
    fn copy_atomic(&self, _: &Url, _: &Url) -> DeltaResult<()> {
        refused()
    }
    fn put(&self, _: &Url, _: Bytes, _: bool) -> DeltaResult<()> {
        refused()
    }
    fn head(&self, _: &Url) -> DeltaResult<FileMeta> {
        refused()
    }
    fn delete(&self, _: &Url) -> DeltaResult<()> {
        refused()
    }
}
impl JsonHandler for Denied {
    fn parse_json(&self, _: Box<dyn EngineData>, _: SchemaRef) -> DeltaResult<Box<dyn EngineData>> {
        refused()
    }
    fn read_json_files(
        &self,
        _: &[FileMeta],
        _: SchemaRef,
        _: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        refused()
    }
    fn write_json_file(
        &self,
        _: &Url,
        _: DeltaResultIterator<'_, FilteredEngineData>,
        _: bool,
    ) -> DeltaResult<FileSize> {
        refused()
    }
}
impl ParquetHandler for Denied {
    fn read_parquet_files(
        &self,
        _: &[FileMeta],
        _: SchemaRef,
        _: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        refused()
    }
    fn write_parquet_file(
        &self,
        _: Url,
        _: DeltaResultIteratorStatic<Box<dyn EngineData>>,
    ) -> DeltaResult<()> {
        refused()
    }
    fn read_parquet_footer(&self, _: &FileMeta) -> DeltaResult<ParquetFooter> {
        refused()
    }
}
