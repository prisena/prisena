//! Independent public-type compatibility probe, with no application authority.

pub const SOURCE_COMMIT: &str = "29727bfe9bffd4a8d775999bc35015547772280c";

#[cfg(feature = "cross-version-types")]
pub fn register_upstream_provider_with_application_engine(
    context: &datafusion::prelude::SessionContext,
    provider: paimon_datafusion::PaimonTableProvider,
) -> datafusion::error::Result<()> {
    context.register_table("paimon_probe", std::sync::Arc::new(provider))?;
    Ok(())
}
