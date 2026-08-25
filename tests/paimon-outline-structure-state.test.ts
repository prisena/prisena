import { describe, expect, test } from "bun:test";
import { browserPaimonAccountPage } from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview, mockRowGroups } from "../src/mockData";
import { routeForPaimonDataFileIdentity } from "../src/workbench/inspectionRoute";
import {
  createPaimonOutlineStructureState,
  finishPaimonOutlineStructureRequest,
  paimonOutlineDataFileRoute,
  projectPaimonOutlineStructure,
  retainPaimonOutlineRoute,
  startPaimonOutlineStructureRequest,
} from "../src/workbench/paimonOutlineStructureState";

function parquetDataFile() {
  const request = {
    kind: "dataFileIdentities" as const,
    parent: null,
    offset: 0,
    limit: 100,
  };
  const page = browserPaimonAccountPage(mockPaimonOverview, request);
  if (page.kind !== "dataFileIdentities") throw new Error("identity page");
  const identity = page.items.find((item) => (
    item.fileFormat === "parquet"
    && item.structureAvailability.status === "available"
    && item.fileReference !== null
  ));
  if (!identity) throw new Error("Parquet identity");
  const route = routeForPaimonDataFileIdentity(identity, request);
  const dataFile = paimonOutlineDataFileRoute(route);
  if (!dataFile) throw new Error("Outline data file");
  return { dataFile, route };
}

describe("Session-owned Paimon Outline structure state", () => {
  test("retains a child address independently from later non-file Routes", () => {
    const { dataFile, route } = parquetDataFile();
    const retained = retainPaimonOutlineRoute(
      createPaimonOutlineStructureState(),
      route,
    );
    const movedAway = retainPaimonOutlineRoute(retained, { root: "query" });

    expect(movedAway).toBe(retained);
    expect(projectPaimonOutlineStructure(movedAway).files[0]?.dataFile)
      .toEqual(dataFile);
  });

  test("admits a matching bounded page and rejects a stale completion", () => {
    const { dataFile } = parquetDataFile();
    const request = {
      kind: "parquetRowGroups" as const,
      dataFile,
      offset: 0,
    };
    const started = startPaimonOutlineStructureRequest(
      createPaimonOutlineStructureState(),
      "outline-new",
      request,
    );
    const stale = finishPaimonOutlineStructureRequest(
      started,
      "outline-old",
      request,
      {
        kind: request.kind,
        page: { offset: 0, limit: 100, total: 1, items: [mockRowGroups[0]] },
      },
    );
    expect(stale).toBe(started);

    const loaded = finishPaimonOutlineStructureRequest(
      started,
      "outline-new",
      request,
      {
        kind: request.kind,
        page: { offset: 0, limit: 100, total: 1, items: [mockRowGroups[0]] },
      },
    );
    expect(projectPaimonOutlineStructure(loaded)).toMatchObject({
      pending: [],
      files: [{
        structure: {
          kind: "parquetFile",
          rowGroupPages: [{ total: 1, items: [{ ordinal: 0 }] }],
        },
      }],
    });
  });

  test("never evicts an already disclosed branch when another branch opens", () => {
    const { dataFile } = parquetDataFile();
    let state = createPaimonOutlineStructureState();
    for (let column = 0; column < 5; column += 1) {
      const request = {
        kind: "parquetPages" as const,
        dataFile,
        rowGroup: 0,
        column,
        offset: 0,
      };
      const requestId = `pages-${column}`;
      state = startPaimonOutlineStructureRequest(state, requestId, request);
      state = finishPaimonOutlineStructureRequest(
        state,
        requestId,
        request,
        {
          kind: request.kind,
          page: {
            status: "available",
            rowGroup: 0,
            column,
            offset: 0,
            limit: 100,
            total: 1,
            items: [],
            warnings: [],
          },
        },
      );
    }
    const file = projectPaimonOutlineStructure(state).files[0];
    expect(file?.structure.kind).toBe("parquetFile");
    expect(file?.structure.kind === "parquetFile"
      ? file.structure.pagePages.map((page) => page.column)
      : []).toEqual([0, 1, 2, 3, 4]);
  });
});
