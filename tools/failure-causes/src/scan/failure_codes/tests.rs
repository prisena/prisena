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
            guarded!(AdapterFailure::new(code_for_error(), subject_for_error()));
            guarded! {
                query = wait() => return Err(AdapterFailure::new("queryHoldExpired", "query")),
            }
            guarded!(let error: AdapterFailure = known_value);
            AdapterFailure::new("memoryLimit", "memory");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(output.codes.len(), 2);
    assert_eq!(
        entry(&output, "queryHoldExpired").subjects,
        ["query".into()].into()
    );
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

#[test]
fn shadowed_match_and_loop_bindings_do_not_inherit_outer_labels() {
    let input = source(
        "crates/prisena-format-worker-runtime",
        &[],
        r#"
        fn scan(input: Option<&str>) {
            let code = "outerOnly";
            let (failure, subject) = match input {
                Some(code) => (code, "matched"),
                _ => ("knownFallback", "fallback"),
            };
            AdapterFailure::new(failure, subject);
            for code in incoming() {
                AdapterFailure::new(code, "loop");
            }
            while let Some(code) = next() {
                AdapterFailure::new(code, "while");
            }
            AdapterFailure::new(code, "outside");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(
        entry(&output, "outerOnly").subjects,
        ["outside".into()].into()
    );
    assert_eq!(entry(&output, "outerOnly").occurrences, 1);
    assert_eq!(
        entry(&output, "knownFallback").subjects,
        ["fallback".into()].into()
    );
    assert_eq!(
        output
            .unresolved
            .iter()
            .filter(|site| site.fields == ["code"])
            .count(),
        3
    );
}

#[test]
fn startup_enum_and_native_host_call_sites_use_the_actual_wire_labels() {
    let contract = source(
        "crates/prisena-format-plugin-contract",
        &[],
        r#"
        enum StartupAdmissionDiagnosticCode {
            MissingWorkerArtifact,
            #[serde(rename = "launchFailed")]
            WorkerLaunchFailed,
        }
        enum SelectedHostErrorCode { ReferenceNotFound }
        "#,
    );
    let shell = source(
        "src-tauri",
        &[],
        r#"
        fn start() {
            StartupAdmissionDiagnostic {
                code: StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
                subject: "worker".into(),
            };
            vec![SelectedHostError::new(SelectedHostErrorCode::ReferenceNotFound, "job")];
        }
        "#,
    );
    let output = Inventory::discover(&[contract, shell], &product());
    assert_eq!(
        entry(&output, "launchFailed").subjects,
        ["worker".into()].into()
    );
    assert!(entry(&output, "missingWorkerArtifact").default_product);
    assert_eq!(
        entry(&output, "referenceNotFound").subjects,
        ["job".into()].into()
    );
    assert!(
        entry(&output, "referenceNotFound")
            .crates
            .contains("prisena")
    );
}

#[test]
fn scans_local_constructors_without_resolving_shadowed_helper_calls() {
    let input = source(
        "crates/prisena-plugin-sdk",
        &[],
        r#"
        fn failure(code: &str, subject: &str) -> AdapterFailure {
            AdapterFailure::new(code, subject)
        }
        fn check(callback: fn(&str, &str)) {
            fn refused() -> AdapterFailure {
                crate::failure("nestedRefusal", "helper");
                AdapterFailure::new("invalidQueryCatalog", "query-catalog")
            }
            let failure = callback;
            failure("unrelatedCallback", "input");
            refused();
        }
        fn another() {
            fn failure(_: &str, _: &str) {}
            failure("localNonFailure", "callback");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(output.codes.len(), 2);
    assert_eq!(
        entry(&output, "invalidQueryCatalog").subjects,
        ["query-catalog".into()].into()
    );
    assert_eq!(
        entry(&output, "nestedRefusal").subjects,
        ["helper".into()].into()
    );
}

#[test]
fn keeps_the_known_query_subject_when_its_guard_override_is_dynamic() {
    let input = source(
        "crates/prisena-default-worker",
        &[],
        r#"
        fn failed(error: Failure) -> AdapterFailure {
            let (code, subject, detail) = match error {
                Failure::Resources => ("queryMemoryExhausted", "query-memory", None),
                Failure::Engine => ("queryExecutionFailed", "engine", None),
            };
            let subject = guard_subject().unwrap_or(subject);
            AdapterFailure::new(code, subject)
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert_eq!(
        entry(&output, "queryMemoryExhausted").subjects,
        ["query-memory".into()].into()
    );
    assert_eq!(
        entry(&output, "queryExecutionFailed").subjects,
        ["engine".into()].into()
    );
    assert!(
        output
            .unresolved
            .iter()
            .all(|site| site.fields == ["subject"])
    );
}

#[test]
fn retains_range_job_codes_outside_the_local_default_product() {
    let range = source(
        "crates/prisena-format-plugin-host",
        &["range_service"],
        r#"fn fail() { OperationFailureV1 { code: "auth".into(), subject: "credential".into() }; }"#,
    );
    let selected = source(
        "crates/prisena-format-plugin-host",
        &["operation"],
        r#"fn fail() { OperationFailureV1 { code: "closed".into(), subject: "job".into() }; }"#,
    );
    let output = Inventory::discover(&[range, selected], &product());
    assert!(!entry(&output, "auth").default_product);
    assert!(entry(&output, "closed").default_product);
}

#[test]
fn captured_copy_producers_follow_the_remote_build_selection() {
    let core = source(
        "crates/prisena-core",
        &["captured_copy", "intent"],
        r#"
        #![cfg(any(feature = "sftp", feature = "ftps"))]
        pub fn copy_failure(code: &str) {
            OperationFailureV1 { code: code.into(), subject: "capturedCopy".into() };
        }
        fn report() { copy_failure("captureQuota"); }
        "#,
    );
    let capture = source(
        "crates/prisena-core",
        &["captured_copy"],
        "pub use intent::copy_failure;",
    );
    let core_exports = source(
        "crates/prisena-core",
        &[],
        "pub use captured_copy::copy_failure as captured_copy_refusal;",
    );
    let native = source(
        "src-tauri",
        &["host", "open_copy"],
        r#"
        #![cfg(prisena_remote_sources)]
        use prisena_core::{captured_copy_refusal as copy_error};
        fn report() {
            copy_error("vaultCanceled");
            {
                use crate::ignore as copy_error;
                copy_error("ordinaryValue");
            }
        }
        "#,
    );
    let native_root = source("src-tauri", &[], "fn ignore(_code: &str) {}");
    let sources = [core, capture, core_exports, native, native_root];
    let mut selection = product();
    let local = Inventory::discover(&sources, &selection);
    selection.remote_sources = true;
    let remote = Inventory::discover(&sources, &selection);
    for code in ["captureQuota", "vaultCanceled"] {
        assert_eq!(entry(&local, code).subjects, ["capturedCopy".into()].into());
        assert!(!entry(&local, code).default_product);
        assert!(entry(&remote, code).default_product);
    }
    assert!(
        !remote
            .codes
            .iter()
            .any(|entry| entry.code == "ordinaryValue")
    );
}

#[test]
fn forwarded_codes_follow_the_import_and_reexport_conditions() {
    let core = source(
        "crates/prisena-core",
        &[],
        r#"
        pub fn deliver(code: &str) {
            OperationFailureV1 { code: code.into(), subject: "job".into() };
        }
        #[cfg(feature = "ftps")]
        pub use deliver as remote_delivery;
        "#,
    );
    let native = source(
        "src-tauri",
        &[],
        r#"
        mod fallback { pub fn deliver(_code: &str) {} }
        use fallback::*;
        #[cfg(prisena_remote_sources)]
        use prisena_core::remote_delivery as deliver;
        fn report() { deliver("remoteDeliveryRefused"); }
        "#,
    );
    let sources = [core, native];
    let mut selection = product();
    let local = Inventory::discover(&sources, &selection);
    selection.remote_sources = true;
    let remote = Inventory::discover(&sources, &selection);
    assert!(!entry(&local, "remoteDeliveryRefused").default_product);
    assert!(entry(&remote, "remoteDeliveryRefused").default_product);
}

#[test]
fn keeps_the_existing_label_across_a_conditional_local_rebinding() {
    let input = source(
        "crates/prisena-format-worker-runtime",
        &[],
        r#"
        fn report() {
            let code = "productLabel";
            #[cfg(feature = "developer-detail")]
            let code = "developmentLabel";
            AdapterFailure::new(code, "job");
        }
        "#,
    );
    let output = Inventory::discover(&[input], &product());
    assert!(entry(&output, "productLabel").default_product);
    assert_eq!(
        entry(&output, "developmentLabel").subjects,
        ["job".into()].into()
    );
}
