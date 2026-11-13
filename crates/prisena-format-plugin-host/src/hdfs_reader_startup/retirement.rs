//! Native startup retirement facts. None can be decoded from a peer frame.
use prisena_format_plugin_contract::hdfs_reader::Correlation;

/// The actual pre-spawn guard observed no child and all its local startup
/// owners have dropped. This is explicitly not an observed process reap.
pub struct ReaderStartupLocalRetired {
    pub(super) correlation: Correlation,
}
impl ReaderStartupLocalRetired {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// The authenticated original Format channel matched the complete original
/// VALUES partition. Source, WORK and notification control remain separate
/// facts; the full Correlation includes the original funding identity.
pub struct AuthenticatedReaderValuesReleased {
    correlation: Correlation,
}

/// Independent original Format execution retirement. Only the authenticated
/// original channel may establish actual blocking join and driver/control
/// backing retirement. Neither terminal nor last values implies this fact.
pub struct AuthenticatedReaderWorkRetired {
    pub(crate) correlation: Correlation,
}
impl AuthenticatedReaderWorkRetired {
    pub(crate) fn from_native_channel(
        original: prisena_format_plugin_contract::reader_partition::ReaderWorkRetired,
    ) -> Self {
        Self {
            correlation: original.correlation,
        }
    }
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// The native sole Format process waiter plus original subscription binding,
/// not channel EOF, supplied PID/epoch text, or a Reader process receipt.
pub struct AuthenticatedReaderFormatEpochReaped {
    pub(crate) correlation: Correlation,
}
impl AuthenticatedReaderFormatEpochReaped {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// Local subscription/callback storage has physically retired after it stopped
/// producing notifications. A remote release cannot prove its own receiver's
/// backing destruction or return the receiver's original queue slot.
pub struct ReaderSettlementControlRetired {
    pub(crate) correlation: Correlation,
}
impl ReaderSettlementControlRetired {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
impl AuthenticatedReaderValuesReleased {
    pub(crate) fn from_native_channel(
        original: prisena_format_plugin_contract::reader_partition::ReaderAliasesReleased,
    ) -> Self {
        Self {
            correlation: original.correlation,
        }
    }
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
