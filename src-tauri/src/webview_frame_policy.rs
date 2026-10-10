//! Apply the process-start page-update policy to every native WebView.
//!
//! A successful readback confirms the WebKit preference, not display refresh
//! or rendered FPS. All Objective-C work stays on the main thread; the shared
//! state retains only document revisions, Window labels and bounded outcomes.

use std::{
    collections::BTreeMap,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
    time::Duration,
};

use objc2::{ClassType, MainThreadMarker, exception, msg_send, rc::Retained, sel};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_web_kit::{WKPreferences, WKWebView};
use prisena_core::application_preferences::HighRefreshRateApplication;
use tauri::{AppHandle, Manager, Runtime, Webview, plugin::TauriPlugin};
use tokio::sync::oneshot;

const FEATURE_KEY: &str = "PreferPageRenderingUpdatesNear60FPSEnabled";
const APPLICATION_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    document_revision: u64,
    high_refresh_rate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Attempt {
    high_refresh_rate: bool,
    view: u64,
    sequence: u64,
}

struct ViewState {
    identity: u64,
    attempt: Option<Attempt>,
    outcome: Option<Outcome>,
}

#[derive(Default)]
struct PolicyTracker {
    startup_high_refresh_rate: Option<bool>,
    request: Option<Request>,
    views: BTreeMap<String, ViewState>,
    next_identity: u64,
    next_attempt: u64,
    next_snapshot: u64,
}

impl PolicyTracker {
    fn initialize(&mut self, high_refresh_rate: bool) {
        // This process never retunes live documents, including after Settings
        // recovery or import. WebKit does not reliably reschedule that change.
        self.startup_high_refresh_rate
            .get_or_insert(high_refresh_rate);
    }

    fn register(&mut self, label: &str) {
        self.next_identity += 1;
        self.views.insert(
            label.to_owned(),
            ViewState {
                identity: self.next_identity,
                attempt: None,
                outcome: None,
            },
        );
    }

    fn retire(&mut self, label: &str) {
        self.views.remove(label);
    }

    fn accept(&mut self, request: Request) -> bool {
        if let Some(current) = self.request {
            if current.document_revision > request.document_revision
                || (current.document_revision == request.document_revision && current != request)
            {
                return false;
            }
            if current == request {
                return true;
            }
        }
        self.request = Some(request);
        true
    }

    fn begin(&mut self, label: &str) -> Option<Attempt> {
        let high_refresh_rate = self.startup_high_refresh_rate?;
        let view = self.views.get_mut(label)?;
        self.next_attempt += 1;
        let attempt = Attempt {
            high_refresh_rate,
            view: view.identity,
            sequence: self.next_attempt,
        };
        view.attempt = Some(attempt);
        view.outcome = None;
        Some(attempt)
    }

    fn current(&self, label: &str, attempt: Attempt) -> bool {
        self.startup_high_refresh_rate == Some(attempt.high_refresh_rate)
            && self
                .views
                .get(label)
                .is_some_and(|view| view.identity == attempt.view && view.attempt == Some(attempt))
    }

    fn finish(&mut self, label: &str, attempt: Attempt, outcome: Outcome) {
        if self.current(label, attempt)
            && let Some(view) = self.views.get_mut(label)
            && view.outcome.is_none()
        {
            view.outcome = Some(outcome);
        }
    }

    /// Order readings independently of document mutation. A late response or
    /// broadcast from this same revision must not overwrite a newer check.
    fn read_snapshot(&mut self, request: Request) -> (HighRefreshRateApplication, u64) {
        self.next_snapshot += 1;
        (self.snapshot(request), self.next_snapshot)
    }

    fn snapshot(&self, request: Request) -> HighRefreshRateApplication {
        if self.request != Some(request) {
            return HighRefreshRateApplication::Pending;
        }
        let Some(startup) = self.startup_high_refresh_rate else {
            return HighRefreshRateApplication::Pending;
        };
        if request.high_refresh_rate != startup {
            return HighRefreshRateApplication::RestartRequired;
        }
        if self.views.is_empty() {
            return HighRefreshRateApplication::Pending;
        }
        if self.views.values().any(|view| {
            matches!(
                view.outcome,
                Some(Outcome::Failed | Outcome::RestoreUnconfirmed)
            )
        }) {
            return HighRefreshRateApplication::Failed;
        }
        if self.views.values().any(|view| view.outcome.is_none()) {
            return HighRefreshRateApplication::Pending;
        }
        if self
            .views
            .values()
            .any(|view| view.outcome == Some(Outcome::Unsupported))
        {
            return HighRefreshRateApplication::Unavailable;
        }
        HighRefreshRateApplication::Applied
    }
}

#[derive(Clone, Default)]
struct FramePolicyState(Arc<Mutex<PolicyTracker>>);

impl FramePolicyState {
    fn with<T>(&self, operation: impl FnOnce(&mut PolicyTracker) -> T) -> T {
        operation(
            &mut self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// The lifecycle is shared by debug and release: every new owner or Editor
/// applies the frozen startup policy, while destruction retires its exact entry.
pub(crate) fn init<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("webview-frame-policy")
        .setup(|app, _| {
            app.manage(FramePolicyState::default());
            Ok(())
        })
        .on_webview_ready(|webview| {
            let Some(state) = webview.try_state::<FramePolicyState>() else {
                return;
            };
            let state = state.inner().clone();
            let attempt = state.with(|tracker| {
                tracker.register(webview.label());
                tracker.begin(webview.label())
            });
            if let Some(attempt) = attempt {
                // Initial application has no waiting Settings caller. Its result
                // remains in the state read by the next Settings check.
                drop(schedule(&webview, state, attempt));
            }
        })
        .on_event(|app, event| {
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } = event
                && let Some(state) = app.try_state::<FramePolicyState>()
            {
                state.with(|tracker| tracker.retire(label));
            }
        })
        .build()
}

/// Freeze the durable value synchronously before the application's first
/// Window is built. Missing/recoverable settings initialize with false; a later
/// recovery still belongs to the next launch, not to an in-place policy change.
pub(crate) fn initialize<R: Runtime>(app: &AppHandle<R>, high_refresh_rate: bool) {
    if let Some(state) = app.try_state::<FramePolicyState>() {
        state.with(|tracker| tracker.initialize(high_refresh_rate));
    }
}

/// Retry the startup policy on registered WebViews, and compare it with this
/// exact saved request. Five seconds bounds the whole check, not each Window.
pub(crate) async fn check<R: Runtime>(
    app: &AppHandle<R>,
    document_revision: u64,
    high_refresh_rate: bool,
) -> (HighRefreshRateApplication, u64) {
    let Some(state) = app.try_state::<FramePolicyState>() else {
        return (HighRefreshRateApplication::Unavailable, 0);
    };
    let state = state.inner().clone();
    let request = Request {
        document_revision,
        high_refresh_rate,
    };
    if !state.with(|tracker| tracker.accept(request)) {
        return state.with(|tracker| tracker.read_snapshot(request));
    }
    let mut waiting = Vec::new();
    for (label, webview) in app.webview_windows() {
        let attempt = state.with(|tracker| {
            (tracker.request == Some(request))
                .then(|| tracker.begin(&label))
                .flatten()
        });
        if let Some(attempt) = attempt {
            let receiver = schedule(webview.as_ref(), state.clone(), attempt);
            waiting.push((label, attempt, receiver));
        }
    }
    let _ = tokio::time::timeout(APPLICATION_WAIT, async {
        for (label, attempt, receiver) in waiting {
            if receiver.await.is_err() {
                // A closed Window is already retired. A discarded dispatcher
                // callback must not leave a still-registered Window pending.
                state.with(|tracker| tracker.finish(&label, attempt, Outcome::Failed));
            }
        }
    })
    .await;
    state.with(|tracker| tracker.read_snapshot(request))
}

/// Settle even when a dispatcher discards its queued callback. A successful
/// or stale callback has already recorded its result, so Drop cannot replace it.
struct Completion {
    state: FramePolicyState,
    label: String,
    attempt: Attempt,
    signal: Option<oneshot::Sender<()>>,
}

impl Drop for Completion {
    fn drop(&mut self) {
        self.state
            .with(|tracker| tracker.finish(&self.label, self.attempt, Outcome::Failed));
        if let Some(signal) = self.signal.take() {
            let _ = signal.send(());
        }
    }
}

fn schedule<R: Runtime>(
    webview: &Webview<R>,
    state: FramePolicyState,
    attempt: Attempt,
) -> oneshot::Receiver<()> {
    let (complete, waiting) = oneshot::channel();
    let label = webview.label().to_owned();
    let callback_label = label.clone();
    let callback_state = state.clone();
    let completion = Completion {
        state: state.clone(),
        label: label.clone(),
        attempt,
        signal: Some(complete),
    };
    let result = webview.with_webview(move |platform| {
        // The main queue is serial. Recheck immediately before touching WebKit
        // so a replaced Window or superseded retry cannot apply an old callback.
        // Saved document revisions never change this attempt's startup policy.
        if callback_state.with(|tracker| tracker.current(&callback_label, attempt)) {
            let outcome = if let Some(main_thread) = MainThreadMarker::new()
                && !platform.inner().is_null()
            {
                // Safety: Tauri keeps this live WKWebView on the main thread
                // for the callback. No native object escapes this closure.
                exception::catch(AssertUnwindSafe(|| unsafe {
                    apply_to_webview(
                        &*platform.inner().cast::<WKWebView>(),
                        main_thread,
                        attempt.high_refresh_rate,
                    )
                }))
                .unwrap_or(Outcome::Failed)
            } else {
                Outcome::Unsupported
            };
            callback_state.with(|tracker| tracker.finish(&callback_label, attempt, outcome));
        }
        drop(completion);
    });
    if result.is_err() {
        state.with(|tracker| tracker.finish(&label, attempt, Outcome::Failed));
    }
    waiting
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Applied,
    AlreadyDesired,
    Unsupported,
    Failed,
    RestoreUnconfirmed,
}

/// Safety: the live view is accessed only on its AppKit main thread and the
/// caller catches Objective-C exceptions during feature/default discovery.
unsafe fn apply_to_webview(
    view: &WKWebView,
    main_thread: MainThreadMarker,
    requested: bool,
) -> Outcome {
    let class = WKPreferences::class();
    let supported: bool = unsafe { msg_send![class, respondsToSelector: sel!(_features)] };
    if !supported {
        return Outcome::Unsupported;
    }
    let features: Option<Retained<NSArray<NSObject>>> = unsafe { msg_send![class, _features] };
    let Some(features) = features else {
        return Outcome::Unsupported;
    };
    // WKPreferences with no identifier has no persisted instance overrides.
    // Read a fresh instance rather than a popup's inherited live preference:
    // that popup may have been created while the owner's high-refresh mode ran.
    let defaults = unsafe { WKPreferences::new(main_thread) };
    let preferences = unsafe { view.configuration().preferences() };
    unsafe { apply_to_preferences(&preferences, &defaults, &features, requested) }
}

/// Safety: objects follow WKPreferencesPrivate.h and _WKFeature.h signatures.
/// The defaults object has never been overridden by this module. The caller
/// catches discovery exceptions; writes and rollback are independently caught.
unsafe fn apply_to_preferences(
    preferences: &NSObject,
    defaults: &NSObject,
    features: &NSArray<NSObject>,
    requested: bool,
) -> Outcome {
    if !preferences.respondsToSelector(sel!(_isEnabledForFeature:))
        || !preferences.respondsToSelector(sel!(_setEnabled:forFeature:))
        || !defaults.respondsToSelector(sel!(_isEnabledForFeature:))
    {
        return Outcome::Unsupported;
    }
    let expected = NSString::from_str(FEATURE_KEY);
    for feature in features.iter() {
        if !feature.respondsToSelector(sel!(key)) {
            continue;
        }
        let key: Option<Retained<NSString>> = unsafe { msg_send![&*feature, key] };
        if !key
            .as_ref()
            .is_some_and(|key| key.isEqualToString(&expected))
        {
            continue;
        }
        let target = if requested {
            false
        } else {
            unsafe { msg_send![defaults, _isEnabledForFeature: &*feature] }
        };
        let original: bool = unsafe { msg_send![preferences, _isEnabledForFeature: &*feature] };
        if original == target {
            return Outcome::AlreadyDesired;
        }
        // A setter can throw after changing its value. Restore the observation
        // from this attempt on either an exception or failed readback.
        let changed = exception::catch(AssertUnwindSafe(|| unsafe {
            let _: () = msg_send![preferences, _setEnabled: target, forFeature: &*feature];
            let current: bool = msg_send![preferences, _isEnabledForFeature: &*feature];
            current == target
        }));
        if matches!(changed, Ok(true)) {
            return Outcome::Applied;
        }
        let restored = exception::catch(AssertUnwindSafe(|| unsafe {
            let _: () = msg_send![preferences, _setEnabled: original, forFeature: &*feature];
            let current: bool = msg_send![preferences, _isEnabledForFeature: &*feature];
            current == original
        }));
        return if matches!(restored, Ok(true)) {
            Outcome::Failed
        } else {
            Outcome::RestoreUnconfirmed
        };
    }
    Outcome::Unsupported
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use objc2::{AnyThread, DefinedClass, define_class};

    use super::*;

    // These Foundation-only objects exercise the real Objective-C ABI without
    // creating AppKit windows, changing WebKit globals, or requiring a display.
    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = Option<Retained<NSString>>]
        struct PrisenaFramePolicyTestFeature;

        impl PrisenaFramePolicyTestFeature {
            #[unsafe(method_id(key))]
            fn key(&self) -> Option<Retained<NSString>> {
                self.ivars().clone()
            }
        }
    );

    impl PrisenaFramePolicyTestFeature {
        fn new(key: Option<&str>) -> Retained<Self> {
            let allocated = Self::alloc().set_ivars(key.map(NSString::from_str));
            // Safety: initialize our NSObject subclass after installing ivars.
            unsafe { msg_send![super(allocated), init] }
        }
    }

    #[derive(Clone, Copy)]
    enum SetterBehavior {
        Apply,
        NoOp,
        ThrowAfterDisable,
        RefuseRestore,
        ThrowAfterEveryWrite,
    }

    struct PreferenceState {
        target: Cell<bool>,
        unrelated: Cell<bool>,
        writes: RefCell<Vec<(String, bool)>>,
        behavior: SetterBehavior,
    }

    fn throw_test_exception() -> ! {
        // Safety: Objective-C permits throwing any object; Exception expressly
        // represents arbitrary thrown objects, as in objc2's own exception tests.
        let object = unsafe { Retained::cast_unchecked(NSObject::new()) };
        exception::throw(object)
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = PreferenceState]
        struct PrisenaFramePolicyTestPreferences;

        impl PrisenaFramePolicyTestPreferences {
            #[unsafe(method(_isEnabledForFeature:))]
            fn is_enabled(&self, feature: &PrisenaFramePolicyTestFeature) -> bool {
                let target = feature.ivars().as_ref().is_some_and(|key| {
                    key.isEqualToString(&NSString::from_str(FEATURE_KEY))
                });
                if target {
                    self.ivars().target.get()
                } else {
                    self.ivars().unrelated.get()
                }
            }

            #[unsafe(method(_setEnabled:forFeature:))]
            fn set_enabled(&self, enabled: bool, feature: &PrisenaFramePolicyTestFeature) {
                let state = self.ivars();
                let key = feature.ivars().as_ref().expect("test feature has a key");
                state.writes.borrow_mut().push((key.to_string(), enabled));
                if matches!(state.behavior, SetterBehavior::NoOp)
                    || (enabled && matches!(state.behavior, SetterBehavior::RefuseRestore))
                {
                    return;
                }
                if key.isEqualToString(&NSString::from_str(FEATURE_KEY)) {
                    state.target.set(enabled);
                } else {
                    state.unrelated.set(enabled);
                }
                if matches!(state.behavior, SetterBehavior::ThrowAfterEveryWrite)
                    || (!enabled
                        && matches!(
                            state.behavior,
                            SetterBehavior::ThrowAfterDisable | SetterBehavior::RefuseRestore
                        ))
                {
                    throw_test_exception();
                }
            }
        }
    );

    impl PrisenaFramePolicyTestPreferences {
        fn new(target: bool, behavior: SetterBehavior) -> Retained<Self> {
            let allocated = Self::alloc().set_ivars(PreferenceState {
                target: Cell::new(target),
                unrelated: Cell::new(true),
                writes: RefCell::new(Vec::new()),
                behavior,
            });
            // Safety: initialize our NSObject subclass after installing ivars.
            unsafe { msg_send![super(allocated), init] }
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = Cell<usize>]
        struct PrisenaFramePolicySetterOnly;

        impl PrisenaFramePolicySetterOnly {
            #[unsafe(method(_setEnabled:forFeature:))]
            fn set_enabled(&self, _enabled: bool, _feature: &NSObject) {
                self.ivars().set(self.ivars().get() + 1);
            }
        }
    );

    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = Cell<usize>]
        struct PrisenaFramePolicyGetterOnly;

        impl PrisenaFramePolicyGetterOnly {
            #[unsafe(method(_isEnabledForFeature:))]
            fn is_enabled(&self, _feature: &NSObject) -> bool {
                self.ivars().set(self.ivars().get() + 1);
                true
            }
        }
    );

    fn apply(preferences: &NSObject, features: &NSArray<NSObject>) -> Outcome {
        // Safety: our test classes implement exactly the documented object and
        // BOOL signatures, and are safe to use on the test's Foundation thread.
        exception::catch(AssertUnwindSafe(|| unsafe {
            apply_to_preferences(preferences, preferences, features, true)
        }))
        .expect("the policy must contain setter and rollback exceptions")
    }

    fn target_features() -> Retained<NSArray<NSObject>> {
        let target = PrisenaFramePolicyTestFeature::new(Some(FEATURE_KEY));
        NSArray::from_slice(&[&*target])
    }

    fn assert_writes(preferences: &PrisenaFramePolicyTestPreferences, values: &[bool]) {
        let expected: Vec<_> = values
            .iter()
            .map(|value| (FEATURE_KEY.to_owned(), *value))
            .collect();
        assert_eq!(*preferences.ivars().writes.borrow(), expected);
        assert!(preferences.ivars().unrelated.get());
    }

    #[test]
    fn missing_getter_or_setter_never_invokes_either_feature_method() {
        let features = target_features();
        let setter_only = PrisenaFramePolicySetterOnly::alloc().set_ivars(Cell::new(0));
        // Safety: initialize our NSObject subclasses after installing ivars.
        let setter_only: Retained<PrisenaFramePolicySetterOnly> =
            unsafe { msg_send![super(setter_only), init] };
        let getter_only = PrisenaFramePolicyGetterOnly::alloc().set_ivars(Cell::new(0));
        let getter_only: Retained<PrisenaFramePolicyGetterOnly> =
            unsafe { msg_send![super(getter_only), init] };
        assert_eq!(apply(&setter_only, &features), Outcome::Unsupported);
        assert_eq!(apply(&getter_only, &features), Outcome::Unsupported);
        assert_eq!(setter_only.ivars().get(), 0);
        assert_eq!(getter_only.ivars().get(), 0);
    }

    #[test]
    fn absent_nil_and_unrelated_feature_keys_never_write_preferences() {
        let preferences = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::Apply);
        let no_key_selector = NSObject::new();
        let nil_key = PrisenaFramePolicyTestFeature::new(None);
        let unrelated = PrisenaFramePolicyTestFeature::new(Some("UnrelatedWebKitFeature"));
        let features = NSArray::from_slice(&[&*no_key_selector, &*nil_key, &*unrelated]);
        assert_eq!(apply(&preferences, &features), Outcome::Unsupported);
        assert!(preferences.ivars().target.get());
        assert_writes(&preferences, &[]);
    }

    #[test]
    fn successful_request_changes_only_the_matching_feature() {
        let preferences = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::Apply);
        let no_key_selector = NSObject::new();
        let unrelated = PrisenaFramePolicyTestFeature::new(Some("UnrelatedWebKitFeature"));
        let target = PrisenaFramePolicyTestFeature::new(Some(FEATURE_KEY));
        let features = NSArray::from_slice(&[&*no_key_selector, &*unrelated, &*target]);
        assert_eq!(apply(&preferences, &features), Outcome::Applied);
        assert!(!preferences.ivars().target.get());
        assert_writes(&preferences, &[false]);
    }

    #[test]
    fn already_unrestricted_does_not_call_the_setter() {
        let preferences =
            PrisenaFramePolicyTestPreferences::new(false, SetterBehavior::ThrowAfterEveryWrite);
        assert_eq!(
            apply(&preferences, &target_features()),
            Outcome::AlreadyDesired
        );
        assert!(!preferences.ivars().target.get());
        assert_writes(&preferences, &[]);
    }

    #[test]
    fn setter_exception_after_mutation_restores_the_observed_value() {
        let preferences =
            PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::ThrowAfterDisable);
        assert_eq!(apply(&preferences, &target_features()), Outcome::Failed);
        assert!(preferences.ivars().target.get());
        assert_writes(&preferences, &[false, true]);
    }

    #[test]
    fn no_op_setter_fails_readback_without_claiming_success() {
        let preferences = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::NoOp);
        assert_eq!(apply(&preferences, &target_features()), Outcome::Failed);
        assert!(preferences.ivars().target.get());
        assert_writes(&preferences, &[false, true]);
    }

    #[test]
    fn rejected_restore_is_explicitly_unconfirmed() {
        let preferences =
            PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::RefuseRestore);
        assert_eq!(
            apply(&preferences, &target_features()),
            Outcome::RestoreUnconfirmed
        );
        assert!(!preferences.ivars().target.get());
        assert_writes(&preferences, &[false, true]);
    }

    #[test]
    fn exception_during_restore_is_not_reported_as_verified() {
        let preferences =
            PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::ThrowAfterEveryWrite);
        assert_eq!(
            apply(&preferences, &target_features()),
            Outcome::RestoreUnconfirmed
        );
        // The write happened, but the exception prevented verification.
        assert!(preferences.ivars().target.get());
        assert_writes(&preferences, &[false, true]);
    }

    fn apply_request(preferences: &NSObject, defaults: &NSObject, requested: bool) -> Outcome {
        exception::catch(AssertUnwindSafe(|| unsafe {
            apply_to_preferences(preferences, defaults, &target_features(), requested)
        }))
        .expect("policy exceptions are contained")
    }

    #[test]
    fn switching_off_uses_the_fresh_system_default_including_false() {
        for (original, system_default, outcome, writes) in [
            (false, false, Outcome::AlreadyDesired, vec![]),
            (true, false, Outcome::Applied, vec![false]),
            (false, true, Outcome::Applied, vec![true]),
        ] {
            let preferences =
                PrisenaFramePolicyTestPreferences::new(original, SetterBehavior::Apply);
            let defaults =
                PrisenaFramePolicyTestPreferences::new(system_default, SetterBehavior::Apply);
            assert_eq!(apply_request(&preferences, &defaults, false), outcome);
            assert_eq!(preferences.ivars().target.get(), system_default);
            assert_writes(&preferences, &writes);
            assert_writes(&defaults, &[]);
        }
    }

    #[test]
    fn on_off_on_and_inherited_editors_use_one_unmodified_default_source() {
        let preferences = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::Apply);
        let defaults = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::Apply);
        assert_eq!(
            apply_request(&preferences, &defaults, true),
            Outcome::Applied
        );
        // A shared preference is already high; a copied popup can inherit the
        // same false value. Neither becomes the source of the system default.
        assert_eq!(
            apply_request(&preferences, &defaults, true),
            Outcome::AlreadyDesired
        );
        let inherited = PrisenaFramePolicyTestPreferences::new(false, SetterBehavior::Apply);
        assert_eq!(
            apply_request(&inherited, &defaults, false),
            Outcome::Applied
        );
        assert_eq!(
            apply_request(&preferences, &defaults, false),
            Outcome::Applied
        );
        assert_eq!(
            apply_request(&preferences, &defaults, true),
            Outcome::Applied
        );
        assert_writes(&preferences, &[false, true, false]);
        assert_writes(&inherited, &[true]);
        assert_writes(&defaults, &[]);
    }

    #[test]
    fn an_off_request_that_fails_readback_restores_its_prior_false_value() {
        let preferences = PrisenaFramePolicyTestPreferences::new(false, SetterBehavior::NoOp);
        let defaults = PrisenaFramePolicyTestPreferences::new(true, SetterBehavior::Apply);
        assert_eq!(
            apply_request(&preferences, &defaults, false),
            Outcome::Failed
        );
        assert!(!preferences.ivars().target.get());
        assert_writes(&preferences, &[true, false]);
        assert_writes(&defaults, &[]);
    }

    fn request(revision: u64, high_refresh_rate: bool) -> Request {
        Request {
            document_revision: revision,
            high_refresh_rate,
        }
    }

    #[test]
    fn aggregate_readings_follow_live_views_and_the_exact_committed_request() {
        use HighRefreshRateApplication as Status;
        let mut tracker = PolicyTracker::default();
        tracker.initialize(true);
        let current = request(4, true);
        assert_eq!(tracker.snapshot(current), Status::Pending);
        assert!(tracker.accept(current));
        assert_eq!(tracker.snapshot(current), Status::Pending);
        tracker.register("owner");
        tracker.register("editor");
        let owner = tracker.begin("owner").unwrap();
        let editor = tracker.begin("editor").unwrap();
        tracker.finish("owner", owner, Outcome::Applied);
        assert_eq!(tracker.snapshot(current), Status::Pending);
        tracker.finish("editor", editor, Outcome::AlreadyDesired);
        assert_eq!(tracker.snapshot(current), Status::Applied);
        assert_eq!(tracker.snapshot(request(3, true)), Status::Pending);

        tracker.register("warm");
        assert_eq!(tracker.snapshot(current), Status::Pending);
        let warm = tracker.begin("warm").unwrap();
        tracker.finish("warm", warm, Outcome::Unsupported);
        assert_eq!(tracker.snapshot(current), Status::Unavailable);
        let retried = tracker.begin("owner").unwrap();
        tracker.finish("owner", retried, Outcome::RestoreUnconfirmed);
        tracker.register("loading");
        assert_eq!(tracker.snapshot(current), Status::Failed);
        tracker.retire("owner");
        assert_eq!(tracker.snapshot(current), Status::Pending);
        tracker.retire("loading");
        assert_eq!(tracker.snapshot(current), Status::Unavailable);
        tracker.retire("warm");
        assert_eq!(tracker.snapshot(current), Status::Applied);
    }

    #[test]
    fn saved_changes_never_retune_startup_or_let_late_results_hide_restart_required() {
        use HighRefreshRateApplication as Status;
        let mut tracker = PolicyTracker::default();
        tracker.initialize(true);
        tracker.register("owner");
        let first = request(1, true);
        assert!(tracker.accept(first));
        let old = tracker.begin("owner").unwrap();
        let saved_off = request(2, false);
        assert!(tracker.accept(saved_off));
        assert!(tracker.current("owner", old));
        assert!(old.high_refresh_rate);
        tracker.finish("owner", old, Outcome::Applied);
        assert_eq!(tracker.snapshot(saved_off), Status::RestartRequired);
        assert!(!tracker.accept(first));
        assert!(!tracker.accept(request(2, true)));
        assert_eq!(tracker.snapshot(first), Status::Pending);

        // New owners and warm Editors obey the same startup value even though
        // the saved value now requests the opposite policy for the next launch.
        tracker.register("warm");
        let warm = tracker.begin("warm").unwrap();
        assert!(warm.high_refresh_rate);
        tracker.finish("warm", warm, Outcome::AlreadyDesired);
        assert_eq!(tracker.snapshot(saved_off), Status::RestartRequired);

        let saved_back = request(3, true);
        assert!(tracker.accept(saved_back));
        assert_eq!(tracker.snapshot(saved_back), Status::Applied);
        tracker.initialize(false);
        let retry = tracker.begin("owner").unwrap();
        assert!(retry.high_refresh_rate);
        assert!(!tracker.current("owner", old));
        tracker.finish("owner", old, Outcome::Failed);
        tracker.finish("owner", retry, Outcome::Applied);
        assert_eq!(tracker.snapshot(saved_back), Status::Applied);
    }

    #[test]
    fn startup_default_and_saved_on_keep_existing_and_future_views_on_the_default() {
        let mut tracker = PolicyTracker::default();
        tracker.register("owner");
        let saved_on = request(1, true);
        tracker.accept(saved_on);
        assert!(tracker.begin("owner").is_none());
        assert_eq!(
            tracker.snapshot(saved_on),
            HighRefreshRateApplication::Pending
        );
        tracker.initialize(false);
        let owner = tracker.begin("owner").unwrap();
        assert!(!owner.high_refresh_rate);
        tracker.finish("owner", owner, Outcome::AlreadyDesired);
        tracker.register("editor");
        let editor = tracker.begin("editor").unwrap();
        assert!(!editor.high_refresh_rate);
        tracker.finish("editor", editor, Outcome::AlreadyDesired);
        assert_eq!(
            tracker.snapshot(saved_on),
            HighRefreshRateApplication::RestartRequired
        );
    }

    #[test]
    fn closed_and_recreated_labels_never_accept_an_old_window_callback() {
        let mut tracker = PolicyTracker::default();
        tracker.initialize(true);
        let current = request(1, true);
        tracker.accept(current);
        tracker.register("editor");
        let old = tracker.begin("editor").unwrap();
        tracker.retire("editor");
        assert_eq!(
            tracker.snapshot(current),
            HighRefreshRateApplication::Pending
        );
        tracker.register("editor");
        let fresh = tracker.begin("editor").unwrap();
        assert_ne!(old.view, fresh.view);
        assert!(!tracker.current("editor", old));
        tracker.finish("editor", old, Outcome::Failed);
        tracker.finish("editor", fresh, Outcome::Applied);
        assert_eq!(
            tracker.snapshot(current),
            HighRefreshRateApplication::Applied
        );
    }

    #[test]
    fn discarded_callbacks_settle_failed_without_overwriting_a_completed_readback() {
        let state = FramePolicyState::default();
        let current = request(1, true);
        let attempt = state.with(|tracker| {
            tracker.initialize(true);
            tracker.accept(current);
            tracker.register("owner");
            tracker.begin("owner").unwrap()
        });
        let (signal, mut receiver) = oneshot::channel();
        drop(Completion {
            state: state.clone(),
            label: "owner".into(),
            attempt,
            signal: Some(signal),
        });
        assert_eq!(receiver.try_recv(), Ok(()));
        assert_eq!(
            state.with(|tracker| tracker.snapshot(current)),
            HighRefreshRateApplication::Failed
        );
        let retry = state.with(|tracker| tracker.begin("owner").unwrap());
        let completion = Completion {
            state: state.clone(),
            label: "owner".into(),
            attempt: retry,
            signal: None,
        };
        state.with(|tracker| tracker.finish("owner", retry, Outcome::Applied));
        drop(completion);
        assert_eq!(
            state.with(|tracker| tracker.snapshot(current)),
            HighRefreshRateApplication::Applied
        );
    }

    #[tokio::test]
    async fn a_runtime_without_the_policy_plugin_reports_unavailable() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        assert_eq!(
            super::check(app.handle(), 1, true).await,
            (HighRefreshRateApplication::Unavailable, 0)
        );
    }

    #[tokio::test]
    async fn discarded_mock_platform_callbacks_do_not_leave_registered_windows_pending() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let app = mock_builder()
            .plugin(init())
            .build(mock_context(noop_assets()))
            .unwrap();
        initialize(app.handle(), true);
        let _owner = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
            .build()
            .unwrap();
        let state = app.state::<FramePolicyState>();
        assert!(state.with(|tracker| tracker.views.contains_key("main")));
        // MockRuntime deliberately discards with_webview's platform callback.
        assert_eq!(
            super::check(app.handle(), 1, true).await,
            (HighRefreshRateApplication::Failed, 1)
        );
        assert_eq!(
            super::check(app.handle(), 2, false).await,
            (HighRefreshRateApplication::RestartRequired, 2)
        );
    }

    #[test]
    fn readings_of_one_revision_have_independent_monotonic_sequences() {
        let mut tracker = PolicyTracker::default();
        tracker.initialize(true);
        let request = request(3, true);
        tracker.accept(request);
        tracker.register("owner");
        let attempt = tracker.begin("owner").unwrap();
        assert_eq!(
            tracker.read_snapshot(request),
            (HighRefreshRateApplication::Pending, 1)
        );
        tracker.finish("owner", attempt, Outcome::Applied);
        assert_eq!(
            tracker.read_snapshot(request),
            (HighRefreshRateApplication::Applied, 2)
        );
        assert_eq!(
            tracker.read_snapshot(request),
            (HighRefreshRateApplication::Applied, 3)
        );
        let retry = tracker.begin("owner").unwrap();
        tracker.finish("owner", retry, Outcome::Unsupported);
        assert_eq!(
            tracker.read_snapshot(request),
            (HighRefreshRateApplication::Unavailable, 4)
        );
    }

    #[tokio::test]
    async fn settings_reads_cannot_change_policy_for_existing_or_later_editor_windows() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let app = mock_builder()
            .plugin(init())
            .build(mock_context(noop_assets()))
            .unwrap();
        initialize(app.handle(), false);
        let _owner = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
            .build()
            .unwrap();
        assert_eq!(
            super::check(app.handle(), 1, true).await,
            (HighRefreshRateApplication::RestartRequired, 1)
        );
        let _editor = tauri::WebviewWindowBuilder::new(
            &app,
            "prisena-editor-1",
            tauri::WebviewUrl::default(),
        )
        .build()
        .unwrap();
        let state = app.state::<FramePolicyState>();
        state.with(|tracker| {
            assert_eq!(tracker.startup_high_refresh_rate, Some(false));
            for label in ["main", "prisena-editor-1"] {
                assert!(!tracker.views[label].attempt.unwrap().high_refresh_rate);
            }
        });
        // Saving the startup value cancels the pending change. MockRuntime's
        // discarded platform callback remains Failed, rather than a false ACK.
        assert_eq!(
            super::check(app.handle(), 2, false).await,
            (HighRefreshRateApplication::Failed, 2)
        );
        initialize(app.handle(), true);
        assert_eq!(
            state.with(|tracker| tracker.startup_high_refresh_rate),
            Some(false)
        );
    }
}
