//! Genuine constructor prerequisite probes, using the one existing TLS tracer.
use super::*;
use prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap;

#[test]
fn fixed_constructor_bootstrap_cold_then_warm_on_fresh_test_process() {
    const CHILD: &str = "PRISENA_FIXED_CTOR_BOOTSTRAP_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::fixed_constructor_bootstrap_cold_then_warm_on_fresh_test_process"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh bootstrap child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "fresh bootstrap child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    // These invocations use no source, fake Snapshot, callback P or user input.
    let (_, cold) = trace::capture(prepare_fixed_constructor_bootstrap);
    let (_, warm) = trace::capture(prepare_fixed_constructor_bootstrap);
    assert!(
        cold.count > 0,
        "fresh process must actually observe accessible fixed cache initialization"
    );
    assert_eq!(
        warm.count, 0,
        "same compiled schema/name cache force must allocate0 when warm"
    );
    eprintln!(
        "fixed constructor accessible cache cold {} requests/{} bytes {:?}; warm {} requests/{} bytes",
        cold.count,
        cold.bytes,
        &cold.requests[..cold.count],
        warm.count,
        warm.bytes
    );
    // Private core ARROW_HANDLER is not forceable; no fabricated table is used.
    // Its first genuine constructor access stays separately inventoried, not
    // inferred by subtracting arbitrary cold/warm constructor totals.
}

#[test]
fn real_borrowed_constructor_keeps_source_for_encoded_root_and_schema_8192() {
    let source = Source::new();
    let old = table(&source, 1, false, false, false);
    let commit = old.join("_delta_log/00000000000000000000.json");
    let lines = std::fs::read_to_string(&commit).unwrap();
    let mut actions = lines
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();
    let schema = actions[1]["metaData"]["schemaString"].as_str().unwrap();
    let mut padded = schema.to_owned();
    padded.extend(std::iter::repeat_n(' ', 8192 - padded.len()));
    actions[1]["metaData"]["schemaString"] = serde_json::Value::String(padded);
    let bytes = actions
        .into_iter()
        .map(|v| v.to_string() + "\n")
        .collect::<String>();
    assert!(bytes.len() <= 32768);
    std::fs::write(&commit, bytes).unwrap();
    // This same combined root previously failed native token-shape admission.
    // Exercise the actual submitted Open and constructor after the encoding fix;
    // preserve the original read-only source and prior-payment requirements.
    let root = source.root.join("reconciled %2F #? 列");
    std::fs::rename(old, &root).unwrap();
    let root = root.canonicalize().unwrap();
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (session, _) =
        open_table(&metadata_host, &root, "encoded-constructor-root", b"{}").unwrap();
    let held = inbox.take().unwrap();
    for offset in [0, (1_u64 << 53) - 1] {
        assert_eq!(run_held(held.clone(), offset).rounds, 2);
    }
    let data = root.join("part.parquet");
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    drop(held);
    wait_source_closed(&data);
    assert!(metadata_host.connection.is_live());
}
