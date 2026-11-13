//! Owning actual-original financial fixture, no Source/Ready/native workflow
//! authority. Only enabled for the explicit combined Host/Worker dev test.
use super::*;
use crate::hdfs_account::{HdfsAggregate, Live, Permit, RootAccount};
use prisena_format_plugin_host::{NativeSameProcessFinancialHostRoot, WorkerConnection};
use std::time::{Duration, Instant};
#[doc(hidden)]
pub struct NativeRawJobsFinancialOriginal {
    host: Option<NativeSameProcessFinancialHostRoot>,
    original: Option<OperationAccount>,
    root: Option<RootAccount>,
    controller: Option<Permit>,
    prepared_header: Option<prisena_format_plugin_host::PreparedKnownStructuralMetadata>,
    sealed: bool,
    expected: Live,
    retired: bool,
}
impl NativeRawJobsFinancialOriginal {
    /// Reserve the exact epoch structure independently of the fixture's
    /// immutable-header original, before constructing the actual raw channel.
    pub fn prepare(connection: WorkerConnection) -> Result<Self, E> {
        let aggregate = HdfsAggregate::global();
        let root = aggregate.begin_root().map_err(|_| E::CapacityExceeded)?;
        let original = aggregate
            .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(15))
            .map_err(|_| E::CapacityExceeded)?;
        let work = Layout::new::<Self>()
            .size()
            .checked_mul(2)
            .ok_or(E::CapacityExceeded)?;
        let controller = original
            .reserve_owned(work)
            .map_err(|_| E::CapacityExceeded)?;
        let expected = original.snapshot().live;
        let mut fixture = Self {
            host: None,
            original: Some(original),
            root: Some(root),
            controller: Some(controller),
            prepared_header: None,
            sealed: false,
            expected,
            retired: false,
        };
        fixture.host = Some(NativeSameProcessFinancialHostRoot::new(connection)?);
        let actual = fixture.connection();
        // Genuine aggregate persistent actual Host body/source owner, neither
        // the new Job original nor a Worker scope buys these persistent heaps.
        drop(crate::host::HostConnectionControlPayer::prepare_connection(
            &actual,
        )?);
        let seed=actual.with_native_runtime_for_financial_fixture(|handle|unsafe{crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::prepare_connection_seed(handle)})?;
        let pair = crate::host::connection_control_worker::prepare_financial_raw_channel()?;
        unsafe { actual.prepare_native_raw_jobs_financial_fixture(pair, seed) }?;
        drop(actual);
        Ok(fixture)
    }
    /// Add only a genuine financial immutable header/stage ticket, validated
    /// from the caller-owned read-only unlinked File by the existing exact
    /// known-structural preparer. Never accept caller SHA/amount or make Source.
    pub fn sponsor_immutable_stage(
        &mut self,
        descriptor: std::fs::File,
        requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
    ) -> Result<(), E> {
        if self.sealed || self.prepared_header.is_some() {
            return Err(E::Conflict);
        }
        let actual = self.connection();
        let original = self.original.as_ref().ok_or(E::FailedPrecondition)?;
        original.checkpoint().map_err(|_| E::FailedPrecondition)?;
        let control = original
            .reserve_owned(Layout::new::<OperationAccount>().size())
            .map_err(|_| E::CapacityExceeded)?;
        let payer = crate::host::HostConnectionControlPayer::from_authenticated_identity(
            actual.native_connection_control_identity()?,
        );
        let prepared = payer.prepare_known_structural_metadata_for_financial_test(
            &actual,
            original.clone(),
            control,
            descriptor,
            requirements,
        )?;
        prepared.sponsor_raw_stage_for_financial_fixture(&actual)?;
        self.prepared_header = Some(prepared);
        Ok(())
    }
    /// End this fixture's original admission window. The issued Stage loan
    /// stays live through physical retirement. The channel opener and reader
    /// use the independently prepaid epoch structure.
    pub fn seal_constructor_window(&mut self) -> Result<(), E> {
        if self.prepared_header.is_none() {
            return Err(E::FailedPrecondition);
        }
        self.original
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .close_admission();
        self.sealed = true;
        Ok(())
    }
    pub fn start(&self) -> Result<(), E> {
        if !self.sealed {
            return Err(E::FailedPrecondition);
        }
        self.host
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .start_raw_jobs()
    }

    pub fn connection(&self) -> Arc<WorkerConnection> {
        self.host.as_ref().expect("financial Host root").alias()
    }
    pub fn original_live(&self) -> Live {
        self.original
            .as_ref()
            .expect("same original")
            .snapshot()
            .live
    }
    pub fn try_retire(&mut self) -> Result<bool, E> {
        if self.retired {
            return Ok(true);
        }
        if !self.sealed {
            return Err(E::FailedPrecondition);
        }
        match self
            .host
            .as_mut()
            .ok_or(E::FailedPrecondition)?
            .try_retire_after_join()
        {
            Ok(()) => {}
            Err(E::Conflict) => return Ok(false),
            Err(error) => return Err(error),
        }
        drop(self.prepared_header.take()); // afterstage/controller/Hostactualphysicalretirement
        if self.original_live() != self.expected {
            return Err(E::ProtocolFailure);
        }
        self.retired = true;
        Ok(true)
    }
    /// Consume only after real physical Host root retirement and same bank
    /// zero beyond the still-owned source controller. Busy returns SAME owner.
    #[expect(
        clippy::result_large_err,
        reason = "Busy physical retirement returns the same original bank and controller intact; the refusal must not allocate a replacement owner."
    )]
    pub fn finish(mut self) -> Result<(), (E, Self)> {
        if !self.retired {
            return Err((E::Conflict, self));
        }
        drop(self.host.take());
        drop(self.controller.take());
        drop(self.original.take());
        drop(self.root.take());
        Ok(())
    }
}
impl Drop for NativeRawJobsFinancialOriginal {
    fn drop(&mut self) {
        if self.retired && self.host.is_none() {
            return;
        }
        if let Some(original) = &self.original {
            original.poison_native_job_event();
            original.close_admission();
        }
        // No helper Drop/poll/reconstructed receipt silently turns unknown
        // graph or a still-live thread/HTTP/late alias into physical retirement.
        std::mem::forget(self.prepared_header.take());
        std::mem::forget(self.host.take());
        std::mem::forget(self.controller.take());
        std::mem::forget(self.original.take());
        std::mem::forget(self.root.take());
    }
}
