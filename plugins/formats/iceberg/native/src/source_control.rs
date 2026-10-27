//! Concrete original-Open payments used by normal metadata factory source.
//! This owns no second runtime/pool and does not certify process bootstrap,
//! constructor/error completeness, source provenance or native acceptance.
use std::fmt;

use prisena_capture::{CaptureFailure, CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_ocf::complete::CompleteControl;

use super::ocf_import::{Control, OfficialInput};
use super::official_quote::{list_v2, manifest, manifest_metadata, table_metadata, writer_header};

#[derive(Debug)]
pub enum SourceControlFailure {
    Runtime(CaptureFailure),
    Current(AdapterFailure),
    Writer(writer_header::Error),
    Table(table_metadata::Error),
    Metadata(manifest_metadata::Error),
    List(list_v2::Error),
    Manifest(manifest::Error),
    Arithmetic,
    Bootstrap(super::official_quote::bootstrap::BootstrapError),
}
impl fmt::Display for SourceControlFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => error.fmt(f),
            Self::Bootstrap(error) => error.fmt(f),
            Self::Current(error) => write!(f, "{}: {}", error.code, error.subject),
            Self::Writer(_) => {
                f.write_str("Writer Header is outside the supported source-quote family")
            }
            Self::Metadata(_) => {
                f.write_str("Manifest metadata is outside the supported source-quote family")
            }
            Self::List(_) => {
                f.write_str("Manifest list is outside the supported V1/V2 source-quote family")
            }
            Self::Table(_) => {
                f.write_str("Table metadata is outside the supported V1/V2 source-quote family")
            }
            Self::Manifest(_) => {
                f.write_str("Manifest is outside the supported source-quote family")
            }
            Self::Arithmetic => f.write_str("Official constructor quote overflow"),
        }
    }
}
impl std::error::Error for SourceControlFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            Self::Bootstrap(error) => Some(error),
            _ => None,
        }
    }
}
#[cfg_attr(
    test,
    expect(
        clippy::large_enum_variant,
        reason = "Keep the original inline Job context; the zero-sized fixture is test-only and must not add a heap allocation"
    )
)]
enum Current {
    Job(JobExecutionContext),
    #[cfg(test)]
    Fixture,
}
/// Caller supplies the one actual Open CaptureRuntime and actual Job context.
/// Runtime clones keep account identity; only live reservations/committed SDK
/// retention are payment. This value never enters a retained Session.
///
/// Five explicit intermediate source families below are implemented. Their process
/// bootstrap/callback/source/cohort gates remain separate. No finite fixture
/// scope substitutes for V1 resolver, wider partitioned/nested or evolved-bound families.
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
    /// Borrow only the receiver issued to this control's actual Open Job.
    /// No original Job/context is carried into the resulting payload owner.
    pub(crate) fn open_result_receiver(
        &self,
    ) -> Option<&prisena_format_worker_runtime::OpenResultReceiver> {
        match &self.current {
            Current::Job(context) => context.open_result_receiver(),
            #[cfg(test)]
            Current::Fixture => None,
        }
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
                if version == iceberg::spec::FormatVersion::V1 {
                    let canonical = super::official_quote::bootstrap::ensure_v1_schema()
                        .map_err(SourceControlFailure::Bootstrap)?;
                    list_v2::quote_v1(writer, values, canonical)
                        .map_err(SourceControlFailure::List)?
                        .total
                } else {
                    list_v2::quote(writer, values, version)
                        .map_err(SourceControlFailure::List)?
                        .total
                }
            }
            OfficialInput::TableMetadata { source, inspection } => {
                table_metadata::quote(source, inspection)
                    .map_err(SourceControlFailure::Table)?
                    .total
            }
            OfficialInput::Manifest {
                writer,
                metadata,
                values,
                parent,
            } => {
                manifest::quote(writer, metadata, values, parent)
                    .map_err(SourceControlFailure::Manifest)?
                    .total
            }
        };
        let bytes = u64::try_from(bytes).map_err(|_| SourceControlFailure::Arithmetic)?;
        // This actual original runtime reservation happens before the caller's
        // constructor. The importer rechecks both liveness sources afterward.
        self.reserve_working(bytes)
    }
}

/// Source-free CompleteControl for a real current retained-projection callback.
/// It holds no Session/source/old Open runtime/Query task and performs no I/O.
pub struct RetainedProjectionControl<'a> {
    current: &'a prisena_format_worker_runtime::RetainedProjectionContext,
}
impl<'a> RetainedProjectionControl<'a> {
    pub fn new(current: &'a prisena_format_worker_runtime::RetainedProjectionContext) -> Self {
        Self { current }
    }
}
impl CompleteControl for RetainedProjectionControl<'_> {
    type Error = prisena_format_worker_runtime::ProjectionMemoryError;
    type Permit = prisena_format_worker_runtime::RetainedProjectionPermit;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.current.checkpoint()
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        self.current.reserve(bytes)
    }
}
