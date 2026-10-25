//! Source-generated maxima through real leaf Open and the original Job/P.
//! Expected fixture shapes are not caller-supplied constructor dimensions.
use super::*;

#[derive(Clone, Copy, Debug)]
enum MaximumTags {
    Missing,
    Null,
    Empty,
    Value,
    NullEntry,
    Combined(usize),
}
#[derive(Clone, Copy, Debug)]
enum MaximumPartition {
    None,
    Null,
    Value,
}
#[derive(Clone, Copy, Debug)]
struct MaximumSource {
    label: &'static str,
    fields: usize,
    partition: MaximumPartition,
    tags: MaximumTags,
    schema_bytes: usize,
    log_bytes: usize,
    escaped_names: bool,
    percent_root: bool,
}
fn maximum_data_name(special: bool) -> String {
    if special {
        " ".repeat(160) + " 列 .parquet"
    } else {
        "part.parquet".into()
    }
}
fn maximum_encoded_data_name(special: bool) -> String {
    if special {
        "%20".repeat(160) + "%20%E5%88%97%20.parquet"
    } else {
        "part.parquet".into()
    }
}
fn maximum_source(source: &Source, spec: MaximumSource) -> PathBuf {
    let partition = !matches!(spec.partition, MaximumPartition::None);
    let old = table(source, spec.fields, partition, false, false);
    let commit = old.join("_delta_log/00000000000000000000.json");
    if spec.percent_root {
        let decoded = maximum_data_name(true);
        assert!(decoded.len() < 255);
        std::fs::rename(old.join("part.parquet"), old.join(&decoded)).unwrap();
    }
    let mut actions = std::fs::read_to_string(&commit)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    let mut schema = actions[1]["metaData"]["schemaString"]
        .as_str()
        .unwrap()
        .to_owned();
    let schema_value: serde_json::Value = serde_json::from_str(&schema).unwrap();
    let names = schema_value["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), spec.fields);
    assert!(names.iter().all(|name| name.len() == 64));
    if spec.escaped_names {
        // The original schemaString contains escapes; leaf decodes the same
        // genuine64-byte ASCII names used by the real generated Parquet schema.
        for name in &names {
            let quoted = serde_json::to_string(name).unwrap();
            let escaped = name
                .bytes()
                .map(|b| format!("\\u{b:04x}"))
                .collect::<String>();
            schema = schema.replace(&quoted, &format!("\"{escaped}\""));
        }
    }
    assert!(
        schema.len() <= spec.schema_bytes,
        "{:?}: encoded schema already exceeds target",
        spec
    );
    schema.extend(std::iter::repeat_n(' ', spec.schema_bytes - schema.len()));
    assert_eq!(schema.len(), spec.schema_bytes);
    actions[1]["metaData"]["schemaString"] = serde_json::Value::String(schema);
    if partition {
        let value = match spec.partition {
            MaximumPartition::Null => serde_json::Value::Null,
            MaximumPartition::Value => {
                serde_json::Value::String("quote\" slash\\ control\u{1} 列".repeat(8))
            }
            MaximumPartition::None => unreachable!(),
        };
        actions[2]["add"]["partitionValues"][&names[spec.fields - 1]] = value;
    }
    let add = actions[2]["add"].as_object_mut().unwrap();
    add.insert(
        "path".into(),
        serde_json::Value::String(maximum_encoded_data_name(spec.percent_root)),
    );
    let tag_entries = match spec.tags {
        MaximumTags::Missing => {
            add.remove("tags");
            0
        }
        MaximumTags::Null => {
            add.insert("tags".into(), serde_json::Value::Null);
            0
        }
        MaximumTags::Empty => {
            add.insert("tags".into(), serde_json::json!({}));
            0
        }
        MaximumTags::Value => {
            add.insert(
                "tags".into(),
                serde_json::json!({"escaped\"key\\列":"value\"\\\u{1}列"}),
            );
            1
        }
        MaximumTags::NullEntry => {
            add.insert("tags".into(), serde_json::json!({"nullable-tag":null}));
            1
        }
        MaximumTags::Combined(total) => {
            let count = total.checked_sub(usize::from(partition)).unwrap();
            let mut tags = serde_json::Map::new();
            for n in 0..count {
                tags.insert(
                    format!("t{n:04}"),
                    if n % 2 == 0 {
                        serde_json::Value::String("v".into())
                    } else {
                        serde_json::Value::Null
                    },
                );
            }
            assert_eq!(tags.len() + usize::from(partition), total);
            add.insert("tags".into(), serde_json::Value::Object(tags));
            count
        }
    };
    let mut bytes = actions
        .iter()
        .map(|a| a.to_string() + "\n")
        .collect::<String>();
    // A real optional commitInfo, with escaped original identifiers and an
    // ignored escaped payload. No fake replay/typed source is supplied to core.
    let ignored_key = "\\u0069".repeat(256);
    let ignored_value = "\\u005a".repeat(256);
    bytes.push_str(&format!("{{\"comm\\u0069tInfo\":{{\"operation\":\"WRITE\",\"{ignored_key}\":\"{ignored_value}\"}}}}\n"));
    assert!(
        bytes.len() <= spec.log_bytes,
        "{:?}: genuine JSON exceeds target: {}",
        spec,
        bytes.len()
    );
    // Whitespace is retained in original capture and skipped by real replay.
    bytes.extend(std::iter::repeat_n(' ', spec.log_bytes - bytes.len()));
    assert_eq!(bytes.len(), spec.log_bytes);
    std::fs::write(&commit, bytes).unwrap();
    let root = if spec.percent_root {
        // This is an executable long percent-expansion path, not a claim that
        // macOS can materialize the bridge's4096-byte theoretical root limit.
        let suffix = "table space 列 %2F#?";
        // Preserve a genuine Darwin absolute path for both metadata and the
        // longer special data component; the theoretical C root bound is not
        // permission to exceed the filesystem's executable fixture geometry.
        let member_bytes = maximum_data_name(true)
            .len()
            .max("_delta_log/00000000000000000000.json".len());
        let root_limit = 900.min(1023 - 1 - member_bytes);
        let mut parent = source.root.clone();
        while parent.as_os_str().len() + 1 + 240 + 1 + suffix.len() <= root_limit {
            parent = parent.join("%".repeat(240));
        }
        std::fs::create_dir_all(&parent).unwrap();
        let root = parent.join(suffix);
        std::fs::rename(old, &root).unwrap();
        root.canonicalize().unwrap()
    } else {
        old
    };
    assert!(root.to_str().unwrap().len() <= 1023);
    assert!(
        root.join(maximum_data_name(spec.percent_root))
            .as_os_str()
            .len()
            <= 1023
    );
    eprintln!(
        "source maximum {}: fields={} nameBytes=64 partition={} tags={} schemaBytes={} logBytes={} rootBytes={} percentBytes={}",
        spec.label,
        spec.fields,
        usize::from(partition),
        tag_entries,
        spec.schema_bytes,
        spec.log_bytes,
        root.to_str().unwrap().len(),
        root.to_str()
            .unwrap()
            .bytes()
            .filter(|b| *b == b'%')
            .count()
    );
    root
}
fn maximum_held(
    source: &Source,
    spec: MaximumSource,
) -> (HostedPlugin, String, HeldFixtureOpen, PathBuf) {
    let root = maximum_source(source, spec);
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let hosted = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (session, _) = open_table(&hosted, &root, spec.label, b"{}").unwrap();
    let held = inbox.take().unwrap();
    let data = root.join(maximum_data_name(spec.percent_root));
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    (hosted, session, held, data)
}
fn maximum_release(
    hosted: &HostedPlugin,
    session: &str,
    held: HeldFixtureOpen,
    data: &std::path::Path,
) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    drop(held);
    wait_source_closed(data);
    assert!(hosted.connection.is_live());
}
fn maximum_q_jobs(
    held: &HeldFixtureOpen,
    expected_fixed_arrow_requests: usize,
    special_data_name: bool,
) {
    let q = held.constructor_candidate_c().unwrap().constructor_bytes;
    for one_less in [true, false] {
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let adapter = Arc::new(ConstructorQuoteAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: held.clone(),
            one_less,
            trace_seed_owners: false,
            trace_mode: ConstructorTraceMode::SourceSeparated {
                expected_fixed_arrow_requests,
            },
            expected_seed_path: Some(maximum_encoded_data_name(special_data_name)),
            completed: AtomicBool::new(false),
            quoted: AtomicUsize::new(0),
            payment: Mutex::new(None),
        });
        let assembly =
            crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
        let hosted = HostedPlugin::serve(
            "parquet",
            "prisena.format.parquet.v1".into(),
            assembly,
            None,
        );
        let _unblock = Unblock(probe.clone());
        let callback_source = Source::new();
        let session = open(&hosted, &callback_source);
        let job = submit_local(&hosted, &session);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("constructorCandidateComplete")
        );
        assert!(adapter.completed.load(Ordering::Acquire));
        assert_eq!(adapter.quoted.load(Ordering::Acquire), q);
        assert_zero(&probe);
        if let Some(payment) = adapter.payment.lock().unwrap().as_ref() {
            assert!(payment.upgrade().is_none());
        }
        assert!(hosted.connection.is_live());
    }
}
#[test]
fn source_maxima_q_and_q_minus_one_use_original_actual_job() {
    const CHILD: &str = "PRISENA_C_SOURCE_MAXIMA_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::source_maxima_q_and_q_minus_one_use_original_actual_job"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh maxima child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "maxima child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    prepare_fixed_constructor_bootstrap();
    assert!(
        prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off()
    );
    let variants = [
        (
            "missing-tags-partition-null",
            MaximumTags::Missing,
            MaximumPartition::Null,
            true,
            false,
        ),
        (
            "null-tags-partition-value",
            MaximumTags::Null,
            MaximumPartition::Value,
            false,
            false,
        ),
        (
            "empty-tags-no-partition",
            MaximumTags::Empty,
            MaximumPartition::None,
            false,
            false,
        ),
        (
            "value-tag-escaped-original",
            MaximumTags::Value,
            MaximumPartition::Null,
            true,
            false,
        ),
        (
            "null-entry-tag",
            MaximumTags::NullEntry,
            MaximumPartition::Value,
            false,
            false,
        ),
        (
            "combined1024-percent-root-and-data",
            MaximumTags::Combined(1024),
            MaximumPartition::Value,
            true,
            true,
        ),
    ];
    for (ordinal, (label, tags, partition, escaped_names, percent_root)) in
        variants.into_iter().enumerate()
    {
        let source = Source::new();
        let spec = MaximumSource {
            label,
            fields: 16,
            partition,
            tags,
            schema_bytes: 8192,
            log_bytes: 32768,
            escaped_names,
            percent_root,
        };
        let (hosted, session, held, data) = maximum_held(&source, spec);
        maximum_q_jobs(&held, usize::from(ordinal == 0), spec.percent_root);
        maximum_release(&hosted, &session, held, &data);
    }
}
#[test]
fn real_percent_query_fragment_data_name_is_refused_before_strict_source_publication() {
    let source = Source::new();
    let root = table(&source, 1, false, false, false);
    let decoded = "%".repeat(160) + " 列 %?#.parquet";
    let encoded = "%25".repeat(160) + "%20%E5%88%97%20%25%3F%23.parquet";
    assert!(decoded.len() < 255);
    let original = std::fs::read(root.join("part.parquet")).unwrap();
    let data = root.join(&decoded);
    std::fs::rename(root.join("part.parquet"), &data).unwrap();
    assert_eq!(
        std::fs::read(&data).unwrap(),
        original,
        "the refused filename is a real unchanged Parquet file"
    );
    let commit = root.join("_delta_log/00000000000000000000.json");
    let mut actions = std::fs::read_to_string(&commit)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    actions[2]["add"]["path"] = serde_json::Value::String(encoded);
    std::fs::write(
        &commit,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let hosted = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let terminal = open_table(
        &hosted,
        &root,
        "decoded-percent-query-fragment-refusal",
        b"{}",
    )
    .unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("deltaInvalidMetadata")
    );
    assert!(
        terminal
            .failure
            .as_ref()
            .unwrap()
            .diagnostic
            .as_ref()
            .unwrap()
            .message
            .contains("Delta path is outside the admitted relative scope")
    );
    assert!(
        inbox.take().is_err(),
        "no source/constructor grant after the real leaf refusal"
    );
    assert_eq!(
        source_descriptor_count::<8>(&data),
        0,
        "unadmitted data filename is never opened"
    );
    assert!(hosted.connection.is_live());
}

#[test]
fn leaf_admitted_one_over_maxima_are_profile_refusals_not_constructor_positives() {
    prepare_fixed_constructor_bootstrap();
    use prisena_plugin_delta::logical_component_fixture::FixtureError;
    for (label, fields, schema_bytes, log_bytes, tags) in [
        (
            "field17-profile-negative",
            17,
            8192,
            32768,
            MaximumTags::Missing,
        ),
        (
            "schema8193-profile-negative",
            16,
            8193,
            32768,
            MaximumTags::Missing,
        ),
        (
            "log32769-profile-negative",
            16,
            8192,
            32769,
            MaximumTags::Missing,
        ),
        (
            "combined1025-profile-negative",
            16,
            8192,
            32768,
            MaximumTags::Combined(1025),
        ),
    ] {
        let source = Source::new();
        let spec = MaximumSource {
            label,
            fields,
            partition: MaximumPartition::Null,
            tags,
            schema_bytes,
            log_bytes,
            escaped_names: false,
            percent_root: false,
        };
        let (hosted, session, held, data) = maximum_held(&source, spec);
        let (result, allocations) = trace::capture(|| held.constructor_candidate_c());
        assert!(
            matches!(result, Err(FixtureError::Profile(_))),
            "{label}: {result:?}"
        );
        assert_eq!(
            allocations.count, 0,
            "borrowed one-over refusal must allocate0"
        );
        maximum_release(&hosted, &session, held, &data);
    }
}
