use comparison_core_injected as kernel;
include!("../../shared/shell.rs");
pub fn run(
    source: std::path::PathBuf,
    factory: std::sync::Arc<dyn comparison_contract::Factory>,
) -> Result<Value, String> {
    exercise(
        kernel::Host::new(source, factory)
            .map_err(comparison_contract::AdapterFailure::into_safe_message)?,
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use comparison_contract::{AdapterFailure, Factory, Reply, Session};
    use serde_json::{Value, json};
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    use super::kernel;

    struct FailureFactory;

    impl Factory for FailureFactory {
        fn format(&self) -> &'static str {
            "paimon"
        }

        fn open(&self, _source: PathBuf) -> Reply<'_, Arc<dyn Session>> {
            Box::pin(async { Ok(Arc::new(FailureSession) as Arc<dyn Session>) })
        }
    }

    struct FailureSession;

    impl Session for FailureSession {
        fn dispatch<'a>(&'a self, operation: &'a str, arguments: Value) -> Reply<'a, Value> {
            Box::pin(async move {
                if arguments != json!({}) {
                    return Err(AdapterFailure::reusable("unexpected test arguments"));
                }
                match operation {
                    "overview" => Ok(json!({"fixture":"typed-failure"})),
                    "probe" => Ok(json!({"alive":true})),
                    "reusableFailure" => Err(AdapterFailure::reusable("safe reusable failure")),
                    "discardFailure" => {
                        Err(AdapterFailure::discard_session("safe discard failure"))
                    }
                    _ => Err(AdapterFailure::reusable("unsupported test operation")),
                }
            })
        }
    }

    #[test]
    fn typed_failure_controls_session_lifetime_and_only_safe_messages_cross_tauri() {
        let host = kernel::Host::new(std::env::temp_dir(), Arc::new(FailureFactory)).unwrap();
        let app = mock_builder()
            .manage(host)
            .invoke_handler(tauri::generate_handler![super::format_command])
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, "typed-failure", WebviewUrl::default())
            .build()
            .unwrap();
        let invoke = |operation: &str, session_id: Option<&str>| -> Result<Value, Value> {
            let request = InvokeRequest {
                cmd: "format_command".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(json!({"request":{
                    "format":"paimon",
                    "operation":operation,
                    "sessionId":session_id,
                    "arguments":{}
                }})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            };
            get_ipc_response(&window, request).and_then(|body| {
                body.deserialize::<Value>()
                    .map_err(|error| json!(error.to_string()))
            })
        };

        let opened = invoke("open", None).unwrap();
        let session_id = opened["sessionId"].as_str().unwrap();

        assert_eq!(
            invoke("reusableFailure", Some(session_id)),
            Err(json!("safe reusable failure"))
        );
        assert_eq!(
            invoke("probe", Some(session_id)).unwrap(),
            json!({"alive":true})
        );

        assert_eq!(
            invoke("discardFailure", Some(session_id)),
            Err(json!("safe discard failure"))
        );
        assert_eq!(
            invoke("probe", Some(session_id)),
            Err(json!("unknown or closed Session"))
        );
    }
}
