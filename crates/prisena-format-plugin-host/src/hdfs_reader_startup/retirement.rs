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

/// No constructor yet: the future actual sole blocking-runner JoinHandle must
/// produce this only after join and retirement of its own backing. Reader exit
/// alone, Future Drop or a decoded terminal cannot create it.
pub struct ReaderRunnerJoined {
    correlation: Correlation,
}
impl ReaderRunnerJoined {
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
impl AuthenticatedReaderValuesReleased {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
