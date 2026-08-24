import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  PaimonAccountPageView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  paimonCurrentRevisionSectionRoute,
  rowsForPaimonAccountPage,
} from "../src/components/paimon/PaimonCurrentRevisionViews";
import {
  PaimonSchemaTable,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { I18nProvider } from "../src/i18n";
import { mockPaimonOverview } from "../src/mockData";
import type {
  PaimonInspectorActions,
  PaimonInspectorData,
} from "../src/types";

const actions = {
  targetKind: "paimonTable",
  async loadCurrentRevisionRoot() {},
  async loadCurrentRevisionPage() {},
} as unknown as PaimonInspectorActions;

function data(page: PaimonInspectorData["sessionProjection"]["currentRevisionPage"] = null): PaimonInspectorData {
  return {
    targetKind: "paimonTable",
    overview: mockPaimonOverview,
    sessionProjection: {
      currentRevision: browserPaimonCurrentRevisionRoot(mockPaimonOverview),
      currentRevisionRootPending: false,
      currentRevisionRootError: null,
      currentRevisionPage: page,
      currentRevisionPagePending: null,
      currentRevisionPageError: null,
      outlineAccountPages: {},
      retainedText: {
        snapshotJson: { committed: null, pending: false, error: null },
        schemaJson: { committed: null, pending: false, error: null },
      },
      history: null,
      nonParquetPhysicalStructure: null,
    },
    manifests: null,
    manifestEntries: {},
    nested: null,
    preview: null,
    pageDetail: null,
    query: null,
  };
}

describe("Paimon Current Revision Evidence Spine", () => {
  test("routes Active files to Data files and lets a Manifest Entry reveal its identity", () => {
    expect(paimonCurrentRevisionSectionRoute("activeFiles")).toEqual({
      root: "file",
      file: { kind: "paimonTable", page: { page: "data-files" } },
    });
    const artifacts = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestArtifacts",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (artifacts.kind !== "manifestArtifacts") throw new Error("artifact page");
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: artifacts.items[0]!.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "manifestEntries") throw new Error("entry page");
    const entry = page.items.find((item) => item.dataFileIdentityReference !== null);
    if (!entry?.dataFileIdentityReference) throw new Error("identity-linked entry");
    const revealed: string[] = [];
    const navigation: unknown[] = [];
    const revealActions = {
      ...actions,
      revealDataFileIdentity(reference: string) {
        revealed.push(reference);
        return Promise.resolve();
      },
    } as PaimonInspectorActions;
    const row = rowsForPaimonAccountPage(page).find((candidate) => (
      candidate.key === entry.manifestEntryReference
    ));
    row?.onActivate?.(revealActions, (route) => navigation.push(route));
    expect(revealed).toEqual([entry.dataFileIdentityReference]);
    expect(navigation).toEqual([]);
  });

  test("shows question, exact binding, provenance, coverage, and causal limits", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView data={data()} actions={actions} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("What does this bound Revision contain");
    expect(markup).toContain(mockPaimonOverview.sourceRevision);
    expect(markup).toContain("browserMock");
    expect(markup).toContain("Manifest ledger");
    expect(markup).toContain("accountDerived");
    expect(markup).toContain("Physical records are not logical table rows");
    expect(markup).not.toContain("Query Scan Account");
  });

  test("renders one bounded four-column identity ledger", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView data={data(page)} actions={actions} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Data File identities");
    expect(markup).toContain("Evidence");
    expect(markup).toContain("Value");
    expect(markup).toContain("Provenance");
    expect(markup).toContain("Coverage");
    expect(markup).toContain("physical records");
    expect(markup).toContain("browserMock");
  });

  test("routes a Data File identity through the shared format-aware reveal action", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const revealed: string[] = [];
    const navigation: unknown[] = [];
    const revealActions = {
      ...actions,
      revealDataFileIdentity(reference: string) {
        revealed.push(reference);
        return Promise.resolve();
      },
    } as PaimonInspectorActions;
    rowsForPaimonAccountPage(page)[0]?.onActivate?.(
      revealActions,
      (route) => navigation.push(route),
    );
    expect(revealed).toEqual([page.items[0]!.dataFileIdentityReference]);
    expect(navigation).toEqual([]);
  });

  test("renders retained Snapshot and Schema text without relying on Overview raw fields", () => {
    const overview = {
      ...mockPaimonOverview,
      snapshotJson: undefined,
      schemaJson: undefined,
    };
    const pending = renderToStaticMarkup(
      <I18nProvider>
        <PaimonSnapshotPanel
          overview={overview}
          retainedJson={{
            text: null,
            preview: "{\"id\":4",
            pending: true,
            error: null,
          }}
        />
      </I18nProvider>,
    );
    expect(pending).toContain("zero source I/O");
    expect(pending).toContain("{&quot;id&quot;:4");

    const loaded = renderToStaticMarkup(
      <I18nProvider>
        <PaimonSchemaTable
          overview={overview}
          retainedJson={{
            text: "{\n  \"id\": 1\n}",
            preview: null,
            pending: false,
            error: null,
          }}
        />
      </I18nProvider>,
    );
    expect(loaded).toContain("Authoritative raw");
    expect(loaded).toContain("&quot;id&quot;: 1");
  });

  test("keeps typed-statistics disposition separate from its raw retained value", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={page.items[0]!} />
      </I18nProvider>,
    );
    expect(markup).toContain("available · 6 typed fields");
    expect(markup).toContain("Raw statistics reference");
    expect(markup).toContain("paimon-retained-value-");
  });

  test("offers a direct standalone ORC target from an active Data File identity", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const identity = {
      ...page.items[0]!,
      fileName: "part-0.orc",
      fileFormat: "orc" as const,
      fileReference: "paimon-file-orc-0",
      structureAvailability: { status: "available" as const },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={identity} onOpenAsTarget={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Open as standalone ORC target");
    const terminal = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel
          identity={{
            ...identity,
            structureAvailability: { status: "unavailable", reason: "decode failed" },
          }}
          onOpenAsTarget={() => {}}
        />
      </I18nProvider>,
    );
    expect(terminal).not.toContain("Open as standalone ORC target");
  });
});
