use prisena_format_worker_runtime::{AdapterFailure, DeveloperDetailStorage, JobExecutionContext};
use std::error::Error;

/// Attribute a failure to the mapper and preserve its eligible local cause.
/// Each cause must have a reviewed `Display` that streams without unbounded
/// intermediate work or storage. The writer can only bound what reaches it.
pub trait ResultFailureExt<T> {
    #[track_caller]
    fn map_failure_with_cause(
        self,
        code: &str,
        subject: &str,
        context: &JobExecutionContext,
        storage: DeveloperDetailStorage,
    ) -> Result<T, AdapterFailure>;
}

impl<T, E: Error> ResultFailureExt<T> for Result<T, E> {
    fn map_failure_with_cause(
        self,
        code: &str,
        subject: &str,
        context: &JobExecutionContext,
        storage: DeveloperDetailStorage,
    ) -> Result<T, AdapterFailure> {
        match self {
            Ok(value) => Ok(value),
            Err(cause) => Err(AdapterFailure::from_cause(
                code, subject, context, storage, &cause,
            )),
        }
    }
}
