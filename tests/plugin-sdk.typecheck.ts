// Compiled by tsconfig.test.json. These are author-facing type contracts,
// including expected failures, not runtime stand-ins for native admission.
import {
  defineCompleteFrontend, definePluginCapabilities, definePluginQuery,
  type PluginQuery
} from "../src/formats/frontend/completePlugin";
import { freezeRouteProjection, projectedFunction } from "../src/formats/frontend/types";
import { parquetBasicCapabilities } from "../src/formats/frontend/parquetBasicCapabilities";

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

definePluginCapabilities(["open"] as const, { open: parquetBasicCapabilities.open });
definePluginCapabilities(["open"] as const, {
  open: parquetBasicCapabilities.open,
  // @ts-expect-error An Open-only declaration cannot implement Query.
  query: {}
});
// @ts-expect-error Every complete plugin requires Open.
definePluginCapabilities(["query"] as const, {});

type Result = { count: number };
const query: PluginQuery<Result> = {
  pages: [{ key: "summary", label: () => "Summary", labelInQuickAccess: () => "Summary" }],
  decode: () => ({ count: 1 }), read: () => ({ count: 1 }),
  offeredPages: () => ["summary"],
  render: ({ run }) => run.privateResult.count,
  renderResult: () => ({ rail: null, content: null }),
  evidenceRows: () => [], renderLoading: () => null,
};
definePluginQuery(query);
definePluginQuery<Result>({
  ...query,
  // @ts-expect-error The decoder and renderer must share the same result type.
  render: ({ run }: { run: { privateResult: { name: string } } }) => run.privateResult.name
});
const { decode: _decode, ...withoutDecoder } = query;
// @ts-expect-error Query cannot omit its decoder.
definePluginQuery(withoutDecoder);
const { render: _render, ...withoutRenderer } = query;
// @ts-expect-error Query cannot omit its renderer.
definePluginQuery(withoutRenderer);

defineCompleteFrontend({ file: { view: { kind: "source", render: ({ source }) => source.sourceName } } });
defineCompleteFrontend({ file: minimal.file,
  // @ts-expect-error Identity and Function rosters come from the generated manifest binding.
  descriptor: { functionIds: ["parquet.open"] } });
