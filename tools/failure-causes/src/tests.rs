use super::*;

fn source(path: &str, module: &[&str], rust: &str) -> Source {
    Source {
        path: path.into(),
        module: module.iter().map(|name| (*name).into()).collect(),
        attributes: Vec::new(),
        items: syn::parse_file(rust).unwrap().items,
    }
}

fn analyze(rust: &str) -> Vec<Finding> {
    scan::findings(&[source("worker.rs", &["worker"], rust)]).discarded_causes
}

fn keys(rust: &str) -> Vec<String> {
    analyze(rust).into_iter().map(|site| site.key).collect()
}

#[test]
fn reports_wildcard_unused_named_and_explicit_drops() {
    let dropped = analyze(
        r#"
        fn open() {
            a().map_err(|_| fail());
            b().map_err(|named| fail());
            c().map_err(|named| { let _ = named; fail() });
            d().map_err(|named| { std::mem::drop(named); fail() });
            e().map_err(|named| retain(named));
            f().map_err(|named| { #[cfg(test)] eprintln!("{named}"); fail() });
            g().map_err(|named| with_detail(format!("{named}")));
        }
        "#,
    );
    assert_eq!(dropped.len(), 5);
    let inputs = dropped
        .iter()
        .map(|site| site.input.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        inputs,
        BTreeSet::from(["a ()", "b ()", "c ()", "d ()", "f ()"])
    );
}

#[test]
fn reports_match_and_if_let_but_preserves_error_forwarding_or_a_typed_category() {
    let dropped = analyze(
        r#"
        fn read() {
            match input() {
                Err(err) if err.is_interrupted() => retry(),
                Err(Error::Denied) => denied(),
                Err(FENCED) => canceled(),
                Err(err) => { drop(err); failed() },
                Ok(value) => value,
            }
            if let Err(_) = validate() { return invalid(); }
            if let Err(err) = receive() { return forward(err); }
        }
        "#,
    );
    assert_eq!(dropped.len(), 2);
    assert!(dropped.iter().any(|site| site.key.contains("\tif-err:")));
    assert!(dropped.iter().any(|site| site.key.contains("\tmatch-err:")));
}

#[test]
fn traces_resolved_mapper_paths_and_nested_helper_arguments() {
    let mappings = source(
        "mapping.rs",
        &["worker", "mapping"],
        r#"
        fn classify(e: Error, code: &str) -> Failure { failure(code) }
        pub fn drop_cause(error: Error) -> Failure { classify(error, "open") }
        pub fn forward(error: Error) -> Failure { wrap(error) }
        "#,
    );
    let worker = source(
        "worker.rs",
        &["worker"],
        r#"
        impl Worker {
            fn adapt(&self, error: Error) -> Failure { crate::mapping::drop_cause(error) }
            fn run(&self) {
                request().map_err(|cause| self.adapt(cause));
                request().map_err(|cause| Self::adapt(self, cause));
                reply().map_err(crate::mapping::drop_cause);
                checked().map_err(crate::mapping::forward);
                checked().map_err(|cause| unrelated::unresolved(cause));
            }
        }
        "#,
    );
    let sites = scan::findings(&[mappings, worker]).discarded_causes;
    assert_eq!(sites.len(), 3);
    assert!(sites.iter().all(|site| site.symbol() == "Worker::run"));
}

#[test]
fn failure_label_forwarders_need_track_caller() {
    let result = scan::findings(&[source(
        "worker.rs",
        &["worker"],
        r#"
        fn forwards(code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
        impl Guard {
            fn forwards(&self, code: String, axis: String) -> AdapterFailure {
                runtime::AdapterFailure::new(&code, &axis).with_static_developer_detail("fixed")
            }
            #[track_caller]
            fn preserves_caller(&self, code: &str, subject: &str) -> AdapterFailure {
                AdapterFailure::new(code, subject)
            }
        }
        impl AdapterFailure {
            fn forwards_to_self(code: &str, subject: &str) -> Self {
                Self::new(code, subject)
            }
        }
        trait DefaultGuard {
            fn forwards_default(code: &str, subject: &str) -> AdapterFailure {
                AdapterFailure::new(code, subject)
            }
        }
        #[track_caller]
        fn loses_caller(code: &str, subject: &str) -> AdapterFailure {
            previous().unwrap_or_else(|| AdapterFailure::new(code, subject))
        }
        fn classifies(code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new("fixedClassification", subject)
        }
        fn unrelated(code: &str, subject: &str) -> HostError {
            HostError::new(code, subject)
        }
        #[cfg(test)]
        fn test_only(code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
        "#,
    )]);
    assert!(result.discarded_causes.is_empty());
    assert_eq!(
        result
            .missing_track_caller
            .iter()
            .map(|site| (site.path.as_str(), site.symbol.as_str(), site.deferred_body))
            .collect::<Vec<_>>(),
        [
            ("worker.rs", "forwards", false),
            ("worker.rs", "Guard::forwards", false),
            ("worker.rs", "AdapterFailure::forwards_to_self", false),
            ("worker.rs", "DefaultGuard::forwards_default", false),
            ("worker.rs", "loses_caller", true),
        ]
    );
}

#[test]
fn ignores_comments_strings_test_functions_and_test_only_blocks() {
    let cases = analyze(
        r##"
        // fn fake() { val().map_err(|_| failure()); }
        fn present() {
            let _example = r#"not_code().map_err(|_| failure())"#;
            #[cfg(test)]
            { vals().map_err(|_| failure()); }
            #[cfg(any(test, feature = "development"))]
            let installed = accepted().map_err(|_| failure());
        }
        #[test]
        fn instrument() { ignored().map_err(|_| failure()); }
        #[tokio::test]
        async fn async_test() { ignored().map_err(|_| failure()); }
        #[cfg(all(test, feature = "development"))]
        mod inner { fn nested() { ignored().map_err(|_| failure()); } }
        "##,
    );
    assert_eq!(cases.len(), 1);
    assert_eq!(cases[0].input, "accepted ()");
}

#[test]
fn an_external_test_module_is_excluded_even_with_a_production_filename() {
    let file = syn::parse_file(
        r#"
        #[cfg(test)]
        #[path = "receipts.rs"]
        mod fixtures;
        #[path = "capture.rs"]
        mod probe;
        "#,
    )
    .unwrap();
    let mut followed = Vec::new();
    external_modules(
        Path::new("."),
        Path::new("src"),
        Path::new("src"),
        &["worker".into()],
        &[],
        &file.items,
        &mut followed,
    );
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0].path, Path::new("src/capture.rs"));
}

#[test]
fn equivalent_formatting_keeps_the_site_but_a_replacement_needs_review() {
    let original = "fn open() { let value = read().map_err(|_| refused())?; }";
    let existing = keys(original);
    assert_eq!(
        existing,
        keys("fn open() {\n let value = read( /* no offset */ ).map_err( |_| refused() )?;\n}")
    );
    let baseline = format!(
        "{}\tclassification\tThe public refusal is intentional.\n",
        existing[0]
    );
    assert!(check(&analyze(original), &baseline).is_ok());

    let replacement = analyze("fn open() { let value = fetch().map_err(|_| refused())?; }");
    assert!(
        check(&replacement, &baseline)
            .unwrap_err()
            .contains("1 unreviewed and 1 stale sites")
    );
    let moved = analyze("fn reopen() { let value = read().map_err(|_| refused())?; }");
    assert!(
        check(&moved, &baseline)
            .unwrap_err()
            .contains("1 unreviewed and 1 stale sites")
    );
    assert!(
        check(&[], &baseline)
            .unwrap_err()
            .contains("0 unreviewed and 1 stale sites")
    );
}

#[test]
fn newly_added_sites_and_duplicate_occurrences_each_need_their_own_review() {
    let original = "fn open() { read().map_err(|_| refused()); }";
    let previous = keys(original);
    let baseline = format!(
        "{}\tfunded-static\tThe current reservation funds a static refusal.",
        previous[0]
    );
    let new =
        analyze("fn open() { read().map_err(|_| refused()); read().map_err(|_| refused()); }");
    assert!(
        check(&new, &baseline)
            .unwrap_err()
            .contains("1 unreviewed and 0 stale")
    );
    assert!(
        check(&analyze(original), &format!("{baseline}\n{baseline}"))
            .unwrap_err()
            .contains("duplicate")
    );
    let missing_reason = format!("{}\tclassification\t ", previous[0]);
    assert!(
        check(&analyze(original), &missing_reason)
            .unwrap_err()
            .contains("invalid exception")
    );
}
