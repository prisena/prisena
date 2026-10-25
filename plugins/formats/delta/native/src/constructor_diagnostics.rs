//! Constructor-only ambient diagnostics admission. Neither policy is source,
//! Session, payment or row authority; the actual constructor still authenticates
//! its same original held input and original current Job/P/C before every copy.
use deltalake_core::delta_datafusion::native_layout;

#[derive(Clone, Copy)]
pub(super) enum ConstructorDiagnostics {
    #[cfg(any(test, feature = "test-support"))]
    Legacy,
    CurrentNoSubscriber,
}
impl ConstructorDiagnostics {
    pub(super) fn admitted(self) -> bool {
        match self {
            #[cfg(any(test, feature = "test-support"))]
            Self::Legacy => native_layout::direct_constructor_diagnostics_off(),
            Self::CurrentNoSubscriber => current_no_subscriber(),
        }
    }
    pub(super) fn refusal(self) -> &'static str {
        match self {
            #[cfg(any(test, feature = "test-support"))]
            Self::Legacy => "legacy empty-config V0 diagnostics-off constructor",
            Self::CurrentNoSubscriber => "empty-config V0 current NoSubscriber constructor",
        }
    }
}
fn current_no_subscriber() -> bool {
    // get_default would substitute None during reentry or TLS destruction.
    // The selected tracing-core0.1.36 get_current instead returns None, which
    // this admission rejects. It borrows static/TLS fields and creates no Arc,
    // subscriber, logger, formatting buffer or changed diagnostic configuration.
    native_layout::direct_constructor_trace_filters_off()
        && tracing_core::dispatcher::get_current(|dispatch| {
            dispatch.is::<tracing_core::subscriber::NoSubscriber>()
        })
        .unwrap_or(false)
        && native_layout::direct_constructor_trace_filters_off()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_core::{Event, Metadata, Subscriber, span};

    // An inert foreign subscriber remains inadmissible even when its level
    // hint is OFF. Matching a type or filter name is never enough.
    struct Foreign;
    impl Subscriber for Foreign {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            false
        }
        fn max_level_hint(&self) -> Option<tracing_core::LevelFilter> {
            Some(tracing_core::LevelFilter::OFF)
        }
        fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
            span::Id::from_u64(1)
        }
        fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, _: &Event<'_>) {}
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }

    #[test]
    fn current_no_subscriber_accepts_off_history_but_never_reentrant_or_foreign_dispatch() {
        let none = tracing_core::Dispatch::none();
        tracing_core::dispatcher::with_default(&none, || {
            assert!(!ConstructorDiagnostics::Legacy.admitted());
            assert!(ConstructorDiagnostics::CurrentNoSubscriber.admitted());
            tracing_core::dispatcher::get_default(|_| {
                assert!(!ConstructorDiagnostics::CurrentNoSubscriber.admitted());
            });
        });
        let foreign = tracing_core::Dispatch::new(Foreign);
        tracing_core::dispatcher::with_default(&foreign, || {
            assert!(native_layout::direct_constructor_trace_filters_off());
            assert!(!ConstructorDiagnostics::CurrentNoSubscriber.admitted());
            tracing_core::dispatcher::get_default(|_| {
                assert!(!ConstructorDiagnostics::CurrentNoSubscriber.admitted());
            });
        });
        // Scoped history persists while the genuine None dispatcher is restored.
        assert!(!ConstructorDiagnostics::Legacy.admitted());
        assert!(ConstructorDiagnostics::CurrentNoSubscriber.admitted());
    }
}
