use super::*;

fn source(package: &str, module: &[&str], code: &str) -> Source {
    let parsed = syn::parse_file(code).unwrap();
    Source {
        path: format!("{package}/src/lib.rs"),
        module: std::iter::once(package.to_owned())
            .chain(module.iter().map(|name| (*name).to_owned()))
            .collect(),
        attributes: parsed.attrs,
        items: parsed.items,
    }
}

fn product() -> ProductSelection {
    serde_json::from_str(r#"{"plugins":["parquet"],"query":true,"generate":["parquet"]}"#).unwrap()
}

fn entry<'a>(inventory: &'a Inventory, code: &str) -> &'a Code {
    inventory
        .codes
        .iter()
        .find(|entry| entry.code == code)
        .unwrap()
}

#[test]
fn resolves_forwarded_literals_and_constants_in_their_own_scope() {
    let input = source(
        "plugins/formats/parquet/native",
        &[],
        r#"
        mod labels {
            const TOKEN: &str = "captured-source";
            pub const SUBJECT: &str = TOKEN;
        }
        fn failure(code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
        mod nested {
            pub fn relay(code: &str) -> AdapterFailure {
                let TOKEN = "wrong-scope";
                super::failure(code, crate::labels::SUBJECT)
            }
        }
        fn open() {
            nested::relay("invalidOpen");
            failure("invalidOther", external_subject());
            let code = from_source();
            AdapterFailure::new(code, "dynamic-source");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    let mapped = entry(&output, "invalidOpen");
    assert_eq!(mapped.occurrences, 1);
    assert_eq!(mapped.subjects, ["captured-source".into()].into());
    assert!(mapped.default_product);
    assert_eq!(mapped.crates, ["prisena-plugin-parquet".into()].into());
    assert!(output.unresolved.iter().any(|site| {
        site.symbol == "open"
            && site.fields == ["code"]
            && site.expression.contains("dynamic-source")
    }));
    assert!(output.unresolved.iter().any(|site| {
        site.symbol == "open"
            && site.fields == ["subject"]
            && site.expression.contains("external_subject")
    }));
}

#[test]
fn matches_host_variants_to_the_subject_from_the_same_tuple_branch() {
    let input = source(
        "crates/prisena-core",
        &[],
        r#"
        enum SelectedHostErrorCode { OwnerMismatch, InvalidState, UnknownWorker }
        impl SelectedHostError {
            fn from(error: Kind) -> Self {
                let (code, subject) = match error {
                    Kind::Owner => (SelectedHostErrorCode::OwnerMismatch, "window"),
                    Kind::Missing => (SelectedHostErrorCode::UnknownWorker, "worker"),
                    Kind::State => (SelectedHostErrorCode::InvalidState, "job"),
                    Kind::Done => return Self::new(SelectedHostErrorCode::InvalidState, "retired"),
                };
                Self::new(code, subject)
            }
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(
        entry(&output, "ownerMismatch").subjects,
        ["window".into()].into()
    );
    assert_eq!(
        entry(&output, "unknownWorker").subjects,
        ["worker".into()].into()
    );
    let state = entry(&output, "invalidState");
    assert_eq!(state.subjects, ["job".into(), "retired".into()].into());
    assert_eq!(state.occurrences, 2);
    assert_eq!(state.categories, [Category::Host].into());
}

#[test]
fn default_scope_follows_the_plugin_and_enclosing_feature_conditions() {
    let selected = source(
        "plugins/formats/parquet/native",
        &[],
        r#"
        #[cfg(feature = "generate")]
        fn write() { AdapterFailure::new("generateFailed", "output"); }
        #[cfg(all(feature = "test-support", target_os = "macos"))]
        mod controls {
            pub fn change() { AdapterFailure::new("probeFailed", "test"); }
        }
        #[cfg(feature = "developer-detail")]
        impl Worker {
            fn note(&self) { AdapterFailure::new("noteFailed", "developer"); }
        }
        fn render() {
            if cfg!(feature = "developer-detail") {
                AdapterFailure::new("logFailed", "note");
            } else {
                AdapterFailure::new("workerFailed", "render");
            }
            #[cfg(feature = "test-support")]
            { AdapterFailure::new("fixtureFailed", "render"); }
        }
        #[cfg(test)]
        fn control() { AdapterFailure::new("excludedTestOnly", "test"); }
        "#,
    );
    let alternate = source(
        "plugins/formats/avro/native",
        &[],
        r#"fn open() { AdapterFailure::new("otherFormat", "avro"); }"#,
    );
    let external = source(
        "crates/prisena-default-worker",
        &["external_fixture"],
        r#"
        #![cfg(feature = "test-support")]
        fn report() { AdapterFailure::new("externalProbe", "worker"); }
        "#,
    );
    let output = Inventory::discover(&[selected, alternate, external], &product());
    for code in ["generateFailed", "workerFailed"] {
        assert!(entry(&output, code).default_product);
    }
    for code in [
        "probeFailed",
        "noteFailed",
        "logFailed",
        "fixtureFailed",
        "otherFormat",
        "externalProbe",
    ] {
        assert!(!entry(&output, code).default_product);
    }
    assert!(
        !output
            .codes
            .iter()
            .any(|entry| entry.code == "excludedTestOnly")
    );
}

#[test]
fn unresolved_macro_construction_is_reported_separately_from_static_codes() {
    let input = source(
        "crates/prisena-format-worker-runtime",
        &[],
        r#"
        fn allocate() {
            guarded!(AdapterFailure::new(code_for_error(), "allocation"));
            guarded!(let error: AdapterFailure = known_value);
            AdapterFailure::new("memoryLimit", "memory");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(output.codes.len(), 1);
    assert_eq!(output.unresolved.len(), 1);
    assert_eq!(output.unresolved[0].fields, ["code", "subject"]);
    assert!(output.unresolved[0].expression.contains("code_for_error"));
}

#[test]
fn warns_only_for_a_single_occurrence_one_edit_away() {
    let input = source(
        "crates/prisena-format-worker-runtime",
        &[],
        r#"
        fn allocate() {
            AdapterFailure::new("invalidRequest", "request");
            AdapterFailure::new("invalidRequest", "source");
            AdapterFailure::new("invalidReques", "request");
            AdapterFailure::new("unrelated", "session");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(output.probable_typos.len(), 1);
    assert_eq!(output.probable_typos[0].code, "invalidReques");
    assert_eq!(output.probable_typos[0].similar_codes, ["invalidRequest"]);
    for (left, right) in [("read", "bread"), ("read", "reap"), ("é", "e"), ("", "a")] {
        assert!(one_edit_apart(left, right));
        assert!(one_edit_apart(right, left));
    }
    for (left, right) in [("read", "read"), ("read", "reda"), ("read", "readsX")] {
        assert!(!one_edit_apart(left, right));
    }
}

#[test]
fn follows_typed_label_producers_and_keeps_generation_diagnostics_out_of_subjects() {
    let lease = source(
        "crates/prisena-format-plugin-host",
        &["file_read_lease"],
        r#"
        impl FileReadLeaseErrorKind {
            fn code(self) -> &str {
                match self { Self::Io => "leaseIo", Self::Invalid => "leaseInvalid" }
            }
        }
        "#,
    );
    let range = source(
        "crates/prisena-format-plugin-contract",
        &["range_channel"],
        r#"
        impl Failure {
            fn operation_labels(self) -> (&str, &str) {
                match self.code {
                    FailureCode::Read => ("remoteReadFailed", "member"),
                    FailureCode::Limit => ("remoteLimit", "bytes"),
                }
            }
        }
        "#,
    );
    let generation = source(
        "crates/prisena-generator",
        &[],
        r#"fn validate() { GenerationError::new("generatorRefusal", "an example of diagnostic text"); }"#,
    );
    let output = Inventory::discover(&[lease, range, generation], &product());
    assert!(entry(&output, "leaseIo").default_product);
    assert_eq!(
        entry(&output, "remoteReadFailed").subjects,
        ["member".into()].into()
    );
    assert!(!entry(&output, "remoteReadFailed").default_product);
    let generation = entry(&output, "generatorRefusal");
    assert!(generation.default_product);
    assert_eq!(generation.categories, [Category::Generation].into());
    assert!(generation.subjects.is_empty());
}
