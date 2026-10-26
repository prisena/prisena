//! One actual metadata LiveRead's nominal P and held-member scope. No W/rows.
use crate::{
    row_runtime::{
        BoundMember,
        ranges::{QuerySource, RangeError},
    },
    snapshot_capture::RetainedSnapshot,
};
use bytes::Bytes;
use datafusion::execution::TaskContext;
use prisena_format_worker_runtime::{AdapterJob, JobExecutionContext};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, RangeLimits, RangePreparedParquet,
    RangePurpose,
};
use prisena_plugin_sdk::{
    adapter::LocalLiveReadContext,
    local_table::{
        TABLE_READ_QUANTUM,
        query_reads::{QueryReadLimits, QueryReadSnapshot, QueryTableReads, TableReadClass},
    },
    query_funding::{PlanningLease, QueryPlanningOwner},
    session_store::CoveredSession,
};
use std::{
    ops::Range,
    sync::{Arc, Weak},
};

/// Private fields prevent substituting a resource-equal P/Task/source. Only the
/// actual callback can call bind; consuming open checks the exact Task again.
pub(super) struct Funding<'a> {
    session: Arc<CoveredSession<RetainedSnapshot>>,
    planning: QueryPlanningOwner,
    task: Weak<TaskContext>,
    current: &'a AdapterJob,
    context: &'a JobExecutionContext,
}
fn add(a: usize, b: usize) -> Result<usize, RangeError> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(RangeError::Refused("Footer source quote overflow"))
}
impl<'a> Funding<'a> {
    pub(super) fn control_bytes(session: &RetainedSnapshot) -> Result<usize, RangeError> {
        add(
            add(
                QuerySource::control_bytes()?,
                QueryTableReads::control_bytes()?,
            )?,
            QueryTableReads::required_verification_attempt_bytes(session.source())?
                .checked_mul(2)
                .ok_or(RangeError::Refused("Footer verification quote overflow"))?,
        )
    }
    pub(super) fn bind(
        session: Arc<CoveredSession<RetainedSnapshot>>,
        actual: &LocalLiveReadContext<'_>,
        current: &'a AdapterJob,
        context: &'a JobExecutionContext,
        total: usize,
    ) -> Result<Self, RangeError> {
        actual
            .with_current_default_state(|_| ())
            .map_err(|_| RangeError::Refused("Actual local callback required"))?;
        let account = current
            .local_execution
            .as_ref()
            .ok_or(RangeError::Refused("Actual local Job account required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) || session.row_members().is_none()
        {
            return Err(RangeError::Refused(
                "Current local held member account required",
            ));
        }
        let planning = QueryPlanningOwner::admit(actual.task_context, total)
            .map_err(RangeError::Checkpoint)?;
        Ok(Self {
            session,
            planning,
            task: Arc::downgrade(actual.task_context),
            current,
            context,
        })
    }
    pub(super) fn reserve(&self, bytes: usize) -> Result<PlanningLease, RangeError> {
        if self.context.is_cancelled() {
            return Err(RangeError::Cancelled);
        }
        if self.task.strong_count() == 0 {
            return Err(RangeError::Refused("Retired actual footer Task"));
        }
        self.planning.reserve(bytes).map_err(Into::into)
    }
    /// Selectors/role/extent/current revision have already passed without I/O.
    /// Never accept an arbitrary member ID or a separately admitted P here.
    pub(super) fn open(
        self,
        actual: &LocalLiveReadContext<'_>,
        member: BoundMember,
    ) -> Result<Scope, RangeError> {
        if !std::ptr::eq(self.task.as_ptr(), actual.task_context.as_ref()) {
            return Err(RangeError::Refused("Different actual footer Task"));
        }
        let own = self
            .session
            .row_members()
            .and_then(|all| {
                all.iter().find(|v| {
                    v.occurrence == member.occurrence
                        && v.entry == member.entry
                        && v.role == member.role
                })
            })
            .ok_or(RangeError::Refused("Unknown held footer occurrence"))?;
        if own.member != member.member
            || own.length != member.length
            || self
                .session
                .source()
                .member_size(own.member)
                .map_err(|_| RangeError::Refused("Foreign held footer member"))?
                != own.length
        {
            return Err(RangeError::Refused("Foreign held footer extent"));
        }
        let metadata =
            prisena_parquet_admission::FooterLimits::default().max_input_bytes as u64 + 12;
        let session = self.session.clone();
        let source = QuerySource::new(
            self.session,
            actual,
            actual.task_context,
            self.current,
            self.context.clone(),
            self.planning,
            QueryReadLimits {
                metadata_bytes: metadata,
                data_bytes: 0,
                total_bytes: metadata,
            },
        )?;
        Ok(Scope {
            source,
            session,
            task: self.task,
            job: self.context.clone(),
            member,
        })
    }
}
/// No public issuer/P getter. Every helper/model reserve stays on this one
/// actual callback's original P; pure final bytes use the separate receiver.
pub(super) struct Scope {
    source: QuerySource,
    session: Arc<CoveredSession<RetainedSnapshot>>,
    task: Weak<TaskContext>,
    job: JobExecutionContext,
    member: BoundMember,
}
impl Scope {
    fn checkpoint(&self) -> Result<(), RangeError> {
        if self.job.is_cancelled() {
            self.source.request_close();
            return Err(RangeError::Cancelled);
        }
        if self.task.strong_count() == 0 {
            return Err(RangeError::Refused("Retired actual footer Task"));
        }
        if let Some(cause) = self.source.reads().first_failure() {
            return Err(RangeError::Source(cause));
        }
        Ok(())
    }
    pub(super) fn reserve_model(&self, bytes: usize) -> Result<PlanningLease, RangeError> {
        self.checkpoint()?;
        self.source.planning().reserve(bytes).map_err(Into::into)
    }
    pub(super) fn prepare(&self) -> Result<Prepared, PhysicalError<RangeError>> {
        self.checkpoint().map_err(PhysicalError::Interrupted)?;
        physical::prepare_ranges(
            Member {
                source: self.source.clone(),
                session: self.session.clone(),
                task: self.task.clone(),
                job: self.job.clone(),
                member: self.member,
            },
            self.source.clone(),
            RangeLimits::bounded_columns(),
            &mut Control {
                source: self.source.clone(),
                task: self.task.clone(),
                job: self.job.clone(),
            },
        )
    }
    pub(super) fn snapshot(&self) -> QueryReadSnapshot {
        self.source.snapshot()
    }
    pub(super) fn request_close(&self) {
        self.source.request_close();
    }
    pub(super) async fn finish(&self) -> Result<QueryReadSnapshot, RangeError> {
        self.source.finish().await
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        self.source.request_close();
    }
}
struct Control {
    source: QuerySource,
    task: Weak<TaskContext>,
    job: JobExecutionContext,
}
impl PhysicalControl for Control {
    type Error = RangeError;
    type Permit = PlanningLease;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        if self.job.is_cancelled() {
            self.source.request_close();
            return Err(RangeError::Cancelled);
        }
        if self.task.strong_count() == 0 {
            return Err(RangeError::Refused("Retired actual footer Task"));
        }
        if let Some(cause) = self.source.reads().first_failure() {
            return Err(RangeError::Source(cause));
        }
        Ok(())
    }
    fn reserve(&mut self, n: u64) -> Result<PlanningLease, RangeError> {
        self.checkpoint()?;
        self.source
            .planning()
            .reserve(
                usize::try_from(n).map_err(|_| RangeError::Refused("Footer request overflow"))?,
            )
            .map_err(Into::into)
    }
}
pub(super) struct Member {
    source: QuerySource,
    session: Arc<CoveredSession<RetainedSnapshot>>,
    task: Weak<TaskContext>,
    job: JobExecutionContext,
    member: BoundMember,
}
impl ExactRangeSource for Member {
    type Error = RangeError;
    fn length(&self) -> u64 {
        self.member.length
    }
    fn read_exact<C: PhysicalControl<Error = RangeError>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes, RangeError>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        if purpose != RangePurpose::FramingAndFooter {
            return Err(RangeError::Refused(
                "Footer scope forbids ColumnChunk reads",
            ));
        }
        let n = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= TABLE_READ_QUANTUM)
            .ok_or(RangeError::Refused("Invalid footer range"))?;
        if range.end > self.member.length || self.task.strong_count() == 0 {
            return Err(RangeError::Refused("Footer member extent or Task expired"));
        }
        let scratch = usize::try_from(scratch_bytes)
            .map_err(|_| RangeError::Refused("Footer scratch overflow"))?;
        if scratch < QueryTableReads::read_storage_bytes(n)? {
            return Err(RangeError::Refused(
                "Footer scratch omits original SDK owner",
            ));
        }
        let bytes = self.source.reads().planning().read_member(
            self.source_session(),
            self.member.member,
            range,
            TableReadClass::Metadata,
            scratch,
            &self.job,
        )?;
        control.checkpoint()?;
        Ok(bytes)
    }
}
impl Member {
    fn source_session(&self) -> &prisena_plugin_sdk::local_table::FrozenTableInput {
        self.session.source()
    }
}
pub(super) type Prepared = RangePreparedParquet<Member, PlanningLease, QuerySource>;
