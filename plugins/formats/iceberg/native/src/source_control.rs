//! Concrete staged original-Open payments. This owns no second runtime/pool.
//! It does not install itself in a factory or certify process bootstrap,
//! constructor/error completeness, source provenance or native acceptance.
use std::fmt;

use prisena_capture::{CaptureFailure, CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_ocf::complete::CompleteControl;

use super::ocf_import::{Control, OfficialInput};
use super::official_quote::{list_v2, manifest_metadata, writer_header};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnfinishedStage {
    TableMetadata,
    Manifest,
}
#[derive(Debug)]
pub enum SourceControlFailure {
    Runtime(CaptureFailure),
    Current(AdapterFailure),
    Writer(writer_header::Error),
    Metadata(manifest_metadata::Error),
    List(list_v2::Error),
    Unfinished(UnfinishedStage),
    Arithmetic,
}
impl fmt::Display for SourceControlFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => error.fmt(f),
            Self::Current(error) => write!(f, "{}: {}", error.code, error.subject),
            Self::Writer(_) => {
                f.write_str("Writer Header is outside the supported source-quote family")
            }
            Self::Metadata(_) => {
                f.write_str("Manifest metadata is outside the supported source-quote family")
            }
            Self::List(_) => {
                f.write_str("Manifest list is outside the supported V2 source-quote family")
            }
            Self::Unfinished(UnfinishedStage::TableMetadata) => {
                f.write_str("Original TableMetadata constructor quote is unfinished")
            }
            Self::Unfinished(UnfinishedStage::Manifest) => {
                f.write_str("Original Manifest constructor quote is unfinished")
            }
            Self::Arithmetic => f.write_str("Official constructor quote overflow"),
        }
    }
}
impl std::error::Error for SourceControlFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            _ => None,
        }
    }
}
enum Current {
    Job(JobExecutionContext),
    #[cfg(test)]
    Fixture,
}
/// Caller supplies the one actual Open CaptureRuntime and actual Job context.
/// Runtime clones keep account identity; only live reservations/committed SDK
/// retention are payment. This value never enters a retained Session.
///
/// Only the three source-derived stages below are implemented. Their process
/// bootstrap/callback/source/cohort gates remain separate. No finite fixture
/// scope substitutes for an unfinished TableMetadata/Manifest quote.
pub struct OriginalCaptureControl {
    runtime: CaptureRuntime,
    current: Current,
}
impl OriginalCaptureControl {
    pub fn new(runtime: CaptureRuntime, context: JobExecutionContext) -> Self {
        Self {
            runtime,
            current: Current::Job(context),
        }
    }
    pub fn runtime(&self) -> &CaptureRuntime {
        &self.runtime
    }
    #[cfg(test)]
    pub(crate) fn fixture(runtime: CaptureRuntime) -> Self {
        Self {
            runtime,
            current: Current::Fixture,
        }
    }
}
impl CompleteControl for OriginalCaptureControl {
    type Error = SourceControlFailure;
    type Permit = CaptureReservation;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.runtime
            .check_live()
            .map_err(SourceControlFailure::Runtime)?;
        match &self.current {
            Current::Job(context) => context
                .authorize_read_attempt()
                .map_err(SourceControlFailure::Current),
            #[cfg(test)]
            Current::Fixture => Ok(()),
        }
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        self.runtime
            .reserve(ResourceDelta::default().working_bytes(bytes))
            .map_err(SourceControlFailure::Runtime)
    }
}
impl Control for OriginalCaptureControl {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Self::Error> {
        self.checkpoint()?;
        let bytes = match input {
            OfficialInput::WriterSchema { header } => {
                writer_header::quote(header)
                    .map_err(SourceControlFailure::Writer)?
                    .total
            }
            OfficialInput::ManifestMetadata { header } => {
                manifest_metadata::quote(header)
                    .map_err(SourceControlFailure::Metadata)?
                    .total
            }
            OfficialInput::ManifestList {
                writer,
                values,
                version,
            } => {
                list_v2::quote(writer, values, version)
                    .map_err(SourceControlFailure::List)?
                    .total
            }
            OfficialInput::TableMetadata { .. } => {
                return Err(SourceControlFailure::Unfinished(
                    UnfinishedStage::TableMetadata,
                ));
            }
            OfficialInput::Manifest { .. } => {
                return Err(SourceControlFailure::Unfinished(UnfinishedStage::Manifest));
            }
        };
        let bytes = u64::try_from(bytes).map_err(|_| SourceControlFailure::Arithmetic)?;
        // This actual original runtime reservation happens before the caller's
        // constructor. The importer rechecks both liveness sources afterward.
        self.reserve_working(bytes)
    }
}
