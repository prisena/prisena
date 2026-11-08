//! Actual trusted pre-callback registration and one existing bounded runner.
use super::*;
use prisena_core::connection_registry::hdfs_access::{
    HdfsReaderRunners, NativeRetainedBlockingContext, NativeRetainedBlockingWork,
    ReaderRunnerFailure,
};
use prisena_core::{
    NativeErrorRefused, NativeRetainedControllerLoan, NativeRetainedDispatchOutcome,
    NativeRetainedRunnerPayment, NativeRetainedUiError, PreparedRetainedProjectionIngress,
};
use std::alloc::Layout;
use tauri::ipc::native_ingress::{
    NativeInvokeContext, NativeInvokePreparation, NativeInvokePreparer, PreparedNativeInvoke,
};
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
#[cfg(target_os = "macos")]
pub(super) struct NativeHttpLoan(prisena_core::hdfs_account::CurrentNativeLoan);
#[cfg(target_os = "macos")]
impl tauri::ipc::native_response::NativeResponseLoan for NativeHttpLoan {
    fn poison_original(&self) {
        prisena_format_plugin_host::NativeRetainedCurrentLoan::poison_original(&self.0);
    }
}
#[cfg(target_os = "macos")]
pub(super) fn controller_source_layout() -> Layout {
    Layout::new::<Controller>()
}
struct Controller {
    workbench: Arc<Workbench>,
    runners: HdfsReaderRunners,
    ingress: Option<PreparedRetainedProjectionIngress>,
    responder: Option<tauri::UriSchemeResponder>,
    loan: Option<NativeRetainedControllerLoan>,
    #[cfg(target_os = "macos")]
    http_loans: [Option<tauri::ipc::native_ingress::NativeHttpTransportLoan>; 8],
}
impl Controller {
    fn finish(
        &mut self,
        outcome: NativeRetainedDispatchOutcome,
        context: Option<&NativeRetainedBlockingContext<'_>>,
    ) {
        let body = match outcome {
            NativeRetainedDispatchOutcome::Success(frame) => {
                if let Some(context) = context
                    && context
                        .retain_current_controls(frame.retain_current_controls())
                        .is_err()
                {
                    frame.poison_original();
                    std::mem::forget(frame);
                    return;
                }
                let mut frame = Some(frame);
                match crate::native_retained_response::owned_native_frame(&mut frame) {
                    Ok(v) => v,
                    Err(_) => {
                        if let Some(frame) = frame.take() {
                            frame.poison_original();
                            std::mem::forget(frame);
                        }
                        return;
                    }
                }
            }
            NativeRetainedDispatchOutcome::Failure(error) => {
                if let Some(context) = context
                    && context
                        .retain_current_controls(error.retain_current_controls())
                        .is_err()
                {
                    error.poison_original();
                    std::mem::forget(error);
                    return;
                }
                let mut error = Some(error);
                match crate::native_retained_response::owned_native_error(&mut error) {
                    Ok(v) => v,
                    Err(_) => {
                        if let Some(error) = error.take() {
                            error.poison_original();
                            std::mem::forget(error);
                        }
                        return;
                    }
                }
            }
            NativeRetainedDispatchOutcome::SilentUnsent => return,
            NativeRetainedDispatchOutcome::Unsent(error) => {
                error.poison_and_retain();
                return;
            }
        };
        if let Some(responder) = self.responder.take() {
            responder.respond_native(body);
        } else {
            body.retain_unqualified();
        }
    }
    fn outcome_error(
        current: PreparedRetainedProjectionIngress,
        error: NativeRetainedUiError,
    ) -> NativeRetainedDispatchOutcome {
        let mut refused = NativeErrorRefused::before_dispatch(current, error);
        match refused.try_encode() {
            Ok(v) => NativeRetainedDispatchOutcome::Failure(v),
            Err(_) => NativeRetainedDispatchOutcome::Unsent(refused),
        }
    }
}
// SAFETY: actual source constructor below prepays this exact Box. Both paths
// physically unbox FIRST and keep the real original through every outcome.
unsafe impl PreparedNativeInvoke for Controller {
    fn handoff(mut self: Box<Self>, responder: tauri::UriSchemeResponder) {
        self.responder = Some(responder);
        let runners = self.runners.clone();
        // No new Runtime, pool, scheduler task or UI-thread RPC. Replaces the
        // old per-CALL blocking task on the existing four-slot owned runner.
        let _ = runners.dispatch_retained(self);
    }
}
impl NativeRetainedBlockingWork for Controller {
    fn reserve_runner(
        &self,
        actual: Layout,
    ) -> prisena_core::hdfs_account::BudgetResult<NativeRetainedRunnerPayment> {
        self.ingress
            .as_ref()
            .expect("one actual ingress")
            .reserve_native_runner(actual)
    }
    fn run(
        self: Box<Self>,
        context: NativeRetainedBlockingContext<'_>,
    ) -> Result<(), ReaderRunnerFailure> {
        let mut owned = unbox(self);
        if let Some(loan) = &mut owned.loan {
            unsafe {
                loan.controller_box_freed();
            }
        }
        let Some(current) = owned.ingress.take() else {
            return Err(ReaderRunnerFailure::Runtime);
        };
        let outcome = owned.workbench.project_retained_native(current, &context);
        owned.finish(outcome, Some(&context));
        drop(owned);
        Ok(())
    }
    fn cancel(self: Box<Self>, error: NativeRetainedUiError) {
        let mut owned = unbox(self);
        if let Some(loan) = &mut owned.loan {
            unsafe {
                loan.controller_box_freed();
            }
        }
        if let Some(current) = owned.ingress.take() {
            let outcome = Self::outcome_error(current, error);
            owned.finish(outcome, None);
        }
        drop(owned);
    }
}
fn matches(command: &str) -> bool {
    command == "project_retained_format_evidence"
}
fn prepare<R: Runtime>(_context: NativeInvokeContext<'_, R>) -> NativeInvokePreparation {
    // Only the actual before-owned HTTP source below qualifies native custody.
    // A first-decoded Map/Uri stays ordinary; Core's original custody guards
    // refuse HDFS retained output before any legacy current or DTO clone.
    NativeInvokePreparation::Ordinary
}
pub(super) fn install<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    #[cfg(target_os = "macos")]
    super::native_reader_source_census::initialize_source_quantities();
    builder.manage(NativeInvokePreparer::<R> {
        matches,
        prepare: prepare::<R>,
        #[cfg(target_os = "macos")]
        prepare_http: prepare_http::<R>,
    })
}

/// The actual early HTTP source: every field is still native-borrowed here.
#[cfg(target_os = "macos")]
fn prepare_http<R: Runtime>(
    context: tauri::ipc::native_ingress::NativeHttpInvokeContext<'_, R>,
) -> tauri::ipc::native_ingress::NativeHttpPreparation {
    use tauri::ipc::native_ingress::NativeHttpPreparation as P;
    if !super::native_reader_source_census::source_quantities_initialized() {
        return P::Ordinary;
    }
    let action = match context.command() {
        "fetch_format_job_result" => Some(prisena_core::NativeResultAction::Fetch),
        "acknowledge_format_job_result" => Some(prisena_core::NativeResultAction::Acknowledge),
        "discard_format_job_result" => Some(prisena_core::NativeResultAction::Discard),
        "read_session_presentation" => Some(prisena_core::NativeResultAction::SessionPresentation),
        "project_retained_format_evidence" => None,
        _ => return P::Ordinary,
    };
    let Some(state) = context.webview().try_state::<SelectedHostState>() else {
        return P::Ordinary;
    };
    let Ok(windows) = state.inner.windows.lock() else {
        return P::Ordinary;
    };
    let Some(workbench) = windows.workbenches.get(context.webview().window().label()) else {
        return P::Ordinary;
    };
    struct Uri<'a, 'b, R: Runtime>(&'a tauri::ipc::native_ingress::NativeHttpInvokeContext<'b, R>);
    impl<R: Runtime> prisena_core::NativeBorrowedResultUri for Uri<'_, '_, R> {
        fn len(&self) -> usize {
            self.0.original_uri_len()
        }
        fn ascii(&self, index: usize) -> Option<u8> {
            self.0.original_uri_ascii(index)
        }
    }
    let prepared = if let Some(action) = action {
        workbench.prepare_native_result_action_ingress(
            context.job_id(),
            action,
            context.evidence_chunk(),
            &Uri(&context),
        )
    } else {
        let (Some(operation), Some(payload)) =
            (context.projection_operation(), context.projection_payload())
        else {
            return P::MinimumRefusal;
        };
        workbench.prepare_borrowed_native_projection_ingress(
            operation,
            context.job_id(),
            payload,
            &Uri(&context),
        )
    };
    let mut ingress = match prepared {
        Ok(Some(current)) => current,
        Ok(None) => return P::Ordinary,
        Err(_) => return P::MinimumRefusal,
    };
    if ingress.prepay_native_ui_future().is_err() {
        drop(ingress);
        return P::MinimumRefusal;
    }
    // Source/currency/quota checks precede even the existing runtime lookup.
    // A genuine selected native Session already passed the process-frozen
    // opt-in at startup; this borrows its SAME running registry, never starts one.
    let Some(registry) = context
        .webview()
        .try_state::<connection_runtime::ApplicationRegistryState>()
    else {
        return immediate_http_refusal(ingress);
    };
    let Ok(runners) = registry.hdfs_reader_runners() else {
        return immediate_http_refusal(ingress);
    };
    let loan = match ingress.reserve_native_controller(Layout::new::<Controller>()) {
        Ok(loan) => loan,
        Err(_) => return immediate_http_refusal(ingress),
    };
    let mut controller = Box::new(Controller {
        workbench: Arc::clone(workbench),
        runners,
        ingress: Some(ingress),
        responder: None,
        loan: Some(loan),
        http_loans: std::array::from_fn(|_| None),
    });
    unsafe {
        controller
            .loan
            .as_mut()
            .expect("one paid controller")
            .controller_constructed();
    }
    P::Prepared(controller)
}
#[cfg(target_os = "macos")]
fn immediate_http_refusal(
    ingress: PreparedRetainedProjectionIngress,
) -> tauri::ipc::native_ingress::NativeHttpPreparation {
    use tauri::ipc::native_ingress::NativeHttpPreparation as P;
    let mut refused = NativeErrorRefused::before_dispatch(ingress, NativeRetainedUiError::Capacity);
    match refused.try_encode() {
        Ok(error) => {
            let mut error = Some(error);
            match crate::native_retained_response::owned_native_error(&mut error) {
                Ok(body) => P::Response(body),
                Err(_) => {
                    if let Some(error) = error {
                        error.poison_original();
                        std::mem::forget(error);
                    }
                    P::Unsent
                }
            }
        }
        Err(_) => {
            refused.poison_and_retain();
            P::Unsent
        }
    }
}
#[cfg(target_os = "macos")]
impl tauri::ipc::native_ingress::NativeHttpPrepared for Controller {
    fn reserve_transport(
        &self,
        actual: Layout,
        ipc: usize,
    ) -> Result<
        tauri::ipc::native_response::NativeResponseReservation,
        tauri::ipc::native_response::NativeResponseError,
    > {
        use tauri::ipc::native_response::{NativeResponseError as E, NativeResponseReservation};
        NativeResponseReservation::from_source(actual, ipc, |layout, ipc| {
            self.ingress
                .as_ref()
                .ok_or(E::Closed)?
                .reserve_native_http_transport(layout, ipc)
                .map(NativeHttpLoan)
                .map_err(|e| match e {
                    prisena_core::hdfs_account::BudgetFailure::Limit => E::Capacity,
                    prisena_core::hdfs_account::BudgetFailure::Deadline
                    | prisena_core::hdfs_account::BudgetFailure::Closed => E::Closed,
                    _ => E::Invariant,
                })
        })
    }
    fn retain_transport(&mut self, original: &mut dyn std::any::Any) -> bool {
        let Some(slot) = self.http_loans.iter_mut().find(|slot| slot.is_none()) else {
            return false;
        };
        *slot = tauri::ipc::native_ingress::NativeHttpTransportLoan::take_source(original);
        slot.is_some()
    }
    fn handoff_http(
        self: Box<Self>,
        responder: Box<dyn FnOnce(tauri::ipc::native_ingress::NativeHttpResponse) + Send>,
    ) {
        let responder = unsafe { tauri::UriSchemeResponder::from_native_http_prepaid(responder) };
        PreparedNativeInvoke::handoff(self, responder);
    }
    fn refuse_http(
        self: Box<Self>,
    ) -> Option<tauri::ipc::native_response::NativeOwnedResponseBody> {
        let mut owned = unbox(self);
        if let Some(loan) = &mut owned.loan {
            unsafe {
                loan.controller_box_freed();
            }
        }
        let ingress = owned.ingress.take()?;
        match immediate_http_refusal(ingress) {
            tauri::ipc::native_ingress::NativeHttpPreparation::Response(body) => Some(body),
            _ => None,
        }
    }
    fn retain_unknown(self: Box<Self>) {
        if let Some(ingress) = self.ingress.as_ref() {
            prisena_format_plugin_host::NativeRetainedCurrentFunding::poison_original(ingress);
        }
        for loan in self.http_loans.iter().flatten() {
            loan.poison_original();
        }
        std::mem::forget(self);
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        if std::thread::panicking() {
            #[cfg(target_os = "macos")]
            for loan in self.http_loans.iter_mut().filter_map(Option::take) {
                loan.poison_original();
                std::mem::forget(loan);
            }
            if let Some(ingress) = self.ingress.take() {
                prisena_format_plugin_host::NativeRetainedCurrentFunding::poison_original(&ingress);
                std::mem::forget(ingress);
            }
            std::mem::forget(self.responder.take());
            std::mem::forget(self.loan.take());
            return;
        }
        // All source callback Boxes/native task node aliases physically end
        // before any independent framework transport invoice is returned.
        drop(self.responder.take());
        #[cfg(target_os = "macos")]
        for loan in &mut self.http_loans {
            drop(loan.take());
        }
    }
}
