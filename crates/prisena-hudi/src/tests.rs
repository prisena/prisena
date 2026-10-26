use std::convert::Infallible;
use std::mem::size_of;

use crate::{
    LimitAxis, MAX_DECODED_BYTES, MAX_INPUT_BYTES, MAX_KEY_BYTES, MAX_OCCURRENCES, MAX_VALUE_BYTES,
    PropertiesError, PropertiesInspection, PropertiesLimits, PropertyOccurrence,
    inspect_properties, properties_storage_quote,
};

mod requested_layout {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    #[derive(Clone, Copy, Default, Debug)]
    pub(super) struct Profile {
        enabled: bool,
        pub live: usize,
        pub peak: usize,
        pub requests: usize,
        pub reallocations: usize,
    }

    thread_local! {
        static PROFILE: Cell<Profile> = const { Cell::new(Profile {
            enabled: false, live: 0, peak: 0, requests: 0, reallocations: 0,
        }) };
    }

    fn allocated(bytes: usize) {
        let _ = PROFILE.try_with(|state| {
            let mut profile = state.get();
            if profile.enabled {
                profile.live = profile.live.saturating_add(bytes);
                profile.peak = profile.peak.max(profile.live);
                profile.requests = profile.requests.saturating_add(1);
                state.set(profile);
            }
        });
    }

    fn released(bytes: usize) {
        let _ = PROFILE.try_with(|state| {
            let mut profile = state.get();
            if profile.enabled {
                profile.live = profile.live.checked_sub(bytes).unwrap_or(usize::MAX);
                state.set(profile);
            }
        });
    }

    struct ObservedSystem;

    // This test-only observer records the System allocator's requested Layout
    // sizes. It never allocates, logs or changes returned pointers/Layouts.
    unsafe impl GlobalAlloc for ObservedSystem {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc(layout) };
            if !pointer.is_null() {
                allocated(layout.size());
            }
            pointer
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            released(layout.size());
            unsafe { System.dealloc(pointer, layout) };
        }

        unsafe fn realloc(&self, pointer: *mut u8, old: Layout, size: usize) -> *mut u8 {
            let replacement = unsafe { System.realloc(pointer, old, size) };
            if !replacement.is_null() {
                let _ = PROFILE.try_with(|state| {
                    let mut profile = state.get();
                    if profile.enabled {
                        profile.reallocations = profile.reallocations.saturating_add(1);
                        state.set(profile);
                    }
                });
                released(old.size());
                allocated(size);
            }
            replacement
        }
    }

    #[global_allocator]
    static ALLOCATOR: ObservedSystem = ObservedSystem;

    pub(super) fn measure<T>(action: impl FnOnce() -> T) -> (T, Profile) {
        PROFILE.with(|state| {
            assert!(
                !state.get().enabled,
                "requested-Layout observers cannot nest"
            );
            state.set(Profile {
                enabled: true,
                ..Profile::default()
            });
        });
        let value = action();
        let profile = PROFILE.with(|state| state.replace(Profile::default()));
        (value, profile)
    }
}

fn parse(bytes: &[u8]) -> Result<PropertiesInspection, PropertiesError<Infallible>> {
    inspect_properties(bytes, &PropertiesLimits::default(), || Ok(()))
}

fn pairs(inspection: &PropertiesInspection) -> Vec<(&str, &str)> {
    inspection
        .occurrences()
        .iter()
        .map(|entry| (entry.key(), entry.value()))
        .collect()
}

fn requests_within_quote(source: &[u8], limits: &PropertiesLimits) {
    let quote = properties_storage_quote(source.len(), limits).unwrap();
    let (decoded, observed) = requested_layout::measure(|| {
        let result = inspect_properties(source, limits, || Ok::<_, Infallible>(()));
        let decoded = result
            .as_ref()
            .ok()
            .map(|parsed| parsed.stats().decoded_bytes);
        drop(result);
        decoded
    });
    assert_eq!(observed.live, 0);
    assert_eq!(observed.reallocations, 0);
    assert!(
        observed.peak + quote.inspection_shell_bytes <= quote.peak_requested_bytes,
        "observed requested peak {observed:?} exceeds quote {quote:?}"
    );
    if let Some(decoded) = decoded {
        assert!(decoded <= quote.decoded_strings_bytes);
    }
}

#[test]
fn storage_quote_uses_actual_private_slot_layouts_and_checked_source_families() {
    let limits = PropertiesLimits::default();
    for input_bytes in [
        0,
        1,
        MAX_OCCURRENCES - 1,
        MAX_OCCURRENCES,
        MAX_OCCURRENCES + 1,
        MAX_INPUT_BYTES,
    ] {
        let quote = properties_storage_quote(input_bytes, &limits).unwrap();
        assert_eq!(
            quote.logical_scratch_bytes,
            input_bytes * size_of::<crate::properties::SourceByte>()
        );
        assert_eq!(
            quote.occurrence_slots_bytes,
            input_bytes.min(limits.max_occurrences) * size_of::<PropertyOccurrence>()
        );
        assert_eq!(
            quote.decoded_strings_bytes,
            (2 * input_bytes).min(limits.max_decoded_bytes)
        );
        assert_eq!(
            quote.inspection_shell_bytes,
            size_of::<PropertiesInspection>()
        );
        assert_eq!(
            quote.peak_requested_bytes,
            quote.logical_scratch_bytes
                + quote.occurrence_slots_bytes
                + quote.decoded_strings_bytes
                + quote.inspection_shell_bytes
        );
    }
    let narrow = PropertiesLimits {
        max_occurrences: 1,
        max_decoded_bytes: 3,
        ..limits
    };
    let quote = properties_storage_quote(2, &narrow).unwrap();
    assert_eq!(
        quote.occurrence_slots_bytes,
        size_of::<PropertyOccurrence>()
    );
    assert_eq!(quote.decoded_strings_bytes, 3);
}

#[test]
fn storage_quote_is_allocation_free_for_zero_narrow_invalid_and_overflowing_inputs() {
    let limits = PropertiesLimits::default();
    let (_, observed) = requested_layout::measure(|| {
        let zero = PropertiesLimits {
            max_input_bytes: 0,
            max_occurrences: 0,
            max_key_bytes: 0,
            max_value_bytes: 0,
            max_decoded_bytes: 0,
            max_work_steps: 0,
        };
        let quote = properties_storage_quote(0, &zero).unwrap();
        assert_eq!(quote.logical_scratch_bytes, 0);
        assert_eq!(quote.occurrence_slots_bytes, 0);
        assert_eq!(quote.decoded_strings_bytes, 0);
        assert_eq!(
            quote.peak_requested_bytes,
            size_of::<PropertiesInspection>()
        );
        assert_eq!(
            properties_storage_quote(1, &zero).unwrap_err(),
            PropertiesError::Limit(LimitAxis::InputBytes)
        );
        assert_eq!(
            properties_storage_quote(MAX_INPUT_BYTES + 1, &limits).unwrap_err(),
            PropertiesError::Limit(LimitAxis::InputBytes)
        );
        assert_eq!(
            properties_storage_quote(usize::MAX, &limits).unwrap_err(),
            PropertiesError::Limit(LimitAxis::InputBytes)
        );
        let invalid = PropertiesLimits {
            max_input_bytes: usize::MAX,
            ..limits
        };
        assert_eq!(
            properties_storage_quote(usize::MAX, &invalid).unwrap_err(),
            PropertiesError::InvalidLimits
        );
        let invalid = PropertiesLimits {
            max_work_steps: u64::MAX,
            ..limits
        };
        assert_eq!(
            properties_storage_quote(0, &invalid).unwrap_err(),
            PropertiesError::InvalidLimits
        );
        let quote = properties_storage_quote(
            2,
            &PropertiesLimits {
                max_occurrences: 0,
                max_decoded_bytes: 0,
                ..limits
            },
        )
        .unwrap();
        assert_eq!(quote.occurrence_slots_bytes, 0);
        assert_eq!(quote.decoded_strings_bytes, 0);
    });
    assert_eq!(observed.requests, 0);
    assert_eq!(observed.reallocations, 0);
}

#[test]
fn requested_layout_peaks_and_error_prefixes_stay_under_the_prior_quote_without_growth() {
    let limits = PropertiesLimits::default();
    let mut occurrence = vec![b'='];
    occurrence.extend(std::iter::repeat_n(0xff, MAX_VALUE_BYTES / 2));
    occurrence.push(b'\n');
    let mut source = occurrence.repeat(MAX_DECODED_BYTES / MAX_VALUE_BYTES);
    requests_within_quote(&source, &limits);
    source.extend_from_slice(b"=x\n");
    requests_within_quote(&source, &limits);
    source.truncate(occurrence.len() * 2);
    source.extend_from_slice(b"malformed=\\u12x4");
    requests_within_quote(&source, &limits);
    requests_within_quote(b"", &limits);
    requests_within_quote(&vec![b'#'; MAX_INPUT_BYTES], &limits);
    requests_within_quote(&b"=\n".repeat(MAX_OCCURRENCES + 1), &limits);
    requests_within_quote(
        b"a=b\nc=d\n",
        &PropertiesLimits {
            max_work_steps: 12,
            ..limits
        },
    );
    requests_within_quote(
        b"a=b\nc=d\n",
        &PropertiesLimits {
            max_occurrences: 0,
            ..limits
        },
    );
    requests_within_quote(
        b"a=b\nc=d\n",
        &PropertiesLimits {
            max_decoded_bytes: 0,
            ..limits
        },
    );
}

#[test]
fn separators_whitespace_comments_and_unterminated_lines_follow_properties_grammar() {
    let source = b" \t\x0c# ignored\\\n! another\r\n\t\x0c\r\nTruth = Beauty\r Truth:Beauty\nTruth \t\x0c : Beauty\ncheeses\n=empty key\n : \nlast=value  ";
    let parsed = parse(source).unwrap();
    assert_eq!(
        pairs(&parsed),
        vec![
            ("Truth", "Beauty"),
            ("Truth", "Beauty"),
            ("Truth", "Beauty"),
            ("cheeses", ""),
            ("", "empty key"),
            ("", ""),
            ("last", "value  "),
        ]
    );
    assert_eq!(parsed.get("Truth"), Some("Beauty"));
    assert_eq!(parsed.get(""), Some(""));
    assert_eq!(parsed.get("missing"), None);
}

#[test]
fn escapes_are_decoded_after_key_and_value_boundaries_are_selected() {
    let source = br#"a\ b\:\== \ leading\tvalue\n\r\f\z\b\123\"\'\\
\u003d\u0020\u003a=unicode separators remain in key
value=\u005cu0041
"#;
    let parsed = parse(source).unwrap();
    assert_eq!(
        pairs(&parsed),
        vec![
            ("a b:=", " leading\tvalue\n\r\x0czb123\"'\\"),
            ("= :", "unicode separators remain in key"),
            ("value", "\\u0041"),
        ]
    );
}

#[test]
fn latin1_bytes_and_unicode_scalars_keep_java_inputstream_meaning() {
    let parsed = parse(b"caf\xe9=\xff\x80\x00\nemoji=\\uD83D\\uDE00\nutf8=\xc3\xa9\n").unwrap();
    assert_eq!(
        pairs(&parsed),
        vec![
            ("caf\u{e9}", "\u{ff}\u{80}\0"),
            ("emoji", "😀"),
            ("utf8", "Ã©"),
        ]
    );
    assert_eq!(
        parsed.stats().decoded_bytes,
        parsed
            .occurrences()
            .iter()
            .map(|entry| entry.key().len() + entry.value().len())
            .sum()
    );
}

#[test]
fn continuation_uses_odd_backslash_parity_and_skips_only_java_whitespace() {
    let source = b"a=one\\\r\n \t\x0ctwo\\\n#data\nb=even\\\\\nc=odd\\\\\\\n three\nd=blank\\\n \t\nnext=value\n";
    let parsed = parse(source).unwrap();
    assert_eq!(
        pairs(&parsed),
        vec![
            ("a", "onetwo#data"),
            ("b", "even\\"),
            ("c", "odd\\three"),
            ("d", "blank"),
            ("next", "value"),
        ]
    );
    assert_eq!(parse(b"x=\\\n\xa0z").unwrap().get("x"), Some("\u{a0}z"));
}

#[test]
fn empty_continuations_and_final_backslash_match_java_line_reader_behavior() {
    for source in [b"\\".as_slice(), b"\\\n", b"\\\r"] {
        assert_eq!(pairs(&parse(source).unwrap()), vec![("", "")]);
    }
    for source in [
        b"\\\n ".as_slice(),
        b"\\\n\n",
        b"\\\r\n",
        b"\\\n# ignored\n",
    ] {
        assert!(parse(source).unwrap().occurrences().is_empty());
    }
    assert_eq!(
        pairs(&parse(b"\\\n! comment\nkey=value").unwrap()),
        vec![("key", "value")]
    );
    assert_eq!(pairs(&parse(b"a=\\").unwrap()), vec![("a", "")]);
    assert_eq!(pairs(&parse(b"a=\\\n").unwrap()), vec![("a", "")]);
}

#[test]
fn duplicates_are_preserved_in_source_order_with_decoded_last_value_lookup() {
    let parsed = parse(b"key=first\n\\u006bey=second\nk\\ey:third\nkey=\n").unwrap();
    assert_eq!(
        pairs(&parsed),
        vec![
            ("key", "first"),
            ("key", "second"),
            ("key", "third"),
            ("key", "")
        ]
    );
    assert_eq!(parsed.get("key"), Some(""));
    assert_eq!(parsed.stats().occurrences, 4);
    assert_eq!(parsed.stats().decoded_bytes, 28);
}

#[test]
fn source_ranges_enclose_original_continuations_and_exclude_final_terminators() {
    let source = b"#ignored\r\n  a=one\\\r\n\ttwo\r\nb:three\n\\\n!comment\n c=d";
    let parsed = parse(source).unwrap();
    let raw: Vec<_> = parsed
        .occurrences()
        .iter()
        .map(|entry| &source[entry.source_range()])
        .collect();
    assert_eq!(
        raw,
        vec![b"  a=one\\\r\n\ttwo".as_slice(), b"b:three", b" c=d"]
    );
    let mut previous_end = 0;
    for entry in parsed.occurrences() {
        let range = entry.source_range();
        assert!(range.start >= previous_end && range.end <= source.len());
        previous_end = range.end;
    }
}

#[test]
fn malformed_unicode_reports_original_source_backslash_without_source_excerpt() {
    for source in [
        b"a=\\u".as_slice(),
        b"a=\\u123",
        b"a=\\uu1234",
        b"a=\\u12x4",
    ] {
        assert_eq!(
            parse(source).unwrap_err(),
            PropertiesError::MalformedUnicode { offset: 2 }
        );
    }
    assert_eq!(
        parse(b"key=\\u12\\\r\n 3x").unwrap_err(),
        PropertiesError::MalformedUnicode { offset: 4 }
    );
    // Escapes inside ignored comments are not decoded.
    assert!(
        parse(b"#\\uBAD\n!\\uD800\n")
            .unwrap()
            .occurrences()
            .is_empty()
    );
}

#[test]
fn unpaired_surrogates_are_explicitly_refused_in_keys_and_values() {
    for source in [
        b"a=\\uD800".as_slice(),
        b"a=\\uDC00",
        b"a=\\uD800x",
        b"a=\\uD800\\uD800",
    ] {
        assert_eq!(
            parse(source).unwrap_err(),
            PropertiesError::UnpairedSurrogate { offset: 2 }
        );
    }
    assert_eq!(
        parse(b"\\uDFFF=value").unwrap_err(),
        PropertiesError::UnpairedSurrogate { offset: 0 }
    );
    assert_eq!(parse(b"a=\\uD83D\\\n\\uDE00").unwrap().get("a"), Some("😀"));
    assert_eq!(
        parse(b"a=\\uD800\\u12x4").unwrap_err(),
        PropertiesError::MalformedUnicode { offset: 8 }
    );
}

#[test]
fn malformed_unicode_in_the_same_occurrence_precedes_the_surrogate_policy() {
    for source in [
        b"a=\\uD800x\\u12x4".as_slice(),
        b"\\uD800=\\u12x4",
        b"a=\\uD800\\uD800\\u12x4",
    ] {
        assert!(matches!(
            parse(source),
            Err(PropertiesError::MalformedUnicode { .. })
        ));
    }
    // A completed unpaired occurrence refuses before a later malformed one,
    // and a later duplicate never hides that earlier refusal.
    for source in [b"a=\\uD800\nb=\\u12x4".as_slice(), b"a=\\uD800\na=valid"] {
        assert_eq!(
            parse(source).unwrap_err(),
            PropertiesError::UnpairedSurrogate { offset: 2 }
        );
    }
}

#[test]
fn input_and_occurrence_fixed_ceilings_accept_exact_boundaries() {
    let comment = vec![b'#'; MAX_INPUT_BYTES];
    assert!(parse(&comment).unwrap().occurrences().is_empty());
    let mut over = comment;
    over.push(b'#');
    assert_eq!(
        parse(&over).unwrap_err(),
        PropertiesError::Limit(LimitAxis::InputBytes)
    );
    let source = b"=\n".repeat(MAX_OCCURRENCES);
    assert_eq!(parse(&source).unwrap().occurrences().len(), MAX_OCCURRENCES);
    let mut over = source;
    over.extend_from_slice(b"=\n");
    assert_eq!(
        parse(&over).unwrap_err(),
        PropertiesError::Limit(LimitAxis::Occurrences)
    );
}

#[test]
fn decoded_utf8_key_and_value_ceilings_accept_exact_boundaries() {
    let mut source = vec![0xff; MAX_KEY_BYTES / 2];
    source.push(b'=');
    source.extend(std::iter::repeat_n(0xff, MAX_VALUE_BYTES / 2));
    let parsed = parse(&source).unwrap();
    assert_eq!(parsed.occurrences()[0].key().len(), MAX_KEY_BYTES);
    assert_eq!(parsed.occurrences()[0].value().len(), MAX_VALUE_BYTES);
    let mut key_over = source.clone();
    key_over.insert(0, b'a');
    assert_eq!(
        parse(&key_over).unwrap_err(),
        PropertiesError::Limit(LimitAxis::KeyBytes)
    );
    source.push(b'a');
    assert_eq!(
        parse(&source).unwrap_err(),
        PropertiesError::Limit(LimitAxis::ValueBytes)
    );
}

#[test]
fn total_decoded_ceiling_counts_all_overwritten_values_before_allocation() {
    let mut occurrence = vec![b'='];
    occurrence.extend(std::iter::repeat_n(0xff, MAX_VALUE_BYTES / 2));
    occurrence.push(b'\n');
    let mut source = occurrence.repeat(MAX_DECODED_BYTES / MAX_VALUE_BYTES);
    assert_eq!(
        parse(&source).unwrap().stats().decoded_bytes,
        MAX_DECODED_BYTES
    );
    source.extend_from_slice(b"=\n");
    assert_eq!(
        parse(&source).unwrap().stats().decoded_bytes,
        MAX_DECODED_BYTES
    );
    source.extend_from_slice(b"=x\n");
    assert_eq!(
        parse(&source).unwrap_err(),
        PropertiesError::Limit(LimitAxis::DecodedBytes)
    );
}

#[test]
fn narrowed_limits_include_zero_and_reject_widened_policy() {
    let defaults = PropertiesLimits::default();
    let cases = [
        (
            PropertiesLimits {
                max_input_bytes: 2,
                ..defaults
            },
            LimitAxis::InputBytes,
        ),
        (
            PropertiesLimits {
                max_occurrences: 0,
                ..defaults
            },
            LimitAxis::Occurrences,
        ),
        (
            PropertiesLimits {
                max_key_bytes: 0,
                ..defaults
            },
            LimitAxis::KeyBytes,
        ),
        (
            PropertiesLimits {
                max_value_bytes: 0,
                ..defaults
            },
            LimitAxis::ValueBytes,
        ),
        (
            PropertiesLimits {
                max_decoded_bytes: 1,
                ..defaults
            },
            LimitAxis::DecodedBytes,
        ),
        (
            PropertiesLimits {
                max_work_steps: 0,
                ..defaults
            },
            LimitAxis::WorkSteps,
        ),
    ];
    for (limits, axis) in cases {
        assert_eq!(
            inspect_properties(b"a=b", &limits, || Ok::<_, Infallible>(())).unwrap_err(),
            PropertiesError::Limit(axis)
        );
    }
    let zero = PropertiesLimits {
        max_input_bytes: 0,
        max_occurrences: 0,
        max_key_bytes: 0,
        max_value_bytes: 0,
        max_decoded_bytes: 0,
        max_work_steps: 0,
    };
    assert!(
        inspect_properties(b"", &zero, || Ok::<_, Infallible>(()))
            .unwrap()
            .occurrences()
            .is_empty()
    );
    let widened = [
        PropertiesLimits {
            max_input_bytes: defaults.max_input_bytes + 1,
            ..defaults
        },
        PropertiesLimits {
            max_occurrences: defaults.max_occurrences + 1,
            ..defaults
        },
        PropertiesLimits {
            max_key_bytes: defaults.max_key_bytes + 1,
            ..defaults
        },
        PropertiesLimits {
            max_value_bytes: defaults.max_value_bytes + 1,
            ..defaults
        },
        PropertiesLimits {
            max_decoded_bytes: defaults.max_decoded_bytes + 1,
            ..defaults
        },
        PropertiesLimits {
            max_work_steps: defaults.max_work_steps + 1,
            ..defaults
        },
    ];
    for limits in widened {
        assert_eq!(
            inspect_properties(b"", &limits, || Ok::<_, Infallible>(())).unwrap_err(),
            PropertiesError::InvalidLimits
        );
    }
}

#[test]
fn work_budget_has_an_exact_reproducible_boundary() {
    let source = b"key=\\uD83D\\uDE00\\\r\n value\nkey=last\n";
    let spent = parse(source).unwrap().stats().work_steps;
    let mut limits = PropertiesLimits {
        max_work_steps: spent,
        ..PropertiesLimits::default()
    };
    assert!(inspect_properties(source, &limits, || Ok::<_, Infallible>(())).is_ok());
    limits.max_work_steps -= 1;
    assert_eq!(
        inspect_properties(source, &limits, || Ok::<_, Infallible>(())).unwrap_err(),
        PropertiesError::Limit(LimitAxis::WorkSteps)
    );
}

#[test]
fn checkpoints_preserve_original_non_clone_error_and_cover_comments_and_final_success() {
    #[derive(Debug, Eq, PartialEq)]
    struct Stop(Box<u64>);
    let mut failure = Some(Stop(Box::new(42)));
    let pointer = failure.as_ref().unwrap().0.as_ref() as *const u64;
    let mut calls = 0;
    let error = inspect_properties(&vec![b'#'; 1024], &PropertiesLimits::default(), || {
        calls += 1;
        if calls == 2 {
            Err(failure.take().unwrap())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    let PropertiesError::Interrupted(Stop(original)) = error else {
        panic!("lost caller error")
    };
    assert_eq!(original.as_ref() as *const u64, pointer);
    let mut calls = 0;
    let error = inspect_properties(b"a=b", &PropertiesLimits::default(), || {
        calls += 1;
        if calls == 2 { Err(17) } else { Ok(()) }
    })
    .unwrap_err();
    assert_eq!(error, PropertiesError::Interrupted(17));
    let error = inspect_properties(
        &vec![0; MAX_INPUT_BYTES + 1],
        &PropertiesLimits::default(),
        || Err(9),
    )
    .unwrap_err();
    assert_eq!(error, PropertiesError::Interrupted(9));
}

#[test]
fn decoded_evidence_is_immutable_and_survives_caller_source_changes() {
    let mut source = b"key=value\nkey=last".to_vec();
    let parsed = parse(&source).unwrap();
    source.fill(b'!');
    assert_eq!(pairs(&parsed), vec![("key", "value"), ("key", "last")]);
    assert_eq!(parsed.get("key"), Some("last"));
    let retained = parsed.retained_storage_bytes().unwrap();
    assert!(
        retained
            >= size_of::<PropertiesInspection>()
                + 2 * size_of::<PropertyOccurrence>()
                + parsed.stats().decoded_bytes
    );
}

#[test]
fn deterministic_mutations_never_panic_or_publish_out_of_bounds_ranges_or_stats() {
    let original = br#"#header
hoodie.table.name=table
schema={\"type\"\:\"record\"}\\
continued=\uD83D\uDE00
name\ with\ spaces: value
"#;
    for position in 0..original.len() {
        for replacement in 0..=u8::MAX {
            let mut source = original.to_vec();
            source[position] = replacement;
            requests_within_quote(&source, &PropertiesLimits::default());
            if let Ok(parsed) = parse(&source) {
                assert!(parsed.stats().occurrences <= MAX_OCCURRENCES);
                assert!(parsed.stats().decoded_bytes <= MAX_DECODED_BYTES);
                for occurrence in parsed.occurrences() {
                    let range = occurrence.source_range();
                    assert!(range.start <= range.end && range.end <= source.len());
                    assert!(occurrence.key().len() <= MAX_KEY_BYTES);
                    assert!(occurrence.value().len() <= MAX_VALUE_BYTES);
                }
            }
        }
    }
}
