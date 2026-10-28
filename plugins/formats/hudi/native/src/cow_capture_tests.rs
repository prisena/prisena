use super::*;
use std::convert::Infallible;

fn source(name: &str, kind: LocalSourceEntryKind) -> LocalSourceDirectoryEntry {
    LocalSourceDirectoryEntry {
        name: name.into(),
        kind,
        witness: LocalSourceWitness {
            device: 1,
            inode: 2,
            length: 0,
            modified_seconds: 3,
            modified_nanoseconds: 4,
            changed_seconds: 5,
            changed_nanoseconds: 6,
        },
    }
}
#[test]
fn native_builder_quote_prices_actual_arrays_paths_and_all_cancelled_prefixes() {
    let name = "x".repeat(255);
    let entry = source(&name, LocalSourceEntryKind::File);
    let run = |cancel: usize| {
        let mut t = Tree::new()?;
        let mut calls = 0;
        for _ in 0..MAX_PHYSICAL {
            t.append("", &entry, &mut || {
                calls += 1;
                if calls == cancel {
                    Err(AdapterFailure::new("trustedCancellation", "cow-tree"))
                } else {
                    Ok(())
                }
            })?;
        }
        Ok::<_, AdapterFailure>(t)
    };
    let (out, peak, reallocations) = crate::test_alloc::measure(|| run(0));
    assert_eq!(out.unwrap().physical.len(), MAX_PHYSICAL);
    assert!(peak as u64 <= builder_quote().unwrap());
    assert_eq!(reallocations, 0);
    for at in 1..=MAX_PHYSICAL {
        let (out, peak, reallocations) = crate::test_alloc::measure(|| run(at));
        let error = out.err().unwrap();
        assert_eq!(error.code, "trustedCancellation");
        assert_eq!(error.subject, "cow-tree");
        assert!(peak as u64 <= builder_quote().unwrap() + crate::error_working_quote());
        assert_eq!(reallocations, 0);
    }
}
#[test]
fn native_tree_count_depth_path_directory_and_work_ceilings_precede_growth() {
    let e = source("x", LocalSourceEntryKind::File);
    let mut t = Tree::new().unwrap();
    for _ in 0..MAX_PHYSICAL {
        t.append("", &e, &mut || Ok(())).unwrap();
    }
    assert!(t.append("", &e, &mut || Ok(())).is_err());
    let mut t = Tree::new().unwrap();
    assert!(t.append("a/b/c/d/e/f/g/h", &e, &mut || Ok(())).is_err());
    assert!(t.physical.is_empty());
    t.path_bytes = MAX_PATH_BYTES;
    assert!(t.append("", &e, &mut || Ok(())).is_err());
    assert!(t.physical.is_empty());
    t.path_bytes = 0;
    t.work = NATIVE_WORK;
    assert!(t.append("", &e, &mut || Ok(())).is_err());
    assert!(t.physical.is_empty());
    let mut t = Tree::new().unwrap();
    let d = source("d", LocalSourceEntryKind::Directory);
    for _ in 0..MAX_DIRECTORIES - 1 {
        t.append("", &d, &mut || Ok(())).unwrap();
    }
    assert!(t.append("", &d, &mut || Ok(())).is_err());
    assert_eq!(t.physical.len(), MAX_DIRECTORIES - 1);
}
#[test]
fn all_original_seven_inputs_reach_actual_native_selection_with_no_source_or_row_token() {
    for f in crate::cow_original_fixtures::ALL {
        let q = cow::quote(f.input, limits()).unwrap();
        let mut checks = 0;
        let (out, peak, reallocations) = crate::test_alloc::measure(|| {
            select_original(f.input, &mut || {
                checks += 1;
                Ok(())
            })
        });
        let selection = out.unwrap().unwrap();
        assert!(checks > 0);
        assert_eq!(selection.latest(), f.latest);
        let paths = selection
            .selected()
            .iter()
            .map(|s| f.input.physical.members[s.physical_ordinal].name)
            .collect::<Vec<_>>();
        assert_eq!(paths, f.expected);
        assert!(peak as u64 <= q.peak_requested_bytes as u64);
        assert_eq!(reallocations, 0);
    }
}
#[test]
fn every_original_nested_callback_failure_moves_out_unchanged_and_is_quoted() {
    let f = crate::cow_original_fixtures::ALL
        .iter()
        .find(|f| f.name == "v6_empty")
        .unwrap();
    let mut calls = 0;
    select_original(f.input, &mut || {
        calls += 1;
        Ok(())
    })
    .unwrap()
    .unwrap();
    let q = cow::quote(f.input, limits()).unwrap();
    for cancel in 1..=calls {
        let mut at = 0;
        let (out, peak, reallocations) = crate::test_alloc::measure(|| {
            select_original(f.input, &mut || {
                at += 1;
                if at == cancel {
                    Err(AdapterFailure::new("trustedCancellation", "cow-leaf"))
                } else {
                    Ok(())
                }
            })
        });
        let error = out.err().unwrap();
        assert_eq!(error.code, "trustedCancellation");
        assert_eq!(error.subject, "cow-leaf");
        assert!(peak as u64 <= q.peak_requested_bytes as u64 + crate::error_working_quote());
        assert_eq!(reallocations, 0);
    }
}
#[test]
fn semantic_refusal_stays_explicit_and_never_manufactures_an_empty_recipe() {
    assert!(
        semantic(cow::Error::Unsupported("rollback"))
            .unwrap()
            .contains("rollback")
    );
    assert!(
        semantic(cow::Error::MissingSelected(2))
            .unwrap()
            .contains("missing")
    );
    assert!(semantic(cow::Error::Allocation).is_err());
    assert!(semantic(cow::Error::Limit("writes")).is_err());
}
#[test]
fn inline_empty_recipe_projection_is_valid_paid_and_keeps_rows_unqualified() {
    let f = crate::cow_original_fixtures::ALL
        .iter()
        .find(|f| f.name == "v6_empty")
        .unwrap();
    let selection = select_original(f.input, &mut || Ok(())).unwrap().unwrap();
    let scope = CowScope::Frozen(FrozenCowRecipe {
        selection,
        physical: Vec::new(),
        selected_members: Vec::new(),
        digest: [0; 32],
    });
    let inspection =
        prisena_hudi::inspect_properties(f.input.properties, &Default::default(), || {
            Ok::<_, Infallible>(())
        })
        .unwrap();
    let overview = prisena_model::document::DocumentOverviewV1 {
        session_id: "s".into(),
        source_name: "empty".into(),
        source_path: "/empty".into(),
        source_revision: "hudi-cow-recipe-sha256:unit-projection".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![crate::COW_WARNING.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    };
    let mut document = crate::document::open(&inspection, f.input.properties, &overview);
    let (_, peak, _) = crate::test_alloc::measure(|| {
        crate::document::append_cow(
            &mut document,
            &scope,
            "hudi-cow-recipe-sha256:unit-projection",
            || Ok(()),
        )
        .unwrap()
    });
    assert!(peak as u64 <= crate::document::cow_working_quote().unwrap());
    let encoded =
        crate::document::encode_open_bounded(overview, document, 2 * crate::MIB, || Ok(()))
            .unwrap();
    let result: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&encoded).unwrap();
    result.validate().unwrap();
    assert!(result.overview.query_tables.is_empty());
    assert!(result.document.pages.iter().any(|p| p.id == "cow-recipe"));
    assert!(
        result
            .document
            .pages
            .iter()
            .all(|p| p.load.is_none() && p.detail.is_none())
    );
}

#[test]
fn actual_first_reservation_refusal_precedes_tree_and_all_fallible_constructor_prefixes_fit_quote()
{
    use prisena_capture::CaptureLimits;
    let q = builder_quote().unwrap();
    let runtime = |high| {
        CaptureRuntime::new(
            "cow-builder-unit",
            CaptureLimits {
                retained_bytes: 1,
                accounted_high_water_bytes: high,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 30_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap()
    };
    let refused_runtime = runtime(q - 1);
    let (result, peak, _) = crate::test_alloc::measure(|| begin(&refused_runtime));
    assert!(result.is_err());
    assert!(
        peak < array::<PhysicalEvidence>(MAX_PHYSICAL).unwrap(),
        "no tree array was constructed"
    );
    assert_eq!(refused_runtime.progress().working_bytes, 0);
    let exact = runtime(q);
    let (tree, guard) = begin(&exact).unwrap();
    assert_eq!(exact.progress().working_bytes, q);
    drop(tree);
    assert_eq!(exact.progress().working_bytes, q);
    drop(guard);
    assert_eq!(exact.progress().working_bytes, 0);
    let entry = source("bounded", LocalSourceEntryKind::File);
    let run = || {
        let mut tree = Tree::new()?;
        tree.append("", &entry, &mut || Ok(()))?;
        Ok::<_, AdapterFailure>(tree)
    };
    let (success, _, _) = crate::test_alloc::measure(run);
    drop(success.unwrap());
    let allocations = crate::test_alloc::requests();
    for at in 1..=allocations {
        let (result, peak, reallocations) = crate::test_alloc::measure_with_failure(at, run);
        assert!(result.is_err(), "reservation {at} failed fallibly");
        assert!(peak as u64 <= q + crate::error_working_quote());
        assert_eq!(reallocations, 0);
    }
}
