//! Exercise a Format Worker through a real Host Workbench.
//!
//! In-process callers supply their assembled catalog and runtime adapter.
//! Spawned callers identify an explicit artifact and use native supervision.

mod operation;
mod transport;

use std::fmt;

use prisena_core::SelectedHostError;
use prisena_format_plugin_contract::grpc_wire::JobSnapshot;

pub use operation::{
    ClaimedQuery, ClaimedResult, consume_evidence, is_terminal, open, query_payload, read_evidence,
    segment_records, state, submit_open, wait_for,
};
pub use prisena_plugin_sdk::tabular_frame::decode_frame;
pub use transport::{HostedWorker, SpawnedWorker, acquire, register};

#[derive(Debug)]
pub enum HarnessError {
    Setup {
        stage: &'static str,
        message: String,
    },
    Host(SelectedHostError),
    Terminal {
        job_id: String,
        snapshot: Box<JobSnapshot>,
    },
    Timeout {
        job_id: String,
    },
    InvalidReply(&'static str),
    Decode(serde_json::Error),
}

impl HarnessError {
    fn setup(stage: &'static str, cause: impl fmt::Debug) -> Self {
        Self::Setup {
            stage,
            message: format!("{cause:?}"),
        }
    }
}

impl From<SelectedHostError> for HarnessError {
    fn from(error: SelectedHostError) -> Self {
        Self::Host(error)
    }
}

impl From<serde_json::Error> for HarnessError {
    fn from(error: serde_json::Error) -> Self {
        Self::Decode(error)
    }
}

impl fmt::Display for HarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setup { stage, message } => write!(f, "{stage}: {message}"),
            Self::Host(error) => write!(f, "{:?} ({})", error.code, error.subject),
            Self::Terminal { job_id, snapshot } => match &snapshot.failure {
                Some(failure) => write!(f, "{job_id}: {:?} ({:?})", failure.code, failure.subject),
                None => write!(f, "{job_id}: {:?}", state(snapshot)),
            },
            Self::Timeout { job_id } => write!(f, "Job {job_id} did not progress"),
            Self::InvalidReply(field) => write!(f, "invalid Worker reply: {field}"),
            Self::Decode(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for HarnessError {}
