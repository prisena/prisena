//! Control: the host constructs and depends on the real implementation.
include!("../../shared/core.rs");
impl Host {
    pub fn new(source: PathBuf) -> Result<Self> {
        Self::with_factory(source, Arc::new(comparison_paimon_adapter::PaimonFactory))
    }
}
