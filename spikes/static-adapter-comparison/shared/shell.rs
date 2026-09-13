use comparison_contract::{AdapterFailure, Request};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{State, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn format_command(state: State<'_, kernel::Host>, request: Request) -> Result<Value, String> {
    state
        .dispatch(request)
        .await
        .map_err(AdapterFailure::into_safe_message)
}

/// Exercise the real generated command registration/argument decoding/response
/// serialization through Tauri MockRuntime. This is not a native GUI gate.
fn exercise(host: kernel::Host) -> Result<Value, String> {
    let app = mock_builder()
        .manage(host)
        .invoke_handler(tauri::generate_handler![format_command])
        .build(mock_context(noop_assets()))
        .map_err(|e| e.to_string())?;
    let window = WebviewWindowBuilder::new(&app, "comparison", WebviewUrl::default())
        .build()
        .map_err(|e| e.to_string())?;
    let call = |operation: &str,
                session: Option<&str>,
                arguments: Value|
     -> Result<Value, String> {
        let request = InvokeRequest {
            cmd: "format_command".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("static IPC URL"),
            body: InvokeBody::Json(json!({"request":{
                "format":"paimon", "operation":operation, "sessionId":session, "arguments":arguments
            }})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&window, request)
            .map_err(|e| e.to_string())?
            .deserialize::<Value>()
            .map_err(|e| e.to_string())
    };
    // The IPC side cannot choose a path; only the native construction grants it.
    if call("open", None, json!({"path":"/tmp/unauthorized"})).is_ok() {
        return Err("renderer path argument was accepted".into());
    }
    let opened = call("open", None, json!({}))?;
    let session = opened["sessionId"].as_str().ok_or("missing Session id")?;
    let current = call("currentRevision", Some(session), json!({}))?;
    let target = call(
        "quickLook",
        Some(session),
        json!({"subject":{"kind":"target"},"detail":"all"}),
    )?;
    let find_identity = |collection: &str, kind: &str, key: &str| -> Result<String, String> {
        target[collection]
            .as_array()
            .ok_or("missing Quick Look collection")?
            .iter()
            .find_map(|item| {
                let identity = &item["identity"];
                (identity["kind"] == kind)
                    .then(|| identity[key].as_str())
                    .flatten()
                    .map(str::to_string)
            })
            .ok_or_else(|| format!("fixture lacks {kind} identity"))
    };
    let partition = find_identity("rows", "paimonPartition", "partitionReference")?;
    let bucket = find_identity("cells", "paimonBucket", "bucketCoordinateReference")?;
    let partition = call(
        "quickLook",
        Some(session),
        json!({"subject":{"kind":"paimonPartition","partitionReference":partition},"detail":"all"}),
    )?;
    let bucket = call(
        "quickLook",
        Some(session),
        json!({"subject":{"kind":"paimonBucket","bucketCoordinateReference":bucket},"detail":"all"}),
    )?;
    let query = call(
        "query",
        Some(session),
        json!({"sql":"SELECT COUNT(*) AS row_count, SUM(id) AS id_sum FROM data"}),
    )?;
    let rows = call(
        "query",
        Some(session),
        json!({"sql":"SELECT id, name FROM data ORDER BY id, name"}),
    )?;
    if query["runId"] == rows["runId"] {
        return Err("Query identities were reused".into());
    }
    for result in [&query, &rows] {
        let artifacts = result["planEvidence"]["artifacts"]
            .as_array()
            .ok_or("missing native plan")?;
        if artifacts.len() != 4
            || !artifacts
                .iter()
                .any(|a| a["phase"]["nativeId"] == "physical.executed")
        {
            return Err("missing exact executed native plan".into());
        }
    }
    let aggregate_count = query["rows"][0][0]
        .as_str()
        .ok_or("missing count")?
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    if rows["totalRows"].as_u64() != Some(aggregate_count)
        || rows["rows"]
            .as_array()
            .is_none_or(|r| r.len() != aggregate_count.min(32) as usize)
    {
        return Err("Run stream not completely drained with bounded retention".into());
    }
    let mut rejected = Vec::new();
    for sql in [
        "DELETE FROM data",
        "CREATE TABLE forbidden AS SELECT * FROM data",
        "COPY data TO '/tmp/prisena-static-forbidden.parquet' STORED AS PARQUET",
    ] {
        rejected.push(
            call("query", Some(session), json!({"sql":sql}))
                .err()
                .ok_or("write statement accepted")?,
        );
    }
    let retained_again = call(
        "quickLook",
        Some(session),
        json!({"subject":{"kind":"target"},"detail":"all"}),
    )?;
    if retained_again != target {
        return Err("live Query changed retained Quick Look".into());
    }
    let closed = call("close", Some(session), json!({}))?;
    if call("currentRevision", Some(session), json!({})).is_ok() {
        return Err("closed Session still resolved".into());
    }
    Ok(
        json!({"prototype":true,"ipc":"tauri-mock-runtime","opened":opened,"current":current,"target":target,"partition":partition,"bucket":bucket,"query":query,"rows":rows,"rejectedWrites":rejected,"closed":closed}),
    )
}
