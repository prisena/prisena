import { catalogFunctionIdsForFormat } from "../src/formats/frontend/catalog";
/** Named legacy/synthetic fixture seam. Production generated registration uses
 * only complete definitions; this never ships in an application bundle. */
import { defineParquetPlugin, type ParquetPluginDeclaration, type ParquetPluginCapabilities } from "../src/formats/frontend/pluginCapabilities";
import type { CompletePluginFrontend } from "../src/formats/frontend/completePlugin";
import { bindCompiledPlugin, bindCompleteFrontend } from "../src/formats/frontend/completePluginAdapter";
import type { FormatFrontendModule } from "../src/formats/frontend/types";
export function defineTestParquetPlugin<S, F>(declaration: ParquetPluginDeclaration,
  source: FormatFrontendModule | CompletePluginFrontend<S, F>, contributions: ParquetPluginCapabilities) {
  return "definitionVersion" in source ? defineParquetPlugin(declaration, source, contributions)
    : bindCompiledPlugin(declaration, source, contributions);
}

/** Legacy format-fixture normalization has an explicit catalog-derived identity. */
export function normalizeCompleteFrontendForTest<S, F>(definition: CompletePluginFrontend<S, F>) {
  return bindCompleteFrontend(definition, { formatId: "parquet", targetKind: "parquetFile",
    functionIds: catalogFunctionIdsForFormat("parquet"), queryFunctionId: "parquet.query" });
}
