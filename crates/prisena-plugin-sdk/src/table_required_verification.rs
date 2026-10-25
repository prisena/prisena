//! Current-Job gates and P funding around the one held-input verifier. Each
//! whole bounded listing / held-member witness pair is one dispatched request;
//! traversal/completion checks deliberately do not retract it on expiry.
use super::super::{VerifyPolicy, failure, gate, listing_owned_bytes};
use super::*;
use prisena_format_worker_runtime::{
    LocalSourceDirectory, LocalSourceDirectoryListing, LocalSourceTreeLimits,
};

impl QueryTableReads {
    pub fn verify_required(
        &self,
        input: &FrozenTableInput,
        current_job: &JobExecutionContext,
    ) -> Result<(), TableReadError> {
        if input.identity != self.0.input_identity {
            return Err(TableReadError::refused(TableReadRefusal::DifferentInput));
        }
        let _activity = self.register_activity()?;
        verify(
            self,
            input,
            JobGate::Current(current_job),
            activity::Phase::Open,
        )
    }
    /// One sequential Required verification attempt over this sealed input.
    /// The first-error lease overlaps at most one whole listing/scratch lease;
    /// directory listings are released before advancing to the next namespace.
    /// Discovery-only observations are excluded exactly as in verify_required.
    ///
    /// This pure borrowed quote creates no source/Job/payment authority. It does
    /// not include read controls, independently retained earlier failure owners,
    /// concurrent attempts or payload reads; callers fund those separately.
    pub fn required_verification_attempt_bytes(
        input: &FrozenTableInput,
    ) -> Result<usize, TableReadError> {
        let mut largest_listing = 0;
        for namespace in &input.namespaces {
            if namespace.verification == super::super::ObservationVerification::Required {
                largest_listing =
                    largest_listing.max(Self::verification_listing_bytes(namespace.limits)?);
            }
        }
        checked_add(Self::verification_error_bytes()?, largest_listing)
    }
    /// Prior possible owning failure plus the original/later gate String overlap.
    pub fn verification_error_bytes() -> Result<usize, TableReadError> {
        checked_add(failure_storage()?, SOURCE_FAILURE_STRING_BYTES)
    }
    pub fn verification_listing_bytes(
        limits: LocalSourceTreeLimits,
    ) -> Result<usize, TableReadError> {
        checked_add(
            limits.retained_bytes,
            prisena_format_worker_runtime::LOCAL_TABLE_LISTING_SCRATCH_BYTES,
        )
    }
}
pub(super) fn verify(
    scope: &QueryTableReads,
    input: &FrozenTableInput,
    job: JobGate<'_>,
    phase: activity::Phase,
) -> Result<(), TableReadError> {
    if input.identity != scope.0.input_identity {
        return Err(TableReadError::refused(TableReadRefusal::DifferentInput));
    }
    let result = (|| {
        let lease = scope
            .0
            .planning
            .reserve(QueryTableReads::verification_error_bytes()?)?;
        let mut policy = QueryVerification {
            scope,
            job,
            phase,
            failure_lease: Some(ReadLease::Planning { _lease: lease }),
            interruption: None,
        };
        input.verify_scoped(false, &mut policy)
    })();
    if let Err(error) = &result {
        scope.0.remember(error);
    }
    result
}
struct QueryVerification<'a, 'job> {
    scope: &'a QueryTableReads,
    job: JobGate<'job>,
    phase: activity::Phase,
    failure_lease: Option<ReadLease>,
    interruption: Option<TableReadError>,
}
impl QueryVerification<'_, '_> {
    fn current(
        &mut self,
        input: &FrozenTableInput,
        phase: ReadPhase,
    ) -> Result<(), AdapterFailure> {
        self.job.check(phase)?;
        gate(input.access.as_ref(), &mut || Ok(()))
    }
    fn traversal(&mut self, input: &FrozenTableInput) -> Result<(), AdapterFailure> {
        if let Err(error) = activity::check(&self.scope.0, self.phase) {
            self.interruption = Some(error);
            return Err(failure("tableVerificationInterrupted"));
        }
        self.current(input, ReadPhase::Completion)
    }
    fn request(&mut self, input: &FrozenTableInput) -> Result<(), TableReadError> {
        activity::check(&self.scope.0, self.phase)?;
        self.current(input, ReadPhase::Attempt)
            .map_err(|e| self.source_failure(e))
    }
    fn complete<T>(
        &mut self,
        input: &FrozenTableInput,
        result: Result<T, AdapterFailure>,
    ) -> Result<T, TableReadError> {
        if let Some(original) = self.interruption.take() {
            drop(result);
            drop(self.current(input, ReadPhase::Completion));
            return Err(original);
        }
        match result {
            Err(error) => {
                let original = self.source_failure(error);
                // Original cause/lease already owned; a later gate cannot
                // replace it or create a second unbounded owning wrapper.
                drop(self.current(input, ReadPhase::Completion));
                Err(original)
            }
            Ok(value) => {
                self.current(input, ReadPhase::Completion)
                    .map_err(|error| self.source_failure(error))?;
                activity::check(&self.scope.0, self.phase)?;
                Ok(value)
            }
        }
    }
}
impl VerifyPolicy for QueryVerification<'_, '_> {
    type Error = TableReadError;
    type Permit = PlanningLease;
    fn source_failure(&mut self, failure: AdapterFailure) -> TableReadError {
        own_adapter_failure(&self.scope.0, &mut self.failure_lease, failure)
    }
    fn busy(&mut self) -> TableReadError {
        TableReadError::refused(TableReadRefusal::VerificationBusy)
    }
    fn check(&mut self, input: &FrozenTableInput) -> Result<(), TableReadError> {
        activity::check(&self.scope.0, self.phase)?;
        self.current(input, ReadPhase::Completion)
            .map_err(|e| self.source_failure(e))
    }
    fn reserve_listing(&mut self, bytes: usize) -> Result<PlanningLease, TableReadError> {
        self.scope.0.planning.reserve(bytes).map_err(Into::into)
    }
    fn list(
        &mut self,
        input: &FrozenTableInput,
        directory: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
    ) -> Result<LocalSourceDirectoryListing, TableReadError> {
        self.request(input)?;
        let result = input
            .access
            .list(directory, limits, &mut || self.traversal(input));
        self.complete(input, result)
    }
    fn listing_capacity(
        &mut self,
        listing: &LocalSourceDirectoryListing,
        limits: LocalSourceTreeLimits,
    ) -> Result<(), TableReadError> {
        if listing_owned_bytes(listing) > limits.retained_bytes
            || listing.raw_entries > limits.raw_entries
        {
            Err(self.source_failure(failure("tableInputListingLimit")))
        } else {
            Ok(())
        }
    }
    fn member(&mut self, input: &FrozenTableInput, index: usize) -> Result<(), TableReadError> {
        self.request(input)?;
        let result = input.verify_member(index, &mut || self.traversal(input));
        self.complete(input, result)
    }
}
