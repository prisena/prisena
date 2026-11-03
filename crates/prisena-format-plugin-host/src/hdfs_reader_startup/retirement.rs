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

/// No constructor yet: the authenticated original Format channel must prove
/// all pending-right/range/control/value aliases retired, bound to the actual
/// original partition nonce/readiness before minting this one-use fact. The
/// full Correlation includes the original unique funding partition identity.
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
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
