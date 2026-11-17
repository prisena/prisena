//! Shared allocator consumers of the actual Iceberg footer constructors.

mod physical_footer {
    mod boundaries {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        use prisena_format_plugin_contract::grpc_wire::JobState;
        use prisena_plugin_harness::state;
        use prisena_plugin_iceberg::capture_probe::footer_observation::{
            self as observed, Kind, Stage,
        };

        use crate::host_query_tests::plugin_test_support::failure_code;
        use crate::plugin_host_tests::plugin_iceberg::document::complete_capture::ordinary_rows::ordinary_generated::{
            accounts_retired, body, normal, open_normal,
            physical_footer::{
                boundaries::{OBSERVED, attach},
                counters, links, listed, load, value_link,
            },
            released,
        };

        #[test]
        fn all_five_actual_model_constructors_fit_their_own_original_paid_request_families() {
            use crate::host_query_tests::funded_source_fences::local_live_read_context::snapshot_clone_candidate::allocation_trace as trace;
            let _serial = OBSERVED.lock().unwrap();
            #[derive(Default)]
            struct Constructors {
                pending: Option<(Kind, usize)>,
                records: Vec<(Kind, usize, usize, usize)>,
            }
            let source = body(257);
            let (hosted, seen) = normal();
            let (session, _) = open_normal(&hosted, &source, "footer-model-allocator");
            let d = links(&hosted, &session).remove(0);
            let overview = load(&hosted, &session, &d);
            // Every page kind: the data file, its schema, its Row Groups, one Row
            // Group and one Column Chunk.
            let schema = value_link(&overview, "Leaf columns");
            let groups = value_link(&overview, "Row Groups");
            let column = listed(&load(&hosted, &session, &groups), "rowGroup");
            let chunk = listed(&load(&hosted, &session, &column), "columnChunk");
            for descriptor in [&d, &schema, &groups, &column, &chunk] {
                let constructors = Arc::new(Mutex::new(Constructors {
                    pending: None,
                    records: Vec::with_capacity(1024),
                }));
                let records = constructors.clone();
                attach(
                    &seen,
                    Arc::new(move |stage, _view| match stage {
                        Stage::BeforeConstructor { kind, bytes } => {
                            let mut r = records.lock().unwrap();
                            assert!(r.pending.replace((kind, bytes)).is_none());
                            trace::begin_external_constructor();
                        }
                        Stage::AfterConstructor {
                            kind,
                            bytes,
                            accepted,
                        } => {
                            let (requests, actual, overflow) = trace::end_external_constructor();
                            assert!(!overflow, "no truncated allocator evidence");
                            let mut r = records.lock().unwrap();
                            assert_eq!(r.pending.take(), Some((kind, bytes)));
                            assert!(accepted, "actual closed constructor must succeed");
                            assert!(
                                actual <= bytes,
                                "{kind:?} actual requested {actual} exceeds its OWN prior family {bytes}"
                            );
                            r.records.push((kind, bytes, requests, actual));
                        }
                        _ => {}
                    }),
                );
                let page = load(&hosted, &session, descriptor);
                assert_eq!(counters(&page)[1], 0);
                accounts_retired(&seen);
                assert!(observed::is_clear());
                let r = constructors.lock().unwrap();
                assert!(r.pending.is_none());
                for kind in [
                    Kind::Controls,
                    Kind::TypedVec,
                    Kind::Text,
                    Kind::Format,
                    Kind::Map,
                    Kind::Validation,
                    Kind::Box,
                    Kind::Schema,
                ] {
                    assert!(
                        r.records
                            .iter()
                            .any(|(k, _, calls, _)| *k == kind && *calls > 0),
                        "real {kind:?} family missing"
                    );
                }
            }
            released(&hosted, &session, &source);
        }

        #[test]
        fn constructor_observation_panic_disarms_allocator_and_preserves_actual_job_failure() {
            use crate::host_query_tests::funded_source_fences::local_live_read_context::snapshot_clone_candidate::allocation_trace as trace;
            let _serial = OBSERVED.lock().unwrap();
            let source = body(257);
            let (hosted, seen) = normal();
            let (session, _) = open_normal(&hosted, &source, "footer-constructor-observer-unwind");
            let d = links(&hosted, &session).remove(0);
            let stopped = Arc::new(AtomicBool::new(false));
            let ended = stopped.clone();
            attach(
                &seen,
                Arc::new(move |stage, _| match stage {
                    Stage::BeforeConstructor {
                        kind: Kind::Controls,
                        ..
                    } => {
                        trace::begin_external_constructor();
                        panic!("first constructor observation panic");
                    }
                    Stage::AfterConstructor {
                        kind: Kind::Controls,
                        accepted: false,
                        ..
                    } => {
                        let _ = trace::end_external_constructor();
                        // Same-thread re-arm proves cleanup cleared the exact TLS
                        // trace, without relying on later Worker scheduling.
                        trace::begin_external_constructor();
                        let (calls, bytes, fault) = trace::end_external_constructor();
                        assert_eq!((calls, bytes, fault), (0, 0, false));
                        ended.store(true, Ordering::Release);
                        // The original callback panic remains the runtime's cause.
                        panic!("secondary measurement cleanup panic");
                    }
                    _ => {}
                }),
            );
            let terminal = hosted
                .live_read("iceberg.physical.v1", &session, d.load.request.clone())
                .unwrap_err();
            assert_eq!(state(&terminal), JobState::Failed);
            assert_eq!(failure_code(&terminal).as_deref(), Some("adapterPanic"));
            assert!(terminal.result.is_none());
            assert!(stopped.load(Ordering::Acquire));
            accounts_retired(&seen);
            assert!(observed::is_clear());
            // Real same-Session recovery separately proves source/account cleanup;
            // the exact measurement-thread re-arm was already checked in the handler.
            assert_eq!(counters(&load(&hosted, &session, &d))[1], 0);
            accounts_retired(&seen);
            released(&hosted, &session, &source);
        }
    }
}
