use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCode {
    InvalidLimits,
    InvalidIdentifier,
    InvalidProjection,
    CapacityExceeded,
    AllocationFailed,
    AccountingUnavailable,
    CounterOverflow,
    UnsupportedPlatform,
    WrongSourceKind,
    SourceTooLarge,
    SourceChanged,
    Cancelled,
    DeadlineExceeded,
    NativeUnavailable,
    NativeVersionMismatch,
    NativeConfiguration,
    NativeOpen,
    NativeQuery,
    NativeProtocol,
    CatalogLimit,
    UnsupportedCatalog,
    UnsupportedRows,
    NativeOwnerLimit,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidLimits => "duckdbInvalidLimits",
            Self::InvalidIdentifier => "duckdbInvalidIdentifier",
            Self::InvalidProjection => "duckdbInvalidProjection",
            Self::CapacityExceeded => "duckdbManagedCapacityExceeded",
            Self::AllocationFailed => "duckdbManagedAllocationFailed",
            Self::AccountingUnavailable => "duckdbManagedAccountingUnavailable",
            Self::CounterOverflow => "duckdbCounterOverflow",
            Self::UnsupportedPlatform => "duckdbUnsupportedPlatform",
            Self::WrongSourceKind => "duckdbReadOnlySourceRequired",
            Self::SourceTooLarge => "duckdbSourceTooLarge",
            Self::SourceChanged => "sourceChanged",
            Self::Cancelled => "cancelled",
            Self::DeadlineExceeded => "duckdbDeadlineExceeded",
            Self::NativeUnavailable => "duckdbNativeUnavailable",
            Self::NativeVersionMismatch => "duckdbNativeVersionMismatch",
            Self::NativeConfiguration => "duckdbNativeConfiguration",
            Self::NativeOpen => "duckdbNativeOpen",
            Self::NativeQuery => "duckdbNativeQuery",
            Self::NativeProtocol => "duckdbNativeProtocol",
            Self::CatalogLimit => "duckdbCatalogLimit",
            Self::UnsupportedCatalog => "duckdbUnsupportedCatalog",
            Self::UnsupportedRows => "duckdbRowsUnavailable",
            Self::NativeOwnerLimit => "duckdbNativeOwnerLimit",
        }
    }
}

/// Errors use fixed inline storage, including native diagnostic prefixes.
/// Returning an error cannot create an unadmitted heap allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Error {
    pub code: ErrorCode,
    pub subject: &'static str,
    diagnostic: [u8; 80],
    diagnostic_len: u8,
    pub diagnostic_truncated: bool,
}

impl Error {
    pub const fn new(code: ErrorCode, subject: &'static str) -> Self {
        Self {
            code,
            subject,
            diagnostic: [0; 80],
            diagnostic_len: 0,
            diagnostic_truncated: false,
        }
    }

    pub fn with_diagnostic(mut self, text: &str) -> Self {
        let mut end = text.len().min(self.diagnostic.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.diagnostic[..end].copy_from_slice(&text.as_bytes()[..end]);
        self.diagnostic_len = end as u8;
        self.diagnostic_truncated = end < text.len();
        self
    }

    pub fn diagnostic(&self) -> &str {
        // Only with_diagnostic writes these bytes, at a UTF-8 boundary.
        std::str::from_utf8(&self.diagnostic[..usize::from(self.diagnostic_len)]).unwrap_or("")
    }

    #[cfg(feature = "native")]
    pub(crate) fn with_native_prefix(mut self, text: &str, truncated: bool) -> Self {
        self = self.with_diagnostic(text);
        self.diagnostic_truncated |= truncated;
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.code.as_str(), self.subject)?;
        if !self.diagnostic().is_empty() {
            write!(f, ": {}", self.diagnostic())?;
        }
        Ok(())
    }
}
impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_truncation_is_utf8_and_needs_no_error_box() {
        let e = Error::new(ErrorCode::NativeQuery, "catalog").with_diagnostic(&"β".repeat(50));
        assert_eq!(e.diagnostic().len(), 80);
        assert!(e.diagnostic_truncated);
        assert!(std::mem::size_of::<Error>() <= 128);
    }
}
