//! Actual original requested-Layout/failure/cancel observers share the leaf allocator.
use crate::commit::{Action, Error, Limits, decode, storage_quote};
use crate::commit_fixture_sources::FIXTURES;
use crate::requested_layout::{self, Profile as Seen};
use prisena_json as json;
fn observe(fail: usize, f: impl FnOnce()) -> Seen {
    requested_layout::measure_with_failure(fail, f).1
}
const T: &str = "20240418173551906";
const B:&[u8]=br#"{"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_20240418173551906.parquet"}]},"partitionToReplaceFileIds":{"p":["old"]},"extraMetadata":{"schema":"{\"unknown\":[1,2,3]}"}}"#;
fn bounded(s: Seen, quote: usize) {
    assert_eq!(s.reallocations, 0, "{s:?}");
    assert_eq!(s.live, 0, "{s:?}");
    assert!(s.peak <= quote, "{s:?} > {quote}");
    assert!(s.requested <= quote, "{s:?} > {quote}");
}
#[test]
fn quote_measure_and_every_malformed_measure_prefix_allocate_nothing() {
    let seen = observe(0, || {
        storage_quote::<()>(B.len(), &Limits::default()).unwrap();
        json::measure(B, &Limits::default().json, || Ok::<_, ()>(())).unwrap();
    });
    assert_eq!(seen.requests, 0);
    for end in 0..B.len() {
        let seen = observe(0, || {
            let _ = json::measure(&B[..end], &Limits::default().json, || Ok::<_, ()>(()));
        });
        assert_eq!(seen.requests, 0);
    }
    let seen = observe(0, || {
        let _ = json::measure(br#"{"x":1,"\u0078":2}"#, &Limits::default().json, || {
            Ok::<_, ()>(())
        });
    });
    assert_eq!(seen.requests, 0);
}
#[test]
fn success_uses_three_exact_once_reservations_with_no_reallocations() {
    let quote = storage_quote::<()>(B.len(), &Limits::default()).unwrap();
    let mut requested = 0;
    let seen = observe(0, || {
        let o = decode(B, Action::ReplaceCommit, T, Limits::default(), || {
            Ok::<_, ()>(())
        })
        .unwrap();
        requested = o.requested_bytes;
        drop(o);
    });
    assert_eq!(seen.requests, 3);
    assert_eq!(seen.requested, requested);
    bounded(seen, quote.peak_requested_bytes);
    let mut limits = Limits {
        requested_bytes: requested,
        ..Limits::default()
    };
    let seen = observe(0, || {
        drop(decode(B, Action::ReplaceCommit, T, limits, || Ok::<_, ()>(())).unwrap());
    });
    bounded(seen, requested);
    limits.requested_bytes -= 1;
    let seen = observe(0, || {
        assert!(matches!(
            decode(B, Action::ReplaceCommit, T, limits, || Ok::<_, ()>(())),
            Err(Error::Limit {
                axis: "requested bytes",
                ..
            })
        ));
    });
    bounded(seen, quote.peak_requested_bytes);
}
#[test]
fn every_actual_allocation_failure_prefix_fits_the_prior_quote() {
    let quote = storage_quote::<()>(B.len(), &Limits::default()).unwrap();
    for fail in 1..=3 {
        let seen = observe(fail, || {
            assert!(matches!(
                decode(
                    B,
                    Action::ReplaceCommit,
                    T,
                    Limits::default(),
                    || Ok::<_, ()>(())
                ),
                Err(Error::Allocation { .. })
                    | Err(Error::Json(json::JsonError::Allocation { .. }))
            ));
        });
        assert_eq!(seen.requests, fail);
        bounded(seen, quote.peak_requested_bytes);
    }
}
#[test]
fn every_actual_cancel_prefix_and_semantic_error_drops_original_owners() {
    let quote = storage_quote::<()>(B.len(), &Limits::default()).unwrap();
    let mut calls = 0;
    drop(
        decode(B, Action::ReplaceCommit, T, Limits::default(), || {
            calls += 1;
            Ok::<_, usize>(())
        })
        .unwrap(),
    );
    for stop in 1..=calls {
        let mut at = 0;
        let seen = observe(0, || {
            match decode(B, Action::ReplaceCommit, T, Limits::default(), || {
                at += 1;
                if at == stop { Err(stop) } else { Ok(()) }
            }) {
                Err(Error::Interrupted(e)) | Err(Error::Json(json::JsonError::Interrupted(e))) => {
                    assert_eq!(e, stop)
                }
                _ => panic!("cancel failed"),
            }
        });
        bounded(seen, quote.peak_requested_bytes);
    }
    // Original E storage is borrowed, with identity retained; parser-generated
    // failures carry only fixed fields and original offsets, no source copies.
    let original = [1u8, 2, 3];
    let err = decode(B, Action::ReplaceCommit, T, Limits::default(), || {
        Err(&original)
    })
    .unwrap_err();
    match err {
        Error::Interrupted(e) => assert!(std::ptr::eq(e, &original)),
        _ => panic!(),
    }
    for bad in [br#"{"partitionToWriteStats":{"p":[{"fileId":"f","path":"../outside"}]}}"#.as_slice(),br#"{"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_20240418173551906.parquet","fileSizeInBytes":-1}]}}"#,br#"{"partitionToReplaceFileIds":{"p":["f"]}}"#]{let q=storage_quote::<()>(bad.len(),&Limits::default()).unwrap();let seen=observe(0,||{assert!(decode(bad,Action::Commit,T,Limits::default(),||Ok::<_,()>(())).is_err());});bounded(seen,q.peak_requested_bytes);}
}
#[test]
fn deterministic_original_source_mutations_fit_quote_on_success_and_error() {
    for at in 0..B.len() {
        for b in [b'"', b'\\', b'{', b']', b',', 0, 0xff] {
            let mut input = B.to_vec();
            input[at] = b;
            let q = storage_quote::<()>(input.len(), &Limits::default()).unwrap();
            let seen = observe(0, || {
                drop(decode(
                    &input,
                    Action::ReplaceCommit,
                    T,
                    Limits::default(),
                    || Ok::<_, ()>(()),
                ))
            });
            bounded(seen, q.peak_requested_bytes);
        }
    }
}

#[test]
fn actual_official_source_allocation_and_failure_prefixes_fit_original_quote() {
    for fixture in FIXTURES {
        let bytes = fixture.bytes;
        let action = fixture.action;
        let instant = fixture.instant;
        let quote = storage_quote::<()>(bytes.len(), &Limits::default()).unwrap();
        let seen = observe(0, || {
            drop(
                decode(
                    bytes,
                    action,
                    instant,
                    Limits::default(),
                    || Ok::<_, ()>(()),
                )
                .unwrap(),
            );
        });
        bounded(seen, quote.peak_requested_bytes);
        for fail in 1..=seen.requests {
            let prefix = observe(fail, || {
                assert!(matches!(
                    decode(
                        bytes,
                        action,
                        instant,
                        Limits::default(),
                        || Ok::<_, ()>(())
                    ),
                    Err(Error::Allocation { .. })
                        | Err(Error::Json(json::JsonError::Allocation { .. }))
                ));
            });
            bounded(prefix, quote.peak_requested_bytes);
        }
    }
}

#[test]
fn ambiguous_original_and_escaped_ids_have_bounded_error_and_cancel_prefixes() {
    for id in [r#"f_extra"#, r#"f\u005fextra"#] {
        for action in [Action::Commit, Action::ReplaceCommit] {
            let input = if action == Action::Commit {
                format!(
                    r#"{{"partitionToWriteStats":{{"p":[{{"fileId":"{id}","path":"p/{id}_token_1.parquet"}}]}}}}"#
                )
            } else {
                format!(r#"{{"partitionToReplaceFileIds":{{"p":["{id}"]}}}}"#)
            };
            let quote = storage_quote::<()>(input.len(), &Limits::default()).unwrap();
            let mut calls = 0;
            let seen = observe(0, || {
                let error = decode(input.as_bytes(), action, "1", Limits::default(), || {
                    calls += 1;
                    Ok::<_, ()>(())
                })
                .unwrap_err();
                match error {
                    Error::Shape {
                        field: "fileId basename component",
                        offset,
                    } => assert_eq!(input.as_bytes()[offset], b'"'),
                    other => panic!("{other:?}"),
                }
            });
            assert_eq!(seen.requests, 1);
            bounded(seen, quote.peak_requested_bytes);
            for stop in 1..=calls {
                let mut at = 0;
                let seen = observe(0, || {
                    match decode(input.as_bytes(), action, "1", Limits::default(), || {
                        at += 1;
                        if at == stop { Err(stop) } else { Ok(()) }
                    }) {
                        Err(Error::Interrupted(e))
                        | Err(Error::Json(json::JsonError::Interrupted(e))) => assert_eq!(e, stop),
                        other => panic!("{other:?}"),
                    }
                });
                bounded(seen, quote.peak_requested_bytes);
            }
        }
    }
}
