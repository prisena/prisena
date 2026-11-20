//! A Job's range reader and the source facts supplied by its Host.

use std::time::Instant;

use prisena_format_plugin_contract::grpc_wire::RangeSourceFacts;
use prisena_format_worker_runtime::source_range::{RangeClient, RangeReadError};
use prisena_format_worker_runtime::{AdapterFailure, AdapterSourceAuthority, JobExecutionContext};

pub struct RangeSource {
    client: RangeClient,
    facts: RangeSourceFacts,
    length: u64,
}

impl RangeSource {
    pub fn for_job(
        source: &AdapterSourceAuthority,
        context: &JobExecutionContext,
    ) -> Result<Self, AdapterFailure> {
        let missing = || AdapterFailure::new("sourceUnavailable", "range-channel");
        let facts = source.range_facts().ok_or_else(missing)?.clone();
        let length = facts.source_length.ok_or_else(missing)?;
        let client = context.range_client().ok_or_else(missing)?.clone();
        Ok(Self {
            client,
            facts,
            length,
        })
    }

    pub fn facts(&self) -> &RangeSourceFacts {
        &self.facts
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn deadline(&self) -> Instant {
        self.client.deadline()
    }

    pub async fn read_range(&self, offset: u64, length: usize) -> Result<Vec<u8>, AdapterFailure> {
        self.client
            .read_range(offset, length)
            .await
            .map_err(range_failure)
    }
}

fn range_failure(failure: RangeReadError) -> AdapterFailure {
    let (code, subject) = match failure {
        RangeReadError::Failed(failure) => failure.operation_labels(),
        RangeReadError::Canceled => return AdapterFailure::canceled(),
        RangeReadError::Deadline => ("readDeadlineExceeded", "source"),
        RangeReadError::Protocol => ("sourceProtocolError", "source"),
        RangeReadError::Closed => ("sourceUnavailable", "range-channel"),
        RangeReadError::InvalidRange => ("invalidReadRange", "source"),
        RangeReadError::Allocation => ("resourceLimit", "range-buffer"),
    };
    AdapterFailure::new(code, subject)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::range_channel::{Failure, FailureCode, LimitAxis};

    #[test]
    fn failed_read_keeps_the_frame_limit_and_unexplained_close_names_the_channel() {
        let refused = range_failure(RangeReadError::Failed(Failure {
            code: FailureCode::Limit,
            axis: Some(LimitAxis::WireBytes),
        }));
        assert_eq!(refused.code, "readByteLimit");
        assert_eq!(refused.subject, "wire-bytes");
        let closed = range_failure(RangeReadError::Closed);
        assert_eq!(closed.code, "sourceUnavailable");
        assert_eq!(closed.subject, "range-channel");
    }
}
