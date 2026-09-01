use std::sync::Arc;

use datafusion::catalog::TableProvider;
use iceberg_datafusion::IcebergStaticTableProvider;

fn require_prisena_datafusion_54(_provider: Arc<dyn TableProvider>) {}

fn prove_published_provider_is_not_a_datafusion_54_provider(provider: IcebergStaticTableProvider) {
    // This is intentionally a compile error. The provider implements
    // DataFusion 53.1's TableProvider, while this crate imports DataFusion
    // 54.1's distinct TableProvider trait.
    require_prisena_datafusion_54(Arc::new(provider));
}

fn main() {}
