// Compiled by tsconfig.test.json. These are author-facing type contracts,
// including expected failures, not runtime stand-ins for native admission.
import { defineDocumentPlugin, type DocumentPluginFrontend } from "../src/formats/frontend/documentPlugin";
import { pluginDeclaration, type PluginDeclaration } from "../src/formats/frontend/pluginCapabilities";
import { PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";
import { parquetGeneratorContribution } from "../plugins/formats/parquet/generator/parquet";

// Generated registration binds one manifest; every identity fact comes from it.
const openOnlyDeclaration: PluginDeclaration = {
  ...pluginDeclaration(PLUGIN_MANIFEST_PARQUET, false, false),
  capabilities: ["open"],
  functionIds: ["parquet.recognize", "parquet.open"],
};

// A plugin whose Inspection Document says everything needs no frontend module.
defineDocumentPlugin(openOnlyDeclaration);
defineDocumentPlugin(openOnlyDeclaration, {});

// A custom block renderer reads only through the Session's scoped runtime.
const frontend: DocumentPluginFrontend = {
  blockRenderers: {
    "parquet.example": (input) => {
      void input.project({ functionId: "parquet.schema", request: {} });
      void input.rows({ functionId: "parquet.preview", request: {} }, 0, 50);
      // @ts-expect-error A block renderer cannot read global Workspace state.
      input.getWorkspace();
      // @ts-expect-error A block renderer dispatches no Workbench action.
      input.dispatch({ type: "tab/navigate" });
      return input.blockKey;
    },
  },
  query: {
    defaultQuery: (overview) => `SELECT * FROM data -- ${overview.sourceName}`,
    queryCompletionFields: (view) => view.overview.document.pages.map((page) => page.title),
  },
};
void frontend;

// @ts-expect-error A plugin contributes no private File page: its pages are its document.
defineDocumentPlugin(openOnlyDeclaration, { renderFile: () => null });
// @ts-expect-error Nor its own route projection or Outline.
defineDocumentPlugin(openOnlyDeclaration, { projectOutline: () => [] });
defineDocumentPlugin(openOnlyDeclaration, {
  query: {
    defaultQuery: () => "SELECT 1",
    queryCompletionFields: () => [],
    // @ts-expect-error A plugin cannot contribute a private Run presentation.
    renderResult: () => null,
  },
});
defineDocumentPlugin(openOnlyDeclaration, {
  // @ts-expect-error SQL defaults are computed from the Session, not constants.
  query: { defaultQuery: "SELECT 1", queryCompletionFields: () => [] },
});
defineDocumentPlugin(openOnlyDeclaration, {
  blockRenderers: {
    // @ts-expect-error A block renderer is a function of its input.
    "parquet.example": "not-a-renderer",
  },
});

// Generate contributes the plugin's own Generator options, and only those.
defineDocumentPlugin(pluginDeclaration(PLUGIN_MANIFEST_PARQUET, true, true), {}, parquetGeneratorContribution);
// @ts-expect-error A Generator contribution is typed options, not a page.
defineDocumentPlugin(openOnlyDeclaration, {}, { render: () => null });

const retargeted: PluginDeclaration = {
  ...openOnlyDeclaration,
  // @ts-expect-error A declaration's target is a generated manifest target kind.
  targetKind: "xlsxFile",
};
void retargeted;
const reformatted: PluginDeclaration = {
  ...openOnlyDeclaration,
  // @ts-expect-error A declaration's format is a generated manifest format.
  formatId: "xlsx",
};
void reformatted;
const inventedFunction: PluginDeclaration = {
  ...openOnlyDeclaration,
  // @ts-expect-error Function rosters name only generated manifest Functions.
  functionIds: ["parquet.recognize", "parquet.open", "parquet.telepathy"],
};
void inventedFunction;
