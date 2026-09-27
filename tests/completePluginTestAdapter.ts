/** Synthetic complete-plugin fixture seam. Production generated registration uses
 * only complete definitions; this never ships in an application bundle. */
import { definePlugin, type PluginDeclaration, type PluginCapabilities } from "../src/formats/frontend/pluginCapabilities";
import type { CompletePluginFrontend } from "../src/formats/frontend/completePlugin";
import { bindCompiledPlugin, type CompleteFrontendBehavior } from "../src/formats/frontend/completePluginAdapter";

/** Mount a definition, or re-mount an already bound plugin's behavior under a test identity. */
export function defineTestPlugin<S, F>(declaration: PluginDeclaration,
  source: CompleteFrontendBehavior | CompletePluginFrontend<S, F>, contributions: PluginCapabilities) {
  return "definitionVersion" in source ? definePlugin(declaration, source, contributions)
    : bindCompiledPlugin(declaration, source, contributions);
}
