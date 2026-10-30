//! A scheduling notification around the existing Driver; protocol ownership,
//! operation limits, continuations and settlement pass through unchanged.
use super::*;

pub(super) struct WakeDriver<D> {
    pub driver: Arc<D>,
    pub wake: Arc<tokio::sync::Notify>,
}

pub(super) struct WakeOperation<O> {
    operation: O,
    wake: Arc<tokio::sync::Notify>,
}

impl<D: NamespaceDriver> NamespaceDriver for WakeDriver<D> {
    type Grant = D::Grant;
    type Stop = D::Stop;
    type Continuation = D::Continuation;
    type Operation = WakeOperation<D::Operation>;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.driver.child_locator(parent, entry)
    }
    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.driver.entry_locator(parent, entry)
    }
    fn local_directory_witness(
        &self,
        directory: &DirectoryBinding,
    ) -> Option<prisena_format_plugin_host::root_handle::DirectoryWitness> {
        self.driver.local_directory_witness(directory)
    }
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.driver.source_traits(directory)
    }
    fn new_stop_handle(&self, operation: OperationId) -> Self::Stop {
        self.driver.new_stop_handle(operation)
    }
    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: Self::Stop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        let prepared = self.driver.prepare(request, stop).await;
        self.wake.notify_one();
        prepared
    }
    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        self.driver
            .begin(prepared, work, stop, authority)
            .map(|operation| WakeOperation {
                operation,
                wake: self.wake.clone(),
            })
    }
}

impl<O: NamespaceOperation> NamespaceOperation for WakeOperation<O> {
    type Continuation = O::Continuation;
    type Stop = O::Stop;

    fn stop_handle(&self) -> Self::Stop {
        self.operation.stop_handle()
    }
    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        let step = self.operation.next(demand).await;
        self.wake.notify_one();
        step
    }
    async fn finish(self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        let settlement = self.operation.finish(reason).await;
        self.wake.notify_one();
        settlement
    }
}
