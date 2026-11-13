//! Original-context native provenance for the named capture entry. Borrowed
//! display is never parsed as authority. Only the authenticated complete
//! metadata witness supplies revision/time; no placeholder Generation/identity.
use chrono::Datelike;
use prisena_format_worker_runtime::{
    AdapterSourceAuthority, HdfsAllocationLoan, HdfsExecutionError, HdfsExecutionHandle,
    JobExecutionContext,
};
use prisena_parquet::capture_funding::CaptureProvenance;
use std::alloc::Layout;

pub(crate) enum InputError {
    Execution(HdfsExecutionError),
    Source,
    Time,
    Arithmetic,
    Allocation,
}
pub(super) struct NativeCaptureInputs<'a> {
    name: &'a str,
    path: &'a str,
    revision: String,
    modified: String,
    session: String,
    _loans: [HdfsAllocationLoan; 3],
}
impl<'a> NativeCaptureInputs<'a> {
    pub(super) fn derive(
        source: &'a AdapterSourceAuthority,
        job_id: &str,
        execution: &HdfsExecutionHandle,
        context: &JobExecutionContext,
    ) -> Result<Self, InputError> {
        context
            .validate_original_hdfs_execution(execution)
            .map_err(InputError::Execution)?;
        let (name, path) = source.reader_display().map_err(|_| InputError::Source)?;
        let witness = source
            .reader_content_witness()
            .map_err(|_| InputError::Source)?;
        let millis = i64::try_from(witness.modified()).map_err(|_| InputError::Time)?;
        let stamp = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(millis)
            .ok_or(InputError::Time)?;
        if !(0..=9999).contains(&stamp.year()) {
            return Err(InputError::Time);
        }
        let revision_bytes = b"hdfs-observed:".len() + 64;
        let session_bytes = b"session-"
            .len()
            .checked_add(job_id.len())
            .ok_or(InputError::Arithmetic)?;
        if session_bytes > 256
            || job_id.is_empty()
            || !job_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(InputError::Source);
        }
        // All three backing Layouts are admitted BEFORE any String is copied
        // or Chrono constructs its selected38-byte RFC3339 output workspace.
        let loans = [revision_bytes, 38, session_bytes]
            .map(|bytes| Layout::array::<u8>(bytes).map_err(|_| InputError::Arithmetic));
        let [revision_layout, time_layout, session_layout] = loans;
        let revision_loan = execution
            .reserve_working(revision_layout?)
            .map_err(InputError::Execution)?;
        let time_loan = execution
            .reserve_working(time_layout?)
            .map_err(InputError::Execution)?;
        let session_loan = execution
            .reserve_working(session_layout?)
            .map_err(InputError::Execution)?;
        let loans = [revision_loan, time_loan, session_loan];
        let mut revision = String::new();
        revision
            .try_reserve_exact(revision_bytes)
            .map_err(|_| InputError::Allocation)?;
        revision.push_str("hdfs-observed:");
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in witness.fingerprint() {
            revision.push(char::from(HEX[usize::from(byte >> 4)]));
            revision.push(char::from(HEX[usize::from(byte & 15)]));
        }
        let modified = stamp.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        if modified.capacity() > 38 {
            return Err(InputError::Time);
        }
        let mut session = String::new();
        session
            .try_reserve_exact(session_bytes)
            .map_err(|_| InputError::Allocation)?;
        session.push_str("session-");
        session.push_str(job_id);
        Ok(Self {
            name,
            path,
            revision,
            modified,
            session,
            _loans: loans,
        })
    }
    pub(super) fn provenance(&self) -> CaptureProvenance<'_> {
        CaptureProvenance {
            source_name: self.name,
            source_path: self.path,
            source_revision: &self.revision,
            modified_at: &self.modified,
        }
    }
    pub(super) fn session_id(&self) -> &str {
        &self.session
    }
}

pub(in crate::source) fn native_capture_inputs_source_layouts() -> [Layout; 4] {
    [
        Layout::new::<NativeCaptureInputs<'static>>(),
        Layout::new::<[HdfsAllocationLoan; 3]>(),
        Layout::new::<chrono::DateTime<chrono::Utc>>(),
        Layout::new::<InputError>(),
    ]
}
