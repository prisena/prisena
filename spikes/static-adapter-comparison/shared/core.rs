use std::path::PathBuf;
use std::sync::Arc;

use comparison_contract::{AdapterFailure, Factory, Request, Result, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
struct OpenState {
    session: Option<Arc<dyn Session>>,
    session_number: u64,
    commands: usize,
}
/// Small, real Session registry. Its source grant is constructor-owned.
pub struct Host {
    source: PathBuf,
    factory: Arc<dyn Factory>,
    state: Mutex<OpenState>,
}
impl Host {
    fn with_factory(source: PathBuf, factory: Arc<dyn Factory>) -> Result<Self> {
        let source = source.canonicalize().map_err(|e| e.to_string())?;
        if !source.is_dir() {
            return Err("authorized fixture must be a directory".into());
        }
        Ok(Self {
            source,
            factory,
            state: Mutex::new(OpenState {
                session: None,
                session_number: 0,
                commands: 0,
            }),
        })
    }
    pub async fn dispatch(&self, request: Request) -> Result<Value> {
        if request.format != self.factory.format() {
            return Err("unregistered format".into());
        }
        if serde_json::to_vec(&request.arguments)
            .map_err(|e| e.to_string())?
            .len()
            > 64 * 1024
        {
            return Err("arguments exceed 64 KiB".into());
        }
        // One admitted operation at a time, including Open and Query. The
        // failed-session path drops the adapter; there is no timeout reuse claim.
        let mut state = self.state.lock().await;
        if state.commands >= 64 {
            return Err("prototype command budget exhausted".into());
        }
        state.commands += 1;
        if request.operation == "open" {
            serde_json::from_value::<Empty>(request.arguments).map_err(|e| e.to_string())?;
            if request.session_id.is_some() || state.session.is_some() {
                return Err("already open or unexpected Session id".into());
            }
            let session = self.factory.open(self.source.clone()).await?;
            let overview = session.dispatch("overview", json!({})).await?;
            state.session_number += 1;
            state.session = Some(session);
            return Ok(
                json!({"sessionId":format!("comparison-session-{}",state.session_number),"overview":overview}),
            );
        }
        let expected = format!("comparison-session-{}", state.session_number);
        if request.session_id.as_deref() != Some(expected.as_str()) || state.session.is_none() {
            return Err("unknown or closed Session".into());
        }
        if request.operation == "close" {
            serde_json::from_value::<Empty>(request.arguments).map_err(|e| e.to_string())?;
            state.session.take();
            return Ok(json!({"closed":true}));
        }
        let result = state
            .session
            .as_ref()
            .expect("checked")
            .dispatch(&request.operation, request.arguments)
            .await;
        if result
            .as_ref()
            .err()
            .is_some_and(AdapterFailure::discards_session)
        {
            state.session.take();
        }
        result
    }
}
