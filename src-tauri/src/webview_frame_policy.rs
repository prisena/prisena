//! Opt-in, debug-only experiment with WebKit's page update preference.
//!
//! This module and its private selectors are absent from release builds. It
//! requests a policy, not a refresh rate: only measurements in a visible
//! WKWebView can establish the resulting rAF cadence.

use std::{ffi::OsStr, panic::AssertUnwindSafe};

use objc2::{ClassType, MainThreadMarker, exception, msg_send, rc::Retained, sel};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_web_kit::{WKPreferences, WKWebView};
use tauri::{Runtime, plugin::TauriPlugin};

const ENVIRONMENT_KEY: &str = "PRISENA_EXPERIMENTAL_HIGH_REFRESH";
const FEATURE_KEY: &str = "PreferPageRenderingUpdatesNear60FPSEnabled";

fn enabled(value: Option<&OsStr>) -> bool {
    value == Some(OsStr::new("1"))
}

/// Runs for every real WebView, including owners created by async commands and
/// WebKit-supplied popup configurations. Tauri dispatches with_webview onto the
/// main thread; MockRuntime never supplies a platform WebView.
pub(crate) fn init<R: Runtime>() -> TauriPlugin<R> {
    let requested = enabled(std::env::var_os(ENVIRONMENT_KEY).as_deref());
    tauri::plugin::Builder::new("experimental-high-refresh")
        .on_webview_ready(move |webview| {
            if !requested {
                return;
            }
            if webview
                .with_webview(|platform| {
                    let outcome =
                        if MainThreadMarker::new().is_some() && !platform.inner().is_null() {
                            // Safety: Tauri owns this WKWebView for this main-thread
                            // callback. Access its existing, live preferences; replacing
                            // preferences on configuration()'s copy would have no effect.
                            exception::catch(AssertUnwindSafe(|| unsafe {
                                let view = &*platform.inner().cast::<WKWebView>();
                                let preferences = view.configuration().preferences();
                                let class = WKPreferences::class();
                                let supported: bool =
                                    msg_send![class, respondsToSelector: sel!(_features)];
                                if !supported {
                                    return Outcome::Unsupported;
                                }
                                let features: Option<Retained<NSArray<NSObject>>> =
                                    msg_send![class, _features];
                                match features {
                                    Some(features) => apply_to_preferences(&preferences, &features),
                                    None => Outcome::Unsupported,
                                }
                            }))
                            .unwrap_or(Outcome::Failed)
                        } else {
                            Outcome::Unsupported
                        };
                    report(outcome);
                })
                .is_err()
            {
                report(Outcome::Failed);
            }
        })
        .build()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Applied,
    AlreadyUnrestricted,
    Unsupported,
    Failed,
    RestoreUnconfirmed,
}

fn report(outcome: Outcome) {
    let description = match outcome {
        Outcome::Applied => "60 Hz preference disabled; measure rAF cadence to verify",
        Outcome::AlreadyUnrestricted => "60 Hz preference already disabled; no change",
        Outcome::Unsupported => "preference unavailable; no change",
        Outcome::Failed => "request failed; preference unchanged or restored",
        Outcome::RestoreUnconfirmed => {
            "request failed and restoration unconfirmed; restart without the experiment"
        }
    };
    eprintln!("prisena experimental high refresh: {description}");
}

/// Safety: objects follow WKPreferencesPrivate.h and _WKFeature.h signatures.
/// The caller owns live preferences/features on the main thread and catches
/// Objective-C exceptions raised during feature discovery.
unsafe fn apply_to_preferences(preferences: &NSObject, features: &NSArray<NSObject>) -> Outcome {
    if !preferences.respondsToSelector(sel!(_isEnabledForFeature:))
        || !preferences.respondsToSelector(sel!(_setEnabled:forFeature:))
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
        let was_enabled: bool = unsafe { msg_send![preferences, _isEnabledForFeature: &*feature] };
        if !was_enabled {
            return Outcome::AlreadyUnrestricted;
        }
        // A setter can throw after changing its value. Restore the observed
        // original value on either an exception or a failed readback, and
        // explicitly report when that best-effort rollback cannot be verified.
        let changed = exception::catch(AssertUnwindSafe(|| unsafe {
            let _: () = msg_send![preferences, _setEnabled: false, forFeature: &*feature];
            let still_enabled: bool = msg_send![preferences, _isEnabledForFeature: &*feature];
            !still_enabled
        }));
        if matches!(changed, Ok(true)) {
            return Outcome::Applied;
        }
        let restored = exception::catch(AssertUnwindSafe(|| unsafe {
            let _: () = msg_send![preferences, _setEnabled: was_enabled, forFeature: &*feature];
            let current: bool = msg_send![preferences, _isEnabledForFeature: &*feature];
            current == was_enabled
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
            apply_to_preferences(preferences, features)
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
    fn experiment_requires_exact_opt_in_without_mutating_process_environment() {
        assert!(enabled(Some(OsStr::new("1"))));
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("true"),
            Some(" 1"),
            Some("1 "),
        ] {
            assert!(!enabled(value.map(OsStr::new)));
        }
        use std::os::unix::ffi::OsStrExt;
        assert!(!enabled(Some(OsStr::from_bytes(&[0xff]))));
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
            Outcome::AlreadyUnrestricted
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
}
