import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { deltaSections, mockDeltaFileReference, mockDeltaOverview } from "../src/api/deltaBrowserFixtures";
import { mockHudiFileRef, mockHudiOverview } from "../src/api/hudiBrowserFixtures";
import {
  bundledFormatFrontendModule,
  createFixedFormatCapabilityStore,
  createReducedFormatFrontendsForTest,
  FormatFrontendProvider,
  type FormatFunctionId,
} from "../src/formats/frontend";
import { deltaAccountFunctionId } from "../src/formats/frontend/deltaAccess";
import { hudiAccountFunctionId } from "../src/formats/frontend/hudiAccess";
import { I18nProvider } from "../src/i18n";
import { makeMockColumnChunks, makeMockParquetPages, mockRowGroups } from "../src/mockData";
import type { FileRoute, InspectionSessionBinding, ParquetFileRoute } from "../src/types";
import { createInspectorWorkspaceState, emptyMetadata, inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";

const cases = [
  {
    format: "delta",
    overview: mockDeltaOverview(),
    reference: mockDeltaFileReference,
    route: (within: ParquetFileRoute): FileRoute => ({ kind: "deltaTable", page: { page: "active-file", fileReference: mockDeltaFileReference, within, request: { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 50 } } }),
    structure: ["delta.recognize", "delta.open", "delta.files", "delta.child.parquet.structure"] satisfies FormatFunctionId[],
    live: ["delta.child.parquet.preview", "delta.child.parquet.page-introspect"] satisfies FormatFunctionId[],
  },
  {
    format: "hudi",
    overview: mockHudiOverview(),
    reference: mockHudiFileRef,
    route: (within: ParquetFileRoute): FileRoute => ({ kind: "hudiTable", page: { page: "active-base-file", fileRef: mockHudiFileRef, within, request: { kind: "activeBaseFiles", parentRef: null, offset: 0, limit: 50 } } }),
    structure: ["hudi.recognize", "hudi.open", "hudi.artifacts", "hudi.child.parquet.structure"] satisfies FormatFunctionId[],
    live: ["hudi.child.parquet.preview", "hudi.child.parquet.page-introspect"] satisfies FormatFunctionId[],
  },
] as const;

describe("table frontend contributions", () => {
  for (const fixture of cases) {
    test(`${fixture.format} owns private Page rendering, labels and action availability`, () => {
      const pages = makeMockParquetPages(0, 1);
      const page = pages.find((candidate) => candidate.previewAvailable)!;
      const file = fixture.route({ page: "page", rowGroup: 0, column: 1, parquetPage: page.ordinal });
      const state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
        type: "session/opened", placement: "current",
        session: {
          overview: fixture.overview, openedAt: "2026-09-22T00:00:00Z",
          route: { root: "file", file },
          metadata: {
            ...emptyMetadata(), parquetSubjectKey: `file:${fixture.reference}`,
            rowGroups: mockRowGroups.slice(0, 1), rowGroupTotal: 1,
            columnChunks: { 0: { status: "available", offset: 0, limit: 100, total: makeMockColumnChunks(0).length, items: makeMockColumnChunks(0) } },
            pages: { "0:1": { status: "available", rowGroup: 0, column: 1, offset: 0, limit: 100, total: pages.length, items: pages, warnings: [] } },
          },
        },
      });
      const projected = projectSessionState(state, fixture.overview.sessionId)!;
      const session: InspectionSessionBinding = {
        ...projected,
        actions: { targetKind: fixture.overview.targetKind } as InspectionSessionBinding["actions"],
      };
      const module = bundledFormatFrontendModule(fixture.overview.targetKind);
      const markup = (declared: readonly FormatFunctionId[]) => {
        const capabilities = createReducedFormatFrontendsForTest({ declared });
        return renderToStaticMarkup(
          <I18nProvider>
            <FormatFrontendProvider store={createFixedFormatCapabilityStore(capabilities)}>
              {module.renderFile!({ session, route: file, capabilities, tableScroll: 0, rememberTableScroll() {}, onNavigate() {} })}
            </FormatFrontendProvider>
          </I18nProvider>,
        );
      };
      const admitted = markup([...fixture.structure, ...fixture.live]);
      expect(admitted).toContain('data-data-action="preview"');
      expect(admitted).toContain('data-data-action="introspect"');
      const structural = markup(fixture.structure);
      expect(structural).not.toContain('data-data-action="preview"');
      expect(structural).not.toContain('data-data-action="introspect"');
      expect(module.routeLabel!(file, (key) => key)).toBe("workspace.outlinePage");
      expect(module.projectQuickLookOutlineIds!(session).size).toBe(0);
      expect(module.defaultQuery!(fixture.overview)).toBe("SELECT\n  *\nFROM data");
      expect(() => module.renderFile!({ session, route: { kind: "parquetFile", page: { page: "overview" } }, capabilities: createReducedFormatFrontendsForTest({ declared: fixture.structure }), tableScroll: 0, rememberTableScroll() {}, onNavigate() {} })).toThrow("another format's Route");
    });
  }

  test("keeps native account transport owners exact for CDF and Hudi layout", () => {
    // CDF is presented by delta.change-data, but its retained occurrences use delta.log.
    expect(deltaAccountFunctionId({ parentRef: "delta-actions-0123456789abcdef0123", cursor: null, limit: 50 })).toBe("delta.log");
    expect(hudiAccountFunctionId({ kind: "fileSlices", parentRef: null, offset: 0, limit: 50 })).toBe("hudi.layout");
  });
});
