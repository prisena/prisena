//! Candidate: the host depends only on the neutral interface.
include!("../../shared/core.rs");
impl Host {
    pub fn new(source: PathBuf, factory: Arc<dyn Factory>) -> Result<Self> {
        Self::with_factory(source, factory)
    }
}
