/**
 * A file-backed or temporary build selection (ADR-0155).
 * `vite.config.ts` turns it into frontend constants and
 * `scripts/build-worker.ts` into Worker Cargo features. Plugins are only the
 * ones `plugins/formats/*` declares; nothing here names a format.
 */
export const BUILD_SELECTION_SCHEMA = "prisena-build-selection-v2";

/** The declaration facts a selection needs from a plugin manifest. */
export interface SelectablePlugin {
  readonly id: string;
  readonly capabilities: readonly string[];
}

export interface BuildSelection {
  readonly plugins: readonly string[];
  readonly query: boolean;
  readonly generate: readonly string[];
  /**
   * Compile the Worker's deterministic Query hold/fail controls
   * (`query-test-controls`). Optional and false by default; only development
   * configurations set it, and the shipping default never does.
   */
  readonly testControls: boolean;
  /** Include producer-approved failure detail in this development selection. */
  readonly developerDetail: boolean;
  /** Compile the application's remote-source surfaces when explicitly enabled. */
  readonly remoteSources?: boolean;
  /** Compile bootstrap allocation accounting and opt the local Delta Worker into its trial ceiling. */
  readonly deltaMemoryCeiling?: boolean;
}

export interface BuildSelectionDocument extends BuildSelection {
  readonly schemaVersion: typeof BUILD_SELECTION_SCHEMA;
  readonly formats: readonly [];
}

function identities(value: unknown, field: string): string[] {
  if (!Array.isArray(value) || value.some((id) => typeof id !== "string")) {
    throw new Error(`${field} must be an array of plugin identities`);
  }
  const ids = value as string[];
  if (new Set(ids).size !== ids.length) throw new Error(`${field} repeats a plugin identity`);
  return ids;
}

function provides(plugin: SelectablePlugin, capability: string): boolean {
  return plugin.capabilities.includes(capability);
}

/**
 * Decode one selection document. The one Worker binary compiles one `query`
 * and one `generate` feature, so Generate names every selected plugin that
 * declares it, or none of them.
 */
export function parseBuildSelection(value: unknown, declared: readonly SelectablePlugin[]): BuildSelection {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("the build configuration is not a JSON object");
  }
  const raw = value as Record<string, unknown>;
  const optional = ["testControls", "developerDetail", "remoteSources", "deltaMemoryCeiling"];
  const keys = Object.keys(raw).filter((key) => !optional.includes(key)).sort().join();
  if (keys !== "formats,generate,plugins,query,schemaVersion"
    || raw.schemaVersion !== BUILD_SELECTION_SCHEMA || typeof raw.query !== "boolean") {
    throw new Error(`the build configuration must be a ${BUILD_SELECTION_SCHEMA} document`);
  }
  for (const key of optional) {
    if (raw[key] !== undefined && typeof raw[key] !== "boolean") {
      throw new Error(`${key} must be a boolean when present`);
    }
  }
  if (!Array.isArray(raw.formats) || raw.formats.length !== 0) {
    throw new Error("formats must be empty; select plugins instead");
  }
  const byId = new Map(declared.map((plugin) => [plugin.id, plugin] as const));
  const plugins = identities(raw.plugins, "plugins");
  const generate = identities(raw.generate, "generate");
  if (plugins.length === 0) throw new Error("select at least one plugin");
  const unknown = plugins.find((id) => !byId.has(id));
  if (unknown !== undefined) throw new Error(`unknown plugin ${unknown} (no plugins/formats/${unknown}/plugin.json)`);
  for (const id of generate) {
    if (!plugins.includes(id)) throw new Error(`generate names unselected plugin ${id}`);
    if (!provides(byId.get(id)!, "generate")) throw new Error(`plugin ${id} declares no generate capability`);
  }
  if (generate.length > 0) {
    const omitted = plugins.find((id) => provides(byId.get(id)!, "generate") && !generate.includes(id));
    if (omitted !== undefined) {
      throw new Error(`plugin ${omitted} also declares generate; the one Worker compiles Generate for every selected plugin, so list it too`);
    }
  }
  const deltaMemoryCeiling = raw.deltaMemoryCeiling === true;
  if (deltaMemoryCeiling && (!plugins.includes("delta") || raw.remoteSources === true)) {
    throw new Error("deltaMemoryCeiling requires a local selection with the Delta plugin");
  }
  return { plugins, query: raw.query, generate, testControls: raw.testControls === true,
    developerDetail: raw.developerDetail === true, remoteSources: raw.remoteSources === true, deltaMemoryCeiling };
}

/** A development selection enables the capabilities its chosen plugins declare. */
export function developmentSelectionDocument(
  plugins: readonly string[], declared: readonly SelectablePlugin[],
): BuildSelectionDocument {
  const chosen = declared.filter((plugin) => plugins.includes(plugin.id));
  const writers = new Set(chosen.filter((plugin) => provides(plugin, "generate")).map((plugin) => plugin.id));
  const document: BuildSelectionDocument = {
    schemaVersion: BUILD_SELECTION_SCHEMA,
    plugins: [...plugins],
    formats: [],
    query: chosen.some((plugin) => provides(plugin, "query")),
    generate: plugins.filter((id) => writers.has(id)),
    testControls: true,
    developerDetail: true,
  };
  parseBuildSelection(document, declared);
  return document;
}

/** The selection facts the frontend compiles; test controls are Worker-only. */
type FrontendSelection = Pick<BuildSelection, "plugins" | "query" | "generate" | "remoteSources">;

function selectedPlugins(selection: FrontendSelection, declared: readonly SelectablePlugin[]): SelectablePlugin[] {
  return declared.filter((plugin) => selection.plugins.includes(plugin.id));
}

function queryCompiled(selection: FrontendSelection, declared: readonly SelectablePlugin[]): boolean {
  return selection.query && selectedPlugins(selection, declared).some((plugin) => provides(plugin, "query"));
}

/**
 * `plugin-<id>` per selected plugin, plus `query` and `generate` when
 * compiled, and `query-test-controls` when `testControls` asks for them in a
 * build that compiles Query.
 */
export function workerFeatures(selection: BuildSelection, declared: readonly SelectablePlugin[]): string[] {
  const features = selection.plugins.map((id) => `plugin-${id}`);
  const query = queryCompiled(selection, declared);
  if (query) features.push("query");
  if (query && selection.testControls) features.push("query-test-controls");
  if (selection.developerDetail) features.push("developer-detail");
  if (selection.remoteSources) features.push("remote-sources");
  if (selection.deltaMemoryCeiling) features.push("worker-memory-ceiling");
  if (selection.generate.length > 0) features.push("generate");
  return features.sort();
}

export function pluginDefineName(id: string): string {
  return `__PRISENA_PLUGIN_SELECTED_${id.toUpperCase().replaceAll("-", "_")}__`;
}

/** The Vite `define` constants read by the generated `src/buildSelection.ts`. */
export function frontendDefines(selection: FrontendSelection, declared: readonly SelectablePlugin[]): Record<string, string> {
  const defines: Record<string, string> = {
    __PRISENA_QUERY__: JSON.stringify(queryCompiled(selection, declared)),
    __PRISENA_GENERATE__: JSON.stringify(selection.generate.length > 0),
    __PRISENA_REMOTE_SOURCES__: JSON.stringify(selection.remoteSources === true),
  };
  for (const plugin of declared) {
    defines[pluginDefineName(plugin.id)] = JSON.stringify(selection.plugins.includes(plugin.id));
  }
  return defines;
}
