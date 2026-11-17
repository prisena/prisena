//! Actual generated-factory V1 Open in fresh children. Parent writes original
//! JSON and canonical V1 OCFs; child never runs an Apache constructor first.
use super::*;
use prisena_plugin_iceberg::capture_probe::{
    MetadataFixtureCodec as Codec, V1MetadataFixture as Form, write_v1_metadata_fixture,
};
use std::os::unix::fs::MetadataExt;
const MODE: &str = "PRISENA_NORMAL_V1_MODE";
const ROOT: &str = "PRISENA_NORMAL_V1_ROOT";
const ENTRY: &str = concat!(module_path!(), "::cold_v1_normal_child");
fn child(mode: &str, root: &std::path::Path) {
    let test = ENTRY.split_once("::").expect("crate and module").1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env_clear()
        .env(MODE, mode)
        .env(ROOT, root)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(45);
    let timeout = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !timeout && output.status.success() && stdout.contains("1 passed"),
        "cold V1 {mode}: timeout={timeout} stdout={stdout} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}
#[test]
#[ignore = "parent-generated original V1 fixture; child entry only"]
fn cold_v1_normal_child() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap())
        .canonicalize()
        .unwrap();
    let members = ["selected.json", "list.avro", "manifest.avro"]
        .iter()
        .filter_map(|name| {
            std::fs::metadata(root.join("metadata").join(name))
                .ok()
                .map(|m| (m.dev(), m.ino()))
        })
        .collect();
    let source = CompleteSource { root, members };
    assert_eq!(
        prisena_plugin_iceberg::official_quote::bootstrap::v1_process_usage().reserved_bytes,
        0,
        "no child canonical schema warmup"
    );
    let hosted = HostedPlugin::start("iceberg");
    let (job, terminal) = submit(&hosted, &source, "cold-normal-v1");
    if mode == "unsupported" || mode == "failed-reference" {
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert!(terminal.result.is_none());
        if mode == "unsupported" {
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("icebergUnsupported")
            );
        }
        wait_no_descriptors(&source);
        return;
    }
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let payload = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&payload.private_result).unwrap();
    document.validate().unwrap();
    assert!(
        document.overview.query_columns.is_empty() && document.overview.query_tables.is_empty()
    );
    let complete = mode != "json-legacy";
    assert_eq!(
        document
            .overview
            .source_revision
            .starts_with("iceberg-captured-sha256:"),
        complete
    );
    if complete {
        let usage = prisena_plugin_iceberg::official_quote::bootstrap::v1_process_usage();
        assert!(usage.ready && !usage.fault && usage.reserved_bytes > 0);
        assert_eq!(source.descriptors(), 3);
    } else {
        assert_eq!(
            source.descriptors(),
            1,
            "legacy direct manifests remain declarations, not synthetic parents/list IO"
        );
        assert!(
            document
                .overview
                .warnings
                .iter()
                .any(|v| v.contains("JSON"))
        );
        assert_eq!(
            prisena_plugin_iceberg::official_quote::bootstrap::v1_process_usage().reserved_bytes,
            0,
            "unsupported metadata classification precedes canonical or referenced IO"
        );
    }
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    for name in ["selected.json", "list.avro", "manifest.avro"] {
        let path = source.root.join("metadata").join(name);
        if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }
    let mut pending = Vec::new();
    operations(&serde_json::to_value(&document).unwrap(), &mut pending);
    let mut seen = BTreeSet::new();
    let mut pages = String::new();
    while let Some(operation) = pending.pop() {
        if !seen.insert((
            operation.function_id.clone(),
            serde_json::to_vec(&operation.request).unwrap(),
        )) {
            continue;
        }
        assert!(
            seen.len() <= 256,
            "bounded trusted fixture, not native product scope"
        );
        let value = hosted.document_operation(&session, &operation);
        let page: DocumentPageResultV1 = serde_json::from_value(value.clone()).unwrap();
        page.validate().unwrap();
        pages.push_str(&value.to_string());
        operations(&value, &mut pending);
    }
    assert!(
        pages.contains("9007199254740993"),
        "exact original wide ID survives retained history/pages"
    );
    if complete {
        assert!(seen.iter().any(|(f, r)| f == "iceberg.metadata"
            && String::from_utf8_lossy(r).contains("completeSection")));
        assert!(pages.contains("Normalized parent sequence"));
    }
    if mode == "walk-defaults" {
        assert!(
            pages.contains("not declared") || pages.contains("Not declared"),
            "source schema/UUID/defaults remain absent declarations"
        );
        assert!(
            !pages.contains("00000000-0000-0000-0000-000000000000"),
            "official nil UUID must never be serialized as original metadata"
        );
    }
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    wait_no_descriptors(&source);
}
#[test]
fn original_v1_default_and_declared_forms_use_normal_complete_null_and_deflate_retained_pages() {
    for codec in [Codec::Null, Codec::RawDeflate] {
        for (form, mode) in [
            (Form::SingularDefaults, "walk-defaults"),
            (Form::PluralDeclared, "walk-declared"),
        ] {
            let source = CompleteSource::new();
            write_v1_metadata_fixture(&source.root, codec, form).unwrap();
            child(mode, &source.root);
        }
    }
}
#[test]
fn v1_legacy_direct_manifest_array_stays_json_before_any_referenced_io() {
    for codec in [Codec::Null, Codec::RawDeflate] {
        let source = CompleteSource::new();
        write_v1_metadata_fixture(&source.root, codec, Form::LegacyManifestArray).unwrap();
        std::fs::remove_file(source.root.join("metadata/list.avro")).unwrap();
        std::fs::remove_file(source.root.join("metadata/manifest.avro")).unwrap();
        child("json-legacy", &source.root);
    }
}
#[test]
fn v1_noncanonical_resolver_family_and_bad_references_refuse_without_complete_fallback() {
    for codec in [Codec::Null, Codec::RawDeflate] {
        let source = CompleteSource::new();
        write_v1_metadata_fixture(&source.root, codec, Form::NonCanonicalList).unwrap();
        child("unsupported", &source.root);
        for (member, corrupt) in [
            ("list.avro", false),
            ("list.avro", true),
            ("manifest.avro", false),
            ("manifest.avro", true),
        ] {
            let source = CompleteSource::new();
            write_v1_metadata_fixture(&source.root, codec, Form::SingularDefaults).unwrap();
            let path = source.root.join("metadata").join(member);
            if corrupt {
                std::fs::write(path, b"broken V1 captured member").unwrap();
            } else {
                std::fs::remove_file(path).unwrap();
            }
            child("failed-reference", &source.root);
        }
    }
}
