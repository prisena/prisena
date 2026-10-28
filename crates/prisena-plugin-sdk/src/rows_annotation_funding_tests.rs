//! Fixtures both funded encoders' tests share, and the price of a header's
//! copies and validation scratch against measured requests.
use super::*;
use prisena_model::document::{DocumentRowsUnavailable, OperationRef};

/// A map of one entry that keeps room for 4096: a clone would keep its
/// table, which no quote can see, so the header rebuilds it.
pub(crate) fn spare_capacity_request() -> serde_json::Value {
    let mut map = serde_json::Map::with_capacity(4096);
    map.insert("file".into(), 2.into());
    serde_json::Value::Object(map)
}
/// A deferred page a row's file opens, with a six-field request map.
fn file_page(file: u64) -> PageDescriptor {
    PageDescriptor {
        id: format!("held-data-{file}-file"),
        title: format!("part-{file}.parquet"),
        icon: Some("tableDataFile".into()),
        kind: Some("Data file".into()),
        breadcrumbs: vec![Breadcrumb::with_icon("Files", "tableDataFile")],
        load: OperationRef::with_request(
            "hudi.physical",
            serde_json::json!({
                "file": file, "section": "file", "offset": 0,
                "rowGroup": null, "column": null, "revision": "rev-1234",
            }),
        ),
    }
}
/// Two annotations of `rows` values: each row's file, with the pages of
/// three files (the last one's request keeps spare capacity), and every
/// other row's slice, with no pages.
pub(crate) fn annotations(rows: usize) -> Vec<DocumentRowsAnnotation> {
    let mut targets = (0..3)
        .map(|file| DocumentRowsAnnotationTarget {
            value: file,
            page: file_page(file),
        })
        .collect::<Vec<_>>();
    targets[2].page.load.request = spare_capacity_request();
    vec![
        DocumentRowsAnnotation {
            id: "file".into(),
            label: "Data file".into(),
            icon: Some("tableDataFile".into()),
            values: (0..rows).map(|row| Some(row as u64 % 3)).collect(),
            targets,
        },
        DocumentRowsAnnotation {
            id: "slice".into(),
            label: "File slice".into(),
            icon: None,
            values: (0..rows).map(|row| (row % 2 == 0).then_some(7)).collect(),
            targets: Vec::new(),
        },
    ]
}
/// A file slice's scope, outermost first.
pub(crate) fn scope() -> Vec<Breadcrumb> {
    vec![
        Breadcrumb::with_icon("Partition 2024/04/18", "partition"),
        Breadcrumb::with_icon("File group a079bdb3", "tableDataFile"),
        Breadcrumb::new("Slice 20240418173551906"),
    ]
}
/// Each window past the model's caps, built from `base` with one fault: too
/// many crumbs or annotations, a repeated annotation id or target, too many
/// values, a value or target the header cannot state, too many targets, a
/// target request that is not an object or is too long, or an unavailable
/// record.
pub(crate) fn past_the_caps(
    base: impl Fn() -> RowsWindow<'static>,
    check: impl Fn(&RowsWindow<'_>),
) {
    let crumbs = (0..=MAX_BREADCRUMBS)
        .map(|n| Breadcrumb::new(format!("Level {n}")))
        .collect::<Vec<_>>();
    let many = (0..=MAX_ROWS_ANNOTATIONS)
        .map(|n| DocumentRowsAnnotation {
            id: format!("a{n}"),
            ..annotations(2).remove(1)
        })
        .collect::<Vec<_>>();
    let faults: [fn(&mut Vec<DocumentRowsAnnotation>); 8] = [
        |a| a[1].id = "file".into(),
        |a| a[0].targets[1].value = 0,
        |a| a[0].values = vec![Some(0); MAX_ROWS_WINDOW as usize + 1],
        |a| a[0].values[0] = Some(MAX_EXACT_INTEGER + 1),
        |a| a[0].targets[0].value = MAX_EXACT_INTEGER + 1,
        |a| {
            a[0].targets = (0..=MAX_ANNOTATION_TARGETS as u64)
                .map(|file| DocumentRowsAnnotationTarget {
                    value: file,
                    page: file_page(file),
                })
                .collect()
        },
        |a| a[0].targets[0].page.load.request = serde_json::json!([0]),
        |a| {
            a[0].targets[0].page.load.request =
                serde_json::json!({ "revision": "r".repeat(MAX_REQUEST_BYTES) })
        },
    ];
    let faulted = faults
        .iter()
        .map(|fault| {
            let mut annotations = annotations(2);
            fault(&mut annotations);
            annotations
        })
        .collect::<Vec<_>>();
    let unavailable = DocumentRowsUnavailable {
        code: "unavailable".into(),
        message: "No rows".into(),
    };
    let mut windows = vec![(&crumbs[..], &[][..], None), (&[][..], &many[..], None)];
    windows.extend(faulted.iter().map(|a| (&[][..], &a[..], None)));
    windows.push((&[][..], &[][..], Some(&unavailable)));
    for (crumbs, annotations, unavailable) in windows {
        let mut window: RowsWindow<'_> = base();
        window.scope = crumbs;
        window.annotations = annotations;
        window.unavailable = unavailable;
        check(&window);
    }
}

#[test]
fn json_rebuild_and_btree_prices_cover_measured_copies_and_insertions() {
    let values = [
        serde_json::json!({}),
        serde_json::json!({ "a": 1 }),
        serde_json::json!({ "file": 3, "section": "columnChunk", "offset": 32,
            "rowGroup": 1, "column": 7, "revision": "r".repeat(128) }),
        serde_json::json!({ "nested": { "list": [1, "two", null, true, { "x": [] }] } }),
        serde_json::Value::Object(
            (0..40)
                .map(|n| (format!("k{n}"), serde_json::Value::from(n)))
                .collect(),
        ),
        serde_json::json!([spare_capacity_request(), { "a": spare_capacity_request() }]),
    ];
    for value in values {
        let (copy, stats) =
            crate::funding_test_alloc::measure(|| crate::document_support::rebuilt(&value));
        assert!(stats.requested <= json_rebuilt(&value).unwrap(), "{value}");
        assert_eq!(copy, value);
        drop(copy);
    }
    // What a clone would have kept: the original's 4096-entry table.
    let spare = spare_capacity_request();
    let (copy, stats) = crate::funding_test_alloc::measure(|| spare.clone());
    assert!(stats.requested > 16 * json_rebuilt(&spare).unwrap());
    drop(copy);
    for k in [1, 5, 6, 11, 12, 40, 100] {
        let ((), stats) = crate::funding_test_alloc::measure(|| {
            let mut set = std::collections::BTreeSet::new();
            for n in 0..k as u64 {
                set.insert(n);
            }
            drop(set);
        });
        assert!(stats.requested <= btree::<u64, ()>(k).unwrap(), "{k}");
    }
}

#[test]
fn admission_checks_the_caps_without_allocating() {
    let window = || RowsWindow {
        offset: 0,
        limit: 2,
        total: None,
        scope: &[],
        unavailable: None,
        total_columns: 1,
        annotations: &[],
        notes: &[],
        warnings: &[],
    };
    let crumbs = scope();
    let notes = annotations(2);
    let mut within = window();
    within.scope = &crumbs;
    within.annotations = &notes;
    let (ok, stats) = crate::funding_test_alloc::measure(|| admitted(&within));
    assert!(ok);
    assert_eq!(stats.calls, 0);
    past_the_caps(window, |faulted| {
        let (ok, stats) = crate::funding_test_alloc::measure(|| admitted(faulted));
        // An unavailable record is each encoder's own refusal.
        assert_eq!(ok, faulted.unavailable.is_some());
        assert_eq!(stats.calls, 0);
    });
}
