//! Frozen original-API oracle, plus same-grammar measurement/index controls.
use super::*;
#[path = "../checks/index/oracle_corpus.rs"]
mod oracle_corpus;
fn limits() -> JsonLimits {
    JsonLimits {
        max_input_bytes: 1024 * 1024,
        max_depth: 32,
        max_nodes: 32768,
        max_string_bytes: 256 * 1024,
        max_total_string_bytes: 1024 * 1024,
        max_container_items: 8192,
        max_total_container_items: 32768,
        max_number_bytes: 64,
        max_work_steps: 32 * 1024 * 1024,
    }
}
#[test]
fn frozen_original_api_results_counters_offsets_and_checkpoints() {
    let oracle: serde_json::Value =
        serde_json::from_str(include_str!("../checks/index/ORIGINAL_API_ORACLE.json")).unwrap();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut count = 0;
    oracle_corpus::each_case(|bytes| {
        let mut checks = 0;
        let original = preflight(bytes, &limits(), || {
            checks += 1;
            Ok::<_, ()>(())
        });
        oracle_corpus::fingerprint(&mut hash, bytes);
        oracle_corpus::fingerprint(&mut hash, format!("{original:?}").as_bytes());
        oracle_corpus::fingerprint(&mut hash, &(checks as u64).to_le_bytes());
        let measured = measure(bytes, &limits(), || Ok::<_, ()>(()));
        assert_eq!(measured.is_ok(), original.is_ok());
        if let (Ok(m), Ok(o)) = (measured, original) {
            assert_eq!(m.nodes, o.nodes);
            assert_eq!(m.depth, o.depth);
            assert_eq!(m.strings, o.strings);
            assert_eq!(m.string_source_bytes, o.string_source_bytes);
            assert_eq!(m.string_decoded_bytes, o.string_decoded_bytes);
            assert_eq!(m.container_items, o.container_items);
        }
        count += 1;
    });
    assert_eq!(oracle["cases"].as_u64(), Some(count));
    assert_eq!(
        oracle["fnv1a64"].as_str(),
        Some(format!("{hash:016x}").as_str())
    );
}

#[test]
fn original_index_ranges_and_unicode_text_are_exact_and_borrowed() {
    let source =
        " \n{\"key\": [\"𝄞\\u0000\\\"\",false,1e9999],\"unknown\":{\"q\":\"\\\\\"}} \t".as_bytes();
    let indexed = index(source, &limits(), || Ok::<_, ()>(())).unwrap();
    assert!(std::ptr::eq(indexed.bytes(), source));
    for (id, node) in indexed.nodes().iter().enumerate() {
        assert!(node.start < node.end && node.end <= source.len());
        assert!(node.next > id && node.next <= indexed.nodes().len());
        for child in &indexed.nodes()[id + 1..node.next] {
            assert!(child.start >= node.start && child.end <= node.end);
        }
    }
    let id = indexed
        .nodes()
        .iter()
        .position(|n| n.kind == Kind::String)
        .unwrap();
    let token = indexed.text(id).unwrap();
    assert_eq!(token.encoded(), &source[token.range()]);
    let mut bytes = [0; 6];
    assert_eq!(token.copy_into(&mut bytes, || Ok::<_, ()>(())).unwrap(), 6);
    assert_eq!(&bytes, "𝄞\0\"".as_bytes());
    assert_eq!(
        token.copy_into(&mut [0; 5], || Ok::<_, ()>(())),
        Err(JsonError::OutputTooSmall {
            offset: token.range().start,
            required: 6
        })
    );
    let original = [7u8, 3];
    match token.copy_into(&mut bytes, || Err(&original)) {
        Err(JsonError::Interrupted(error)) => assert!(std::ptr::eq(error, &original)),
        other => panic!("{other:?}"),
    }
    assert!(
        indexed
            .nodes()
            .iter()
            .any(|n| &source[n.start..n.end] == b"1e9999")
    );
}
#[test]
fn index_quote_and_complete_two_pass_work_are_admitted_before_construction() {
    let source = br#"{"a":[1,2],"b":{}}"#;
    let mut cap = limits();
    let stats = measure(source, &cap, || Ok::<_, ()>(())).unwrap();
    cap.max_work_steps = 2 * stats.work_steps;
    let indexed = index(source, &cap, || Ok::<_, ()>(())).unwrap();
    assert_eq!(indexed.stats.work_steps, cap.max_work_steps);
    let quote = index_storage_quote::<()>(source.len(), &cap).unwrap();
    assert!(std::mem::size_of_val(indexed.nodes()) <= quote);
    cap.max_work_steps -= 1;
    assert!(matches!(
        index(source, &cap, || Ok::<_, ()>(())),
        Err(JsonError::Limit {
            axis: JsonLimit::WorkSteps,
            ..
        })
    ));
    cap = limits();
    cap.max_input_bytes = 0;
    let mut calls = 0;
    assert!(matches!(
        index(source, &cap, || {
            calls += 1;
            Ok::<_, ()>(())
        }),
        Err(JsonError::Limit {
            axis: JsonLimit::InputBytes,
            offset: 0
        })
    ));
    assert_eq!(calls, 0);
}
