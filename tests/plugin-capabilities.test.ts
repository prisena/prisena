import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { BUNDLED_FORMAT_FRONTEND_MODULES, bundledFormatFrontendModule, createFormatCapabilitiesFromDirectory,
  validateFormatFrontendRegistry } from "../src/formats/frontend";
import { defaultQueryForOverview } from "../src/queryDraft";
import { commandRouteLabel } from "../src/components/workbench/CommandCenter";
import { createPluginSessionSlot } from "../src/workbench/pluginSessionSlot";
import { admitOfferedRunPages, defineParquetPlugin, validatePluginCapabilities,
  type ParquetPluginCapabilities, type PluginCapabilityName } from "../src/formats/frontend/pluginCapabilities";
import { pluginRunEvidenceRows, renderPluginRunOutlineDetail, renderPluginRunPage, renderPluginRunResult } from "../src/formats/frontend/pluginRunPresentation";
import { PARQUET_BASIC_PRIVATE_KEY, PARQUET_BASIC_PROVIDER_ID, parquetBasicFrontendModule } from "../src/formats/frontend/parquetBasic";
import { decodeParquetBasicOpenSummary, parquetBasicCapabilities } from "../src/formats/frontend/parquetBasicCapabilities";
import { PARQUET_VERIFIER_FILE_KEY, PARQUET_VERIFIER_PROVIDER_ID,
  parquetVerifierFrontendModule } from "../src/formats/frontend/parquetVerifier";
import { parquetVerifierCapabilities } from "../src/formats/frontend/parquetVerifierCapabilities";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { directoryWire, formatWorkerWire, implementationWire, ENTRY, EPOCH } from "./formatCapabilityFixtures";
import { createFakeHost, functionClass, parquetBasicOpenResult, parquetOpenResult } from "./nativeHostFake";
import type { FormatFilePresentationInput, FormatSessionDataProjectionInput } from "../src/formats/frontend/types";
import type { InspectionRoute, ParquetFileRoute, PluginRunSnapshot } from "../src/types";
import { inspectionRouteKey, normalizeInspectionRoute, routeForLatestRevision } from "../src/workbench/inspectionRoute";
import { createPluginFileSlot, pluginFileRouteIsAdmitted } from "../src/workbench/pluginFileSlot";
import { emptyMetadata } from "../src/workbench/workspaceReducer";
import { mockOverview, mockQueryResult } from "../src/mockData";

const full = BUNDLED_PARQUET_PLUGINS[0]!;
const basicProvider = "prisena.parquet.basic";

function openOnly() {
  return defineParquetPlugin({ ...full.declaration,
    pluginId: "parquet-basic", providerId: basicProvider, legacyDefault: false,
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  }, full.frontend, { open: full.contributions.open });
}

describe("complete plugin capability contracts", () => {
  test("all 16 Open plus optional-capability declarations have one exact implementation", () => {
    const optional = ["metadataPreview", "dataPreview", "query", "generate"] as const;
    for (let mask = 0; mask < 16; mask += 1) {
      const names: PluginCapabilityName[] = ["open"];
      const implementations: ParquetPluginCapabilities = { open: full.contributions.open };
      for (let index = 0; index < optional.length; index += 1) {
        if (!(mask & (1 << index))) continue;
        const name = optional[index]!;
        names.push(name);
        Object.assign(implementations, { [name]: full.contributions[name] });
      }
      validatePluginCapabilities(names, implementations);
      const plugin = defineParquetPlugin({ ...full.declaration,
        pluginId: `capability-mask-${mask}`,
        providerId: `prisena.plugin.capability-mask-${mask}.v1`,
        legacyDefault: false, capabilities: names,
        functionIds: full.declaration.functionIds.filter(id =>
          (names.includes("query") || id !== "parquet.query")
          && (names.includes("generate") || id !== "parquet.generate")),
      }, full.frontend, implementations);
      expect(plugin.frontend.descriptor.capabilities).toEqual(names);
      expect(Boolean(plugin.contributions.query)).toBe(Boolean(mask & 4));
      expect(Boolean(plugin.contributions.generate)).toBe(Boolean(mask & 8));
      const missing = optional.find(name => !names.includes(name));
      if (missing) {
        expect(() => validatePluginCapabilities(names,
          { ...implementations, [missing]: full.contributions[missing] }))
          .toThrow("no matching implementation");
      }
    }
  });

  test("a Run page renders the producer's private result without a shared QueryResult", () => {
    const providerId = "prisena.plugin.private-run-test.v1";
    const plugin = defineParquetPlugin({ ...full.declaration,
      pluginId: "private-run-test", providerId, legacyDefault: false,
    }, full.frontend, { ...full.contributions, query: {
      ...full.contributions.query!,
      pages: [{ key: "facts", label: () => "Facts", labelInQuickAccess: () => "Facts" }],
      render: ({ run }) => createElement("strong", null,
        (run.privateResult as { answer: number }).answer),
      renderResult: ({ run, scrollTop }) => ({
        rail: createElement("aside", null, `scroll ${scrollTop}`),
        content: createElement("output", null,
          (run.privateResult as { answer: number }).answer),
      }),
      evidenceRows: (run) => [{ term: "answer", value: { kind: "count",
        value: (run.privateResult as { answer: number }).answer } }],
      renderOutlineDetail: (run) => createElement("em", null,
        (run.privateResult as { answer: number }).answer),
    } });
    const run: PluginRunSnapshot = {
      kind: "plugin", providerId, runId: "run-private", status: "completed",
      durationMs: 3, sql: "SELECT 7", targetBinding: null,
      privateResult: { answer: 7 }, offeredRunPageKeys: ["facts"],
    };
    const page = { root: "run" as const, page: "plugin" as const, providerId, key: "facts" };
    expect(renderToStaticMarkup(renderPluginRunPage(run, page, "tab-private", () => {}, [plugin])))
      .toBe("<strong>7</strong>");
    const result = renderPluginRunResult(run, "demo.parquet", "tab-private", 12, () => {},
      [plugin]);
    expect(renderToStaticMarkup(result.rail)).toBe("<aside>scroll 12</aside>");
    expect(renderToStaticMarkup(result.content)).toBe("<output>7</output>");
    expect(pluginRunEvidenceRows(run, () => "", [plugin])).toEqual([
      { term: "answer", value: { kind: "count", value: 7 } },
    ]);
    expect(renderToStaticMarkup(renderPluginRunOutlineDetail(run, page, null, [plugin])))
      .toBe("<em>7</em>");
    expect(() => renderPluginRunPage(run, { ...page, providerId: "other" },
      "tab-private", () => {}, [plugin])).toThrow("outside its producing snapshot");
    expect(() => renderPluginRunPage(run, { ...page, key: "missing" },
      "tab-private", () => {}, [plugin])).toThrow("outside its producing snapshot");
    expect(() => renderPluginRunPage(run, page, "tab-private", () => {}, [full]))
      .toThrow("no compiled producing plugin");
    expect(() => renderPluginRunResult(run, "demo.parquet", "tab-private", 0,
      () => {}, [full])).toThrow("no compiled producing plugin");
    expect(() => renderPluginRunOutlineDetail(run, { ...page, providerId: "other" },
      null, [plugin])).toThrow("outside its producing snapshot");
  });

  test("the decoded Run admits one immutable subset of declared pages", () => {
    const query = full.contributions.query!;
    const result = { ...mockQueryResult, runId: "run-no-plan",
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] },
      batches: [], totalBatches: 0 };
    const pages = admitOfferedRunPages(query, result);
    expect(pages).toEqual(["summary"]);
    expect(Object.isFrozen(pages)).toBe(true);
    expect(admitOfferedRunPages(query, result)).toBe(pages);
    expect(() => admitOfferedRunPages({ ...query, offeredPages: () => ["summary", "../foreign"] },
      { ...result, runId: "run-invalid" })).toThrow("invalid Run page list");
  });

  test("Open-only plugin publishes a minimal result without claiming absent metadata", async () => {
    const basic = defineParquetPlugin({ ...full.declaration,
      pluginId: "parquet-basic", providerId: PARQUET_BASIC_PROVIDER_ID,
      legacyDefault: false, capabilities: ["open"],
      functionIds: ["parquet.recognize", "parquet.open"],
    }, parquetBasicFrontendModule, parquetBasicCapabilities);
    const functions = ["parquet.recognize", "parquet.open"] as const;
    const wire = directoryWire({ implementations: functions.map(functionId => implementationWire({
      workerGroupId: PARQUET_BASIC_PROVIDER_ID, functionId,
      operationKey: `${functionId}.v1`, class: functionClass(functionId),
    })) }, [formatWorkerWire("parquet", { verifiedWorkerGroupId: PARQUET_BASIC_PROVIDER_ID })]);
    const capabilities = createFormatCapabilitiesFromDirectory(wire,
      [...BUNDLED_FORMAT_FRONTEND_MODULES, basic.frontend]);
    const host = createFakeHost({
      workerBindings: { [PARQUET_BASIC_PROVIDER_ID]: {
        workerGroupId: PARQUET_BASIC_PROVIDER_ID,
        entryReference: ENTRY, epochReference: EPOCH,
      } },
      command: (command) => {
        if (command === "pick_local_open_source") return {
          kind: "accepted", formatId: "parquet", displayName: "orders.parquet",
        };
        throw new Error(`Unexpected command ${command}`);
      },
      job: () => ({ privatePayload: parquetBasicOpenResult() }),
    });
    const api = createNativeInspectorApi({ capabilities: () => capabilities,
      transport: host.transport, wait: async () => {} });
    const opened = await api.pickSource("minimal-basic", "file", ["parquet"], undefined,
      PARQUET_BASIC_PROVIDER_ID);
    expect(opened.file?.sourceName).toBe("orders.parquet");
    expect(opened.file?.sourceRevision).toBe("mtime·1");
    expect(opened.file?.worker?.workerGroupId).toBe(PARQUET_BASIC_PROVIDER_ID);
    if (!opened.file) throw new Error("Minimal Open attached no Session");
    expect(opened.file.targetKind).toBe("parquetFile");
    if (opened.file.targetKind !== "parquetFile") throw new Error("Wrong Open target");
    expect(opened.file.openEvidence).toBe("minimum");
    expect("rowCount" in opened.file).toBe(false);
    const minimalData = basic.frontend.projectData?.({
      overview: opened.file, parquet: emptyMetadata(), quickLook: {},
      preview: null, pageDetail: null, query: null,
    } satisfies FormatSessionDataProjectionInput);
    expect(minimalData?.targetKind).toBe("parquetFile");
    if (minimalData?.targetKind === "parquetFile") expect(minimalData.overview).toBeNull();
    const input = { route: { kind: "parquetFile", page: { page: "overview" } },
      session: { tab: opened.file } } as unknown as FormatFilePresentationInput;
    const html = renderToStaticMarkup(createElement("div", null, basic.frontend.renderFile?.(input)));
    expect(html).toContain("orders.parquet");
    expect(html).toContain("mtime·1");
    expect(html).not.toContain("0 declared logical rows");
    expect(() => decodeParquetBasicOpenSummary({ ...parquetOpenResult().overview,
      targetKind: "parquetFile" })).toThrow("unsupported fields");
    expect(() => decodeParquetBasicOpenSummary({ ...parquetBasicOpenResult().overview,
      targetKind: "parquetFile", sourceRevision: undefined })).toThrow("sourceRevision");
  });
  test("the Open-only plugin shares no module, state or renderer with the default", () => {
    const module = parquetBasicFrontendModule;
    for (const member of ["sessionState", "fileState", "renderFile", "projectData", "projectPreview",
      "createScopedSessionIO", "bindActions", "projectNavigation", "projectOutline",
      "projectBreadcrumbs", "routeLabel", "projectRoute"] as const) {
      expect(module[member]).toBeDefined();
      expect(module[member]).not.toBe(full.frontend[member]);
    }
    expect("readScopedPreview" in module).toBe(false);
    expect("defaultQuery" in module).toBe(false);
    expect(module.sessionState.create(mockOverview)).toEqual({
      sourceRevision: mockOverview.sourceRevision, basicModel: "parquet-basic-session-v1",
    });
    expect(module.fileState.create()).toEqual({ basicModel: "parquet-basic-file-v1" });
    // A full structural Overview was never produced by this plugin's Open.
    expect(() => module.projectData({ overview: mockOverview, parquet: emptyMetadata(),
      quickLook: {}, preview: null, pageDetail: null, query: null }))
      .toThrow("minimum Open result");
    const schema = { kind: "parquetFile" as const, page: { page: "schema" as const } };
    expect(() => module.projectRoute(schema, createFormatCapabilitiesFromDirectory(
      directoryWire({ implementations: [] }, []), [...BUNDLED_FORMAT_FRONTEND_MODULES])))
      .toThrow("cannot own this File Route");
    expect(module.projectPreview({ kind: "parquetFile", page: { page: "overview" } }))
      .toMatchObject({ kind: "notProvided", action: "preview" });
    expect(module.acceptPrivateFileRoute(PARQUET_BASIC_PRIVATE_KEY)).toBe(true);
    expect(module.acceptPrivateFileRoute("verification")).toBe(false);
  });

  test("the verifier owns its private File route and refuses foreign pages", () => {
    const verifier = defineParquetPlugin({ ...full.declaration, pluginId: "parquet-verifier",
      providerId: PARQUET_VERIFIER_PROVIDER_ID, legacyDefault: false,
      capabilities: ["open", "query", "generate"],
      functionIds: ["parquet.generate", "parquet.open", "parquet.query", "parquet.recognize"],
    }, parquetVerifierFrontendModule, parquetVerifierCapabilities);
    const overview = { ...mockOverview, worker: { workerGroupId: PARQUET_VERIFIER_PROVIDER_ID,
      entryReference: "verifier-entry", epochReference: "verifier-entry:1" } };
    const page = { page: "plugin" as const, providerId: PARQUET_VERIFIER_PROVIDER_ID,
      key: PARQUET_VERIFIER_FILE_KEY };
    const route = { root: "file" as const, file: { kind: "parquetFile" as const, page } };
    expect(pluginFileRouteIsAdmitted(overview, page, [verifier])).toBe(true);
    expect(pluginFileRouteIsAdmitted(overview, { ...page, key: PARQUET_BASIC_PRIVATE_KEY },
      [verifier])).toBe(false);
    expect(pluginFileRouteIsAdmitted(overview, { ...page, providerId: PARQUET_BASIC_PROVIDER_ID },
      [verifier])).toBe(false);
    expect(normalizeInspectionRoute(route, overview, null)).toEqual(route);
    expect(routeForLatestRevision(route, overview)).toEqual({
      root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
    });
    const input = { route: route.file, session: { tab: {
      sourceName: "verified.parquet", sourceRevision: "rev-verified",
    } } } as FormatFilePresentationInput;
    const html = renderToStaticMarkup(createElement("div", null, verifier.frontend.renderFile?.(input)));
    expect(html).toContain("Open verification");
    expect(html).toContain("verified.parquet");
    expect(() => verifier.frontend.renderFile?.({ ...input, route: { kind: "parquetFile",
      page: { ...page, key: "open-proof" } } } as FormatFilePresentationInput))
      .toThrow("did not admit this private File Route");
    expect(() => verifier.frontend.renderFile?.({ ...input, route: { kind: "parquetFile",
      page: { page: "schema" } } } as FormatFilePresentationInput)).toThrow("no renderer");
  });

  test("the verifier's own contributions satisfy every declaration it can make", () => {
    const own = parquetVerifierCapabilities;
    for (const optional of [[], ["query"], ["generate"], ["query", "generate"]] as const) {
      const names: PluginCapabilityName[] = ["open", ...optional];
      const implementations: ParquetPluginCapabilities = { open: own.open,
        ...(optional.includes("query" as never) ? { query: own.query } : {}),
        ...(optional.includes("generate" as never) && own.generate ? { generate: own.generate } : {}) };
      if (optional.includes("generate" as never) && !own.generate) continue;
      validatePluginCapabilities(names, implementations);
    }
    // It has no metadata or data Preview implementation to declare.
    for (const preview of ["metadataPreview", "dataPreview"] as const) {
      expect(own[preview as keyof typeof own]).toBeUndefined();
      expect(() => validatePluginCapabilities(["open", preview], { open: own.open }))
        .toThrow("no matching implementation");
    }
  });

  test("an Open-only plugin owns an opaque File page without another Host page variant", () => {
    const basic = defineParquetPlugin({ ...full.declaration,
      pluginId: "parquet-basic", providerId: PARQUET_BASIC_PROVIDER_ID,
      legacyDefault: false, capabilities: ["open"],
      functionIds: ["parquet.recognize", "parquet.open"],
    }, parquetBasicFrontendModule, parquetBasicCapabilities);
    expect(() => validateFormatFrontendRegistry([
      ...BUNDLED_FORMAT_FRONTEND_MODULES,
      basic.frontend,
    ])).not.toThrow();
    const overview = { ...mockOverview, worker: {
      workerGroupId: PARQUET_BASIC_PROVIDER_ID,
      entryReference: "basic-entry", epochReference: "basic-entry:1",
    } };
    const route = { root: "file" as const, file: { kind: "parquetFile" as const,
      page: { page: "plugin" as const, providerId: PARQUET_BASIC_PROVIDER_ID,
        key: PARQUET_BASIC_PRIVATE_KEY } } };
    expect(pluginFileRouteIsAdmitted(overview, route.file.page, [basic])).toBe(true);
    expect(normalizeInspectionRoute(route, overview, null)).toEqual(route);
    expect(inspectionRouteKey(route)).toContain("open-proof");
    expect(routeForLatestRevision(route, overview)).toEqual({
      root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
    });
    const input = { route: route.file, session: { tab: {
      sourceName: "basic.parquet", sourceRevision: "rev-basic",
    } } } as FormatFilePresentationInput;
    const html = renderToStaticMarkup(createElement("div", null, basic.frontend.renderFile?.(input)));
    expect(html).toContain("basic.parquet");
    expect(html).toContain("rev-basic");
    expect(pluginFileRouteIsAdmitted(overview, { ...route.file.page, providerId: "another" }, [basic])).toBe(false);
    expect(normalizeInspectionRoute({ ...route, file: { ...route.file,
      page: { ...route.file.page, key: "../escape" },
    } }, overview, null)).toEqual({ root: "file", file: { kind: "parquetFile", page: { page: "overview" } } });
  });
  test("the plugin selects its own Open and metadata File renderers", () => {
    const input = (page: ParquetFileRoute) => ({
      route: { kind: "parquetFile", page },
    }) as FormatFilePresentationInput;
    const distinct = defineParquetPlugin(full.declaration, full.frontend, {
      ...full.contributions,
      open: { ...full.contributions.open, render: () => "full-open" },
      metadataPreview: { ...full.contributions.metadataPreview!, render: () => "full-metadata" },
    });
    expect(distinct.frontend.renderFile?.(input({ page: "overview" }))).toBe("full-open");
    expect(distinct.frontend.renderFile?.(input({ page: "schema" }))).toBe("full-metadata");
    const basic = openOnly();
    const limited = defineParquetPlugin(basic.declaration, basic.frontend, {
      open: { ...basic.contributions.open, render: () => "basic-open" },
    });
    expect(limited.frontend.renderFile?.(input({ page: "overview" }))).toBe("basic-open");
    expect(() => limited.frontend.renderFile?.(input({ page: "schema" }))).toThrow("no renderer");
  });

  test("full and Open-only plugins coexist without inventing optional capabilities", () => {
    const basic = openOnly();
    validatePluginCapabilities(full.declaration.capabilities, full.contributions);
    validatePluginCapabilities(basic.declaration.capabilities, basic.contributions);
    const registry = validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, basic.frontend]);
    expect(registry.get("parquetFile")).toHaveLength(2);
    expect(basic.frontend.descriptor.queryFunctionId).toBeUndefined();
    expect(basic.contributions.query).toBeUndefined();
    expect(basic.contributions.generate).toBeUndefined();
    expect(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, full.frontend])).toThrow();
    expect(() => validateFormatFrontendRegistry([{
      ...basic.frontend, descriptor: { ...basic.frontend.descriptor, functionIds: full.declaration.functionIds },
    }])).toThrow("must declare exactly");
  });

  test("missing Open, decoder, renderer and generator options fail before activation", () => {
    expect(() => validatePluginCapabilities([], { open: full.contributions.open })).toThrow("include Open");
    expect(() => validatePluginCapabilities(["open"], {
      open: { ...full.contributions.open, resultSchemaVersion: "invalid" },
    })).toThrow("schema version");
    for (const name of full.declaration.capabilities) {
      const source = full.contributions[name]!;
      for (const missing of ["decode", "render"] as const) {
        const invalid = { ...full.contributions, [name]: { ...source, [missing]: undefined } } as unknown as ParquetPluginCapabilities;
        expect(() => validatePluginCapabilities(full.declaration.capabilities, invalid)).toThrow();
      }
    }
    expect(() => validatePluginCapabilities(["open"], { open: null } as unknown as ParquetPluginCapabilities)).toThrow();
    for (const name of ["open", "dataPreview", "query", "generate"] as const) {
      const source = full.contributions[name]!;
      const invalid = { ...full.contributions, [name]: { ...source, renderLoading: undefined } } as unknown as ParquetPluginCapabilities;
      expect(() => validatePluginCapabilities(full.declaration.capabilities, invalid)).toThrow("loading renderer");
    }
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, query: { ...full.contributions.query!, renderResult: undefined } } as unknown as ParquetPluginCapabilities))
      .toThrow("Tool or loading renderer");
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, query: { ...full.contributions.query!, evidenceRows: undefined } } as unknown as ParquetPluginCapabilities))
      .toThrow("Tool or loading renderer");
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, query: { ...full.contributions.query!, renderLoading: undefined } } as unknown as ParquetPluginCapabilities))
      .toThrow("Tool or loading renderer");
    for (const pages of [undefined, [],
      [full.contributions.query!.pages[0], full.contributions.query!.pages[0]],
      [{ key: "../foreign", label: () => "foreign" }],
      [{ key: "summary", label: null }]]) {
      expect(() => validatePluginCapabilities(full.declaration.capabilities,
        { ...full.contributions, query: { ...full.contributions.query!, pages } } as unknown as ParquetPluginCapabilities))
        .toThrow("Run pages");
    }
    expect(() => validatePluginCapabilities(full.declaration.capabilities,
      { ...full.contributions, generate: { ...full.contributions.generate!, options: undefined } } as unknown as ParquetPluginCapabilities)).toThrow("options");
  });

  test("a complete plugin must own state, actions, reads and navigation", () => {
    const basic = openOnly();
    for (const name of ["projectData", "createScopedSessionIO", "bindActions", "projectSectionRoute", "projectNavigation", "projectBreadcrumbs"] as const) {
      const broken = { ...basic.frontend, [name]: undefined };
      expect(() => validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, broken]))
        .toThrow("Complete plugin frontend behavior is missing");
    }
  });

  test("registration never invokes contributions and undeclared operations issue zero transport calls", async () => {
    let renderCalls = 0;
    const basic = openOnly();
    const counted = defineParquetPlugin(basic.declaration, basic.frontend, {
      open: { ...basic.contributions.open, render: () => { renderCalls++; return null; } },
    });
    const modules = [...BUNDLED_FORMAT_FRONTEND_MODULES, counted.frontend];
    const functions = full.declaration.functionIds;
    // Even an over-declared native fixture cannot manufacture missing frontend
    // capabilities. A normal package additionally enforces its selected set.
    const wire = directoryWire({ implementations: functions.map(functionId => implementationWire({
      workerGroupId: basicProvider, functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
    })) }, [formatWorkerWire("parquet", { verifiedWorkerGroupId: basicProvider })]);
    const capabilities = createFormatCapabilitiesFromDirectory(wire, modules).forProvider({ workerGroupId: basicProvider });
    expect(capabilities.projectQuery("parquetFile").kind).toBe("notProvided");
    expect(renderCalls).toBe(0);
    const host = createFakeHost({
      workerBindings: { [basicProvider]: { workerGroupId: basicProvider, entryReference: ENTRY, epochReference: EPOCH } },
      command: (command) => {
        if (command === "pick_local_open_source") return { kind: "accepted", formatId: "parquet", displayName: "basic.parquet" };
        throw new Error(`Unexpected command ${command}`);
      },
      job: () => ({ privatePayload: parquetOpenResult() }),
    });
    const api = createNativeInspectorApi({ capabilities: () => capabilities, transport: host.transport, wait: async () => {} });
    const result = await api.pickSource("open-basic", "file", ["parquet"], undefined, basicProvider);
    const sessionId = result.file!.sessionId;
    const commands = host.commands();
    await expect(api.runQuery(sessionId, "SELECT 1")).rejects.toThrow("unavailable");
    await expect(api.previewParquetData(sessionId, { kind: "file" }, 0, 50)).rejects.toThrow("unavailable");
    await expect(api.getRowGroups(sessionId, 0, 50)).rejects.toThrow("unavailable");
    expect(host.commands()).toEqual(commands);
    expect(renderCalls).toBe(0);
  });
});

describe("a Parquet Session is presented only by its producing plugin", () => {
  const verifier = defineParquetPlugin({ ...full.declaration, pluginId: "parquet-verifier",
    providerId: PARQUET_VERIFIER_PROVIDER_ID, legacyDefault: false,
    capabilities: ["open", "query", "generate"],
    functionIds: ["parquet.generate", "parquet.open", "parquet.query", "parquet.recognize"],
  }, parquetVerifierFrontendModule, parquetVerifierCapabilities);
  const basic = defineParquetPlugin({ ...full.declaration, pluginId: "parquet-basic",
    providerId: PARQUET_BASIC_PROVIDER_ID, legacyDefault: false,
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  }, parquetBasicFrontendModule, parquetBasicCapabilities);
  const modules = [...BUNDLED_FORMAT_FRONTEND_MODULES, verifier.frontend, basic.frontend];
  const binding = (workerGroupId: string) => ({ workerGroupId,
    entryReference: `${workerGroupId}-entry`, epochReference: `${workerGroupId}-entry:1` });
  const minimum = (workerGroupId: string) => ({
    ...decodeParquetBasicOpenSummary({ ...parquetBasicOpenResult().overview,
      targetKind: "parquetFile", sourceAccess: { kind: "local" } }),
    worker: binding(workerGroupId),
  });

  test("the first Query draft comes from the producer, never the default plugin", () => {
    // Without the producer, a multi-plugin build selects the default module,
    // which cannot read another plugin's minimum Open evidence.
    expect(() => bundledFormatFrontendModule("parquetFile", undefined, modules)
      .defaultQuery?.(minimum(PARQUET_VERIFIER_PROVIDER_ID))).toThrow("another target");
    expect(defaultQueryForOverview(minimum(PARQUET_VERIFIER_PROVIDER_ID), modules))
      .toBe("SELECT COUNT(*) AS total FROM data");
    expect(defaultQueryForOverview(minimum(PARQUET_BASIC_PROVIDER_ID), modules))
      .toBe("SELECT\n  *\nFROM data");
    expect(defaultQueryForOverview({ ...mockOverview,
      worker: binding(full.declaration.providerId) }, modules)).toContain("FROM data");
  });

  test("Quick Access labels a private File page through the plugin that owns it", () => {
    const route = (providerId: string, key: string): InspectionRoute => ({ root: "file",
      file: { kind: "parquetFile", page: { page: "plugin", providerId, key } } });
    const t = ((key: string) => key) as Parameters<typeof commandRouteLabel>[1];
    expect(commandRouteLabel(route(PARQUET_VERIFIER_PROVIDER_ID, PARQUET_VERIFIER_FILE_KEY), t,
      modules)).toBe("Open verification");
    expect(commandRouteLabel(route(PARQUET_BASIC_PROVIDER_ID, PARQUET_BASIC_PRIVATE_KEY), t,
      modules)).toBe("Open proof");
  });

  test("every complete plugin that declares Session and File state owns them", () => {
    const plugins = [full, verifier, basic];
    const session = createPluginSessionSlot(minimum(PARQUET_VERIFIER_PROVIDER_ID), plugins);
    expect(session).toEqual({ providerId: PARQUET_VERIFIER_PROVIDER_ID, value: {
      sourceRevision: "mtime·1", verifierModel: "parquet-verifier-session-v1" } });
    expect(createPluginFileSlot(minimum(PARQUET_VERIFIER_PROVIDER_ID), plugins)).toEqual({
      providerId: PARQUET_VERIFIER_PROVIDER_ID, value: { verifierModel: "parquet-verifier-file-v1" } });
    expect(createPluginSessionSlot(minimum(PARQUET_BASIC_PROVIDER_ID), plugins)?.value)
      .toEqual({ sourceRevision: "mtime·1", basicModel: "parquet-basic-session-v1" });
    expect(createPluginFileSlot(minimum(PARQUET_BASIC_PROVIDER_ID), plugins)?.value)
      .toEqual({ basicModel: "parquet-basic-file-v1" });
    expect(createPluginSessionSlot({ ...mockOverview,
      worker: binding("prisena.worker.development.v1") }, plugins)).toBeNull();
    const { worker: _none, ...withoutProducer } = minimum(PARQUET_BASIC_PROVIDER_ID);
    expect(createPluginFileSlot(withoutProducer, plugins)).toBeNull();
  });
});
