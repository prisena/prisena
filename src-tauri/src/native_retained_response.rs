//! One real Core frame and its original future payer across the native ABI.
//! No plain Vec/String, URI reconstruction, account or allowance is created.
use prisena_core::hdfs_account::{BudgetFailure, CurrentNativeLoan, NativeRetainedResponsePayer};
use prisena_core::{NativeRetainedFramedResponse, NativeRetainedOwnedError};
use prisena_format_plugin_host::NativeRetainedCurrentLoan;
use std::alloc::Layout;
use tauri::ipc::native_response::{
    NativeOwnedResponseBody, NativeResponseError, NativeResponseLoan, NativeResponseMetadata,
    NativeResponseOutcome, NativeResponseOwner, NativeResponsePayer,
};
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the complete original-paid native frame or owning failure inline inside the actual response owner; boxing adds an unreserved ABI handoff allocation."
)]
enum Reply {
    Success(NativeRetainedFramedResponse),
    Failure(NativeRetainedOwnedError),
}
struct Owner(Reply);
impl NativeResponseOwner for Owner {
    fn borrow_bytes(&self) -> &[u8] {
        match &self.0 {
            Reply::Success(v) => v.borrow_bytes(),
            Reply::Failure(v) => v.borrow_bytes(),
        }
    }
    fn native_metadata(&self) -> Option<NativeResponseMetadata<'_>> {
        Some(NativeResponseMetadata {
            uri: match &self.0 {
                Reply::Success(v) => v.native_response_uri(),
                Reply::Failure(v) => v.native_response_uri(),
            },
            outcome: match &self.0 {
                Reply::Success(frame) => {
                    if frame.is_json_response() {
                        NativeResponseOutcome::JsonOk
                    } else {
                        NativeResponseOutcome::RawOk
                    }
                }
                Reply::Failure(_) => NativeResponseOutcome::JsonError,
            },
        })
    }
}
struct Payer(NativeRetainedResponsePayer);
struct Loan(CurrentNativeLoan);
impl NativeResponseLoan for Loan {
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
impl NativeResponsePayer for Payer {
    type Loan = Loan;
    fn reserve(&self, actual: Layout, ipc: usize) -> Result<Loan, NativeResponseError> {
        self.0
            .reserve_future(actual, ipc)
            .map(Loan)
            .map_err(|error| match error {
                BudgetFailure::Limit => NativeResponseError::Capacity,
                BudgetFailure::Closed | BudgetFailure::Deadline => NativeResponseError::Closed,
                BudgetFailure::Accounting | BudgetFailure::InvalidClaim => {
                    NativeResponseError::Invariant
                }
            })
    }
    fn poison_original(&self) {
        self.0.poison_original();
    }
}
pub(crate) fn owned_native_frame(
    frame: &mut Option<NativeRetainedFramedResponse>,
) -> Result<NativeOwnedResponseBody, NativeResponseError> {
    let payer = Payer(
        frame
            .as_ref()
            .ok_or(NativeResponseError::Invariant)?
            .payer(),
    );
    let original = frame.take().ok_or(NativeResponseError::Invariant)?;
    match NativeOwnedResponseBody::new(Owner(Reply::Success(original)), payer) {
        Ok(body) => Ok(body),
        Err((error, owner, _payer)) => {
            *frame = Some(match owner.0 {
                Reply::Success(original) => original,
                Reply::Failure(_) => unreachable!("exact constructor variant"),
            });
            Err(error)
        }
    }
}

pub(crate) fn owned_native_error(
    error: &mut Option<NativeRetainedOwnedError>,
) -> Result<NativeOwnedResponseBody, NativeResponseError> {
    let payer = Payer(
        error
            .as_ref()
            .ok_or(NativeResponseError::Invariant)?
            .payer(),
    );
    let original = error.take().ok_or(NativeResponseError::Invariant)?;
    match NativeOwnedResponseBody::new(Owner(Reply::Failure(original)), payer) {
        Ok(body) => Ok(body),
        Err((failure, owner, _payer)) => {
            *error = Some(match owner.0 {
                Reply::Failure(original) => original,
                Reply::Success(_) => unreachable!("exact constructor variant"),
            });
            Err(failure)
        }
    }
}

/// Actual source-only description of every controlled native response request.
/// The initial Runtime Body contains Owner/Payer inline; they are not a second
/// Box/Arc. Recursive erasure shells are separate actual allocation requests.
#[cfg(target_os = "macos")]
pub(crate) fn visit_source_layouts<H: NativeResponseLoan>(
    controller: Layout,
    mut part: impl FnMut(&'static str, Layout, usize, usize),
) -> Result<(), &'static str> {
    fn runtime_request(
        part: &mut impl FnMut(&'static str, Layout, usize, usize),
        roles: [&'static str; 2],
        requested: (Layout, usize),
        runtime_shell: Layout,
    ) {
        part(roles[0], requested.0, requested.1, 1);
        part(roles[1], runtime_shell, 0, 1);
    }
    fn bridge_request(
        part: &mut impl FnMut(&'static str, Layout, usize, usize),
        roles: [&'static str; 4],
        requested: (Layout, usize),
        runtime_shell: Layout,
        bridge_shell: Layout,
    ) {
        runtime_request(part, [roles[0], roles[1]], requested, runtime_shell);
        runtime_request(part, [roles[2], roles[3]], (bridge_shell, 0), runtime_shell);
    }
    let runtime = NativeOwnedResponseBody::construction_layouts::<Owner, Payer>()
        .map_err(|_| "retainedUiRuntimeSourceLayout")?;
    let runtime_shell = NativeOwnedResponseBody::reservation_shell_layout::<Loan>();
    let http_runtime_shell = NativeOwnedResponseBody::reservation_shell_layout::<H>();
    let [bridge_arc, bridge_body, bridge_shell] =
        tauri::ipc::native_ingress::native_retained_response_bridge_source_layouts()
            .map_err(|_| "retainedUiBridgeSourceLayout")?;
    let ui = tauri::ipc::reader_test_native_response::retained_ui_source_requests()
        .map_err(|_| "retainedUiWrySourceLayout")?;
    let ui_shell = tauri::ipc::reader_test_native_response::retained_ui_reservation_shell_layout();
    let native_http = tauri::ipc::reader_test_native_response::retained_http_source_layouts();
    let runtime_http = tauri::ipc::native_ingress::native_retained_http_source_layouts();
    part("future-initial-runtime-arc", runtime[0], 0, 1);
    part("future-initial-runtime-body", runtime[1], 0, 1);
    for (roles, requested) in [
        (
            ["future-bridge-arc", "future-bridge-arc-runtime-fee"],
            (bridge_arc, 0),
        ),
        (
            ["future-bridge-body", "future-bridge-body-runtime-fee"],
            (bridge_body, 0),
        ),
    ] {
        runtime_request(&mut part, roles, requested, runtime_shell);
    }
    for (roles, requested) in [
        (
            [
                "future-inputs",
                "future-inputs-runtime-fee",
                "future-inputs-bridge-fee",
                "future-inputs-bridge-fee-runtime-fee",
            ],
            ui[0],
        ),
        (
            [
                "future-inputs-body-arc",
                "future-inputs-body-arc-runtime-fee",
                "future-inputs-body-arc-bridge-fee",
                "future-inputs-body-arc-bridge-fee-runtime-fee",
            ],
            ui[1],
        ),
        (
            [
                "future-inputs-body-box",
                "future-inputs-body-box-runtime-fee",
                "future-inputs-body-box-bridge-fee",
                "future-inputs-body-box-bridge-fee-runtime-fee",
            ],
            ui[2],
        ),
        (
            [
                "future-cf-byte-info",
                "future-cf-byte-info-runtime-fee",
                "future-cf-byte-info-bridge-fee",
                "future-cf-byte-info-bridge-fee-runtime-fee",
            ],
            ui[3],
        ),
        (
            [
                "future-cf-byte-info-ui-fee",
                "future-cf-byte-info-ui-fee-runtime-fee",
                "future-cf-byte-info-ui-fee-bridge-fee",
                "future-cf-byte-info-ui-fee-bridge-fee-runtime-fee",
            ],
            (ui_shell, 0),
        ),
        // A source refusal can precede Controller/HTTP handoff. Its existing
        // native_immediate pays these SAME two requests from the response's
        // future, then constructs the same Inputs/CF response before return.
        (
            [
                "future-immediate-registry",
                "future-immediate-registry-runtime-fee",
                "future-immediate-registry-bridge-fee",
                "future-immediate-registry-bridge-fee-runtime-fee",
            ],
            (native_http[0], 0),
        ),
        (
            [
                "future-immediate-native-span",
                "future-immediate-native-span-runtime-fee",
                "future-immediate-native-span-bridge-fee",
                "future-immediate-native-span-bridge-fee-runtime-fee",
            ],
            (native_http[1], 0),
        ),
    ] {
        bridge_request(&mut part, roles, requested, runtime_shell, bridge_shell);
    }
    // These are independently paid by reserve_native_controller and
    // reserve_native_http_transport directly on the SAME original. Census
    // only: the future selector must not add a duplicate future reservation.
    part("construction-controller", controller, 0, 1);
    for (roles, requested) in [
        (
            [
                "construction-http-prepared",
                "construction-http-prepared-runtime-fee",
            ],
            runtime_http[0],
        ),
        (
            [
                "construction-http-response-span",
                "construction-http-response-span-runtime-fee",
            ],
            runtime_http[1],
        ),
        (
            [
                "construction-http-response-callback",
                "construction-http-response-callback-runtime-fee",
            ],
            runtime_http[2],
        ),
    ] {
        runtime_request(&mut part, roles, (requested, 0), http_runtime_shell);
    }
    for (roles, requested) in [
        (
            [
                "construction-http-registry",
                "construction-http-registry-runtime-fee",
                "construction-http-registry-wry-fee",
                "construction-http-registry-wry-fee-runtime-fee",
            ],
            native_http[0],
        ),
        (
            [
                "construction-http-native-span",
                "construction-http-native-span-runtime-fee",
                "construction-http-native-span-wry-fee",
                "construction-http-native-span-wry-fee-runtime-fee",
            ],
            native_http[1],
        ),
        (
            [
                "construction-http-native-callback",
                "construction-http-native-callback-runtime-fee",
                "construction-http-native-callback-wry-fee",
                "construction-http-native-callback-wry-fee-runtime-fee",
            ],
            native_http[2],
        ),
    ] {
        bridge_request(
            &mut part,
            roles,
            (requested, 0),
            http_runtime_shell,
            runtime_http[3],
        );
    }
    part("type-app-owner", Layout::new::<Owner>(), 0, 1);
    part("type-app-payer", Layout::new::<Payer>(), 0, 1);
    part("type-app-response-loan", Layout::new::<Loan>(), 0, 1);
    part("type-app-http-loan", Layout::new::<H>(), 0, 1);
    Ok(())
}

/// The actual private App Owner/Payer used by `owned_native_error` above.
/// Test-only measurement; no alternate outcome, owner or payer is constructed.
#[cfg(all(test, feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub(crate) fn financial_runtime_layouts() -> [Layout; 2] {
    NativeOwnedResponseBody::construction_layouts::<Owner, Payer>()
        .expect("actual App Runtime layouts")
}
