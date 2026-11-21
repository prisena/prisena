//! Shared inline Open count-before-encode seam, factored from H5a's design.
//! One common Rust model, no format DOM, deferred Job or source read. Original
//! Open C pays this quote and every contributing model until BOTH passes end.
use super::*;
use prisena_model::document::OpenDocumentResultV1;
use std::io::{self, Write};
pub(crate) const RESULT_BYTES: usize = 2 * 1024 * 1024;
fn limited(axis: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiDocumentLimit", axis)
}
/// serde_json 1.0.151 error.rs: ErrorImpl = ErrorCode + line + column;
/// largest ErrorCode payload is Box<str> or io::Error. One pointer-sized tag
/// slot plus separately aligned payload bounds the fixed counting I/O error.
/// This prices Rust requests, excludes allocator/RSS, and creates no error.
fn error_bytes() -> Result<usize, AdapterFailure> {
    if size_of::<usize>() != 8
        || std::mem::align_of::<io::Error>() > 8
        || std::mem::align_of::<Box<str>>() > 8
    {
        return Err(limited("serializer-layout"));
    }
    let payload = size_of::<io::Error>()
        .max(size_of::<Box<str>>())
        .div_ceil(8);
    Ok((payload + 3) * 8)
}
pub(crate) fn working_quote() -> Result<u64, AdapterFailure> {
    // Exact-capacity output + result_payload's possible shrink/move overlap.
    Ok((2 * RESULT_BYTES + error_bytes()?) as u64)
}
struct Writer<'a, C> {
    bytes: usize,
    maximum: usize,
    check: &'a mut C,
    output: Option<&'a mut Vec<u8>>,
    original: Option<AdapterFailure>,
    exceeded: bool,
}
impl<C: FnMut() -> Result<(), AdapterFailure>> Write for Writer<'_, C> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.original.is_some() || self.exceeded {
            return Err(io::ErrorKind::WriteZero.into());
        }
        for _ in 0..bytes.len().div_ceil(1024).max(1) {
            if let Err(original) = (self.check)() {
                self.original = Some(original);
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        let Some(next) = self
            .bytes
            .checked_add(bytes.len())
            .filter(|n| *n <= self.maximum)
        else {
            self.exceeded = true;
            return Err(io::ErrorKind::WriteZero.into());
        };
        if let Some(output) = self.output.as_mut() {
            if next > output.capacity() {
                self.exceeded = true;
                return Err(io::ErrorKind::WriteZero.into());
            }
            output.extend_from_slice(bytes);
        }
        self.bytes = next;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn pass(
    result: &OpenDocumentResultV1,
    maximum: usize,
    output: Option<&mut Vec<u8>>,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<usize, AdapterFailure> {
    let mut writer = Writer {
        bytes: 0,
        maximum,
        check,
        output,
        original: None,
        exceeded: false,
    };
    let encoded = serde_json::to_writer(&mut writer, result);
    if let Some(original) = writer.original {
        drop(encoded);
        return Err(original);
    }
    if writer.exceeded {
        drop(encoded);
        return Err(AdapterFailure::new("resultTooLarge", "hudi-document"));
    }
    encoded.map_err(|error| {
        let explanation = match error.classify() {
            serde_json::error::Category::Io => "The Hudi Inspection Document could not be written",
            _ => "The Hudi Inspection Document could not be encoded as JSON",
        };
        AdapterFailure::new("privateResult", "serialization")
            .with_static_developer_detail(explanation)
    })?;
    Ok(writer.bytes)
}
fn allocate_output(expected: usize) -> Result<Vec<u8>, AdapterFailure> {
    #[cfg(test)]
    CONSTRUCTORS.with(|n| n.set(n.get() + 1));
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(expected)
        .map_err(|_| limited("result-allocation"))?;
    if bytes.capacity() != expected {
        return Err(limited("result-capacity"));
    }
    Ok(bytes)
}
pub(crate) fn encode_open(
    overview: DocumentOverviewV1,
    document: InspectionDocumentV1,
    allowance: u64,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Vec<u8>, AdapterFailure> {
    check()?;
    let result = OpenDocumentResultV1::new(overview, document);
    result
        .validate()
        .map_err(|e| AdapterFailure::new("invalidDocument", e.code))?;
    check()?;
    let maximum =
        usize::try_from(allowance.min(RESULT_BYTES as u64)).map_err(|_| limited("result-bytes"))?;
    let expected = pass(&result, maximum, None, &mut check)?;
    check()?;
    let mut bytes = allocate_output(expected)?;
    let actual = pass(&result, expected, Some(&mut bytes), &mut check)?;
    if actual != expected || bytes.len() != expected {
        return Err(limited("result-serialization"));
    }
    check()?;
    Ok(bytes)
}
#[cfg(test)]
thread_local! { pub(super) static CONSTRUCTORS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
#[path = "document_encoding_tests.rs"]
mod tests;
