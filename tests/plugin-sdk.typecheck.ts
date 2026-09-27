// Compiled by tsconfig.test.json. These are author-facing type contracts,
// including expected failures, not runtime stand-ins for native admission.
import { defineCompleteFrontend, definePluginCapabilities } from "../src/formats/frontend/completePlugin";
import { freezeRouteProjection, projectedFunction } from "../src/formats/frontend/types";
import { definePlugin, pluginDeclaration, type PluginDeclaration } from "../src/formats/frontend/pluginCapabilities";
import { PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";
import { parquetPluginCapabilities } from "../src/formats/frontend/parquetCapabilities";

// Any plugin's own Open contribution; the declarations below decide which
// other contributions the compiler demands.
const open = parquetPluginCapabilities.open;

type Session = { revision: string };
type File = { expanded: boolean };
const minimal = defineCompleteFrontend<Session, File>({
  sessionState: {
    create: overview => ({ revision: overview.sourceRevision }),
    discardPending: value => value
  },
  fileState: { create: () => ({ expanded: false }) },
  file: {
    view: {
      kind: "source", render: input => {
        // @ts-expect-error Minimum File views cannot read global Workspace state.
        input.getWorkspace();
        return input.source.sourceName;
      }
    }, projectRoute: (_route, capabilities) => freezeRouteProjection("parquetFile",
      projectedFunction(capabilities, "parquet.open"))
  },
});
void minimal;

const wrongState = defineCompleteFrontend<Session, File>({
  file: minimal.file,
  sessionState: {
    create: () => ({ revision: "one" }),
    // @ts-expect-error A Session transition cannot use a File state.
    discardPending: (value: File) => value
  },
});
void wrongState;

definePluginCapabilities(["open"] as const, { open });
definePluginCapabilities(["open"] as const, {
  open,
  // @ts-expect-error An Open-only declaration cannot implement Query.
  query: {}
});
// @ts-expect-error Every complete plugin requires Open.
definePluginCapabilities(["query"] as const, {});

// Query is declared but contributes nothing: the Worker runtime executes it
// from the plugin's table provider and the Workbench presents every Run.
definePluginCapabilities(["open", "query"] as const, { open });
definePluginCapabilities(["open", "query"] as const, {
  open,
  // @ts-expect-error A plugin cannot contribute a private Run presentation.
  query: { renderResult: () => null }
});
// @ts-expect-error A declared data Preview needs its window presentation.
definePluginCapabilities(["open", "dataPreview"] as const, { open });

defineCompleteFrontend({ file: { view: { kind: "source", render: ({ source }) => source.sourceName } } });
defineCompleteFrontend({ file: minimal.file,
  // @ts-expect-error Identity and Function rosters come from the generated manifest binding.
  descriptor: { functionIds: ["parquet.open"] } });

// The Workbench-bound File view is named for what it receives, not for a format.
defineCompleteFrontend({ file: { view: { kind: "session", render: (input) => input.session.tab.sourceName } } });
// @ts-expect-error The retired Parquet-named view kind no longer exists.
defineCompleteFrontend({ file: { view: { kind: "parquet", render: () => null } } });

// Generated registration binds one manifest; every identity fact comes from it.
// An Open-only declaration binds a source-view definition with Open alone.
const openOnlyDeclaration: PluginDeclaration = {
  ...pluginDeclaration(PLUGIN_MANIFEST_PARQUET, false, false),
  capabilities: ["open"],
  functionIds: ["parquet.recognize", "parquet.open"],
};
definePlugin(openOnlyDeclaration, minimal, { open });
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
// @ts-expect-error Complete contributions always include Open.
definePlugin(openOnlyDeclaration, minimal, {});
