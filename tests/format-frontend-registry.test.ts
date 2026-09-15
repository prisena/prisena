import { describe, expect, test } from "bun:test";
import {
  ALL_FORMAT_FUNCTION_IDS,
  BUNDLED_FORMAT_FRONTEND_MODULES,
  FormatFrontendError,
  admitFormatFrontends,
  bundledFormatFrontends,
  createReducedFormatFrontendsForTest,
  paimonAccountFunctionId,
  paimonChildStructureAdmission,
  paimonFrontendModule,
  parquetFrontendModule,
  projectFormatNativeAction,
  projectPaimonAvroBlockDetail,
  projectPaimonOrcStreamIntrospect,
  projectPaimonParquetPageIntrospect,
  projectPaimonPreview,
  projectPaimonQuickLook,
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
  validateFormatFunctionDependencyGraph,
  type AdmittedFormatFunctions,
  type FormatFrontendModule,
  type FormatFrontendRouteProjection,
  type FormatFunctionDependencyGraph,
  type FormatFunctionDecision,
  type FormatFunctionId,
  type PaimonFunctionId,
  type ProjectedFormatFunction,
} from "../src/formats/frontend";
import type { PaimonDataFileFormat, PaimonTableRoute, ParquetFileRoute } from "../src/types";

const DOCUMENTED_REQUIRES = {
  "parquet.recognize": [],
  "parquet.open": ["parquet.recognize"],
  "parquet.schema": ["parquet.open"],
  "parquet.row-groups": ["parquet.open"],
  "parquet.column-chunks": ["parquet.row-groups"],
  "parquet.pages": ["parquet.column-chunks"],
  "parquet.quick-look": ["parquet.open"],
  "parquet.preview": ["parquet.open"],
  "parquet.page-introspect": ["parquet.pages"],
  "parquet.query": ["parquet.open"],
  "parquet.generate": [],
  "paimon.recognize": [],
  "paimon.open": ["paimon.recognize"],
  "paimon.snapshot": ["paimon.open"],
  "paimon.schema": ["paimon.open"],
  "paimon.manifests": ["paimon.open"],
  "paimon.membership": ["paimon.open"],
  "paimon.layout": ["paimon.open"],
  "paimon.changelog": ["paimon.open"],
  "paimon.indexes": ["paimon.open"],
  "paimon.quick-look": ["paimon.open"],
  "paimon.logical-preview": ["paimon.open"],
  "paimon.query": ["paimon.open"],
  "paimon.generate": [],
  "paimon.child.parquet.structure": ["paimon.membership"],
  "paimon.child.parquet.preview": ["paimon.child.parquet.structure"],
  "paimon.child.parquet.page-introspect": ["paimon.child.parquet.structure"],
  "paimon.child.orc.structure": ["paimon.membership"],
  "paimon.child.orc.preview": ["paimon.child.orc.structure"],
  "paimon.child.orc.stream-introspect": ["paimon.child.orc.structure"],
  "paimon.child.avro.structure": ["paimon.membership"],
  "paimon.child.avro.preview": ["paimon.child.avro.structure"],
  "paimon.child.avro.block-detail": ["paimon.child.avro.structure"],
} as const satisfies FormatFunctionDependencyGraph;

function documentedClosure(functionId: FormatFunctionId): FormatFunctionId[] {
  const closure = new Set<FormatFunctionId>();
  const visit = (id: FormatFunctionId) => {
    if (closure.has(id)) return;
    closure.add(id);
    for (const required of DOCUMENTED_REQUIRES[id]) visit(required);
  };
  visit(functionId);
  return [...closure];
}

function errorCode(run: () => unknown): string | null {
  try {
    run();
    return null;
  } catch (error) {
    return error instanceof FormatFrontendError ? error.code : null;
  }
}

function projectParquet(
  registry: AdmittedFormatFunctions,
  page: ParquetFileRoute,
) {
  return registry.projectRoute({ kind: "parquetFile", page });
}

function paimonDataFile(
  overrides: Partial<Extract<PaimonTableRoute, { page: "data-file" }>> = {},
): Extract<PaimonTableRoute, { page: "data-file" }> {
  return {
    page: "data-file",
    fileReference: "file-1",
    within: null,
    physical: null,
    ...overrides,
  };
}

describe("format frontend registry", () => {
  test("shares one bundled registry whose defined functions have only startup decisions", () => {
    expect(bundledFormatFrontends.snapshot.size).toBe(ALL_FORMAT_FUNCTION_IDS.length);
    expect([...bundledFormatFrontends.snapshot.values()].every(
      ({ decision }) => decision === "available" || decision === "notSelected",
    )).toBe(true);
    expect([...bundledFormatFrontends.snapshot.values()].every(
      ({ decision }) => decision === "available",
    )).toBe(true);
    expect(BUNDLED_FORMAT_FRONTEND_MODULES.map(
      ({ descriptor }) => descriptor.targetKind,
    )).toEqual(["parquetFile", "paimonTable"]);
  });

  test("projects only the required function for a format-native File Route", () => {
    expect(projectParquet(bundledFormatFrontends, { page: "schema" })).toEqual({
      targetKind: "parquetFile",
      required: { functionId: "parquet.schema", decision: "available" },
    });
    expect(projectParquet(bundledFormatFrontends, {
      page: "page",
      rowGroup: 2,
      column: 3,
      parquetPage: 4,
    }).required.functionId).toBe("parquet.pages");
    expect(projectParquet(bundledFormatFrontends, {
      page: "page-stored-payload",
      rowGroup: 2,
      column: 3,
      parquetPage: 4,
    }).required.functionId).toBe("parquet.page-introspect");

    const paimonTop = bundledFormatFrontends.projectRoute({
      kind: "paimonTable",
      page: paimonDataFile(),
    });
    expect(paimonTop.required.functionId).toBe("paimon.membership");
    const paimonPage = bundledFormatFrontends.projectRoute({
      kind: "paimonTable",
      page: paimonDataFile({
        within: { page: "page", rowGroup: 0, column: 1, parquetPage: 2 },
      }),
    });
    expect(paimonPage.required.functionId).toBe("paimon.child.parquet.structure");
  });

  test("owns Paimon account and child-request capability mappings in one module", () => {
    expect(([
      "manifestOccurrences",
      "manifestArtifacts",
      "manifestEntries",
    ] as const).map(paimonAccountFunctionId)).toEqual(Array(3).fill("paimon.manifests"));
    expect(paimonAccountFunctionId("dataFileIdentities")).toBe("paimon.membership");
    expect((["partitions", "bucketCoordinates"] as const).map(paimonAccountFunctionId))
      .toEqual(["paimon.layout", "paimon.layout"]);
    expect(paimonAccountFunctionId("changelogEntries")).toBe("paimon.changelog");
    expect((["indexEntries", "deletionVectors"] as const).map(paimonAccountFunctionId))
      .toEqual(["paimon.indexes", "paimon.indexes"]);

    expect(paimonChildStructureAdmission("parquetPages")).toEqual({
      functionId: "paimon.child.parquet.structure",
      format: "parquet",
    });
    expect(paimonChildStructureAdmission("orcStreams")).toEqual({
      functionId: "paimon.child.orc.structure",
      format: "orc",
    });
    expect(paimonChildStructureAdmission("avroBlocks")).toEqual({
      functionId: "paimon.child.avro.structure",
      format: "avro",
    });
  });

  test("maps Paimon logical and resolved member Preview without adding offers to routes", () => {
    for (const page of ["overview", "snapshot", "schema", "current-revision", "data-files"] as const) {
      expect(projectPaimonPreview(bundledFormatFrontends, { page })).toMatchObject({
        kind: "function",
        functionId: "paimon.logical-preview",
      });
    }
    expect(projectPaimonPreview(bundledFormatFrontends, { page: "layout" })).toMatchObject({
      kind: "function",
      functionId: "paimon.logical-preview",
    });

    const expected: Readonly<Record<Exclude<PaimonDataFileFormat, "unknown">, PaimonFunctionId>> = {
      parquet: "paimon.child.parquet.preview",
      orc: "paimon.child.orc.preview",
      avro: "paimon.child.avro.preview",
    };
    for (const fileFormat of ["parquet", "orc", "avro"] as const) {
      expect(projectPaimonPreview(
        bundledFormatFrontends,
        paimonDataFile(),
        fileFormat,
      )).toMatchObject({
        kind: "function",
        functionId: expected[fileFormat],
      });
    }
    const unresolved = projectPaimonPreview(
      bundledFormatFrontends,
      paimonDataFile(),
      "unknown",
    );
    expect(unresolved).toEqual({
      kind: "unresolved",
      targetKind: "paimonTable",
      action: "preview",
      required: "resolvedChildFormat",
    });
    expect("functionId" in unresolved).toBe(false);
    expect(projectPaimonPreview(
      bundledFormatFrontends,
      paimonDataFile(),
    ).kind).toBe("unresolved");
    expect(projectPaimonPreview(
      bundledFormatFrontends,
      paimonDataFile({ within: { page: "overview" } }),
      "unknown",
    )).toEqual({
      kind: "unresolved",
      targetKind: "paimonTable",
      action: "preview",
      required: "resolvedChildFormat",
    });

    expect(projectPaimonPreview(bundledFormatFrontends, paimonDataFile({
      within: { page: "page-stored-payload", rowGroup: 0, column: 1, parquetPage: 2 },
    }))).toMatchObject({ functionId: "paimon.child.parquet.preview" });
    expect(projectPaimonPreview(bundledFormatFrontends, paimonDataFile({
      physical: {
        kind: "orcFile",
        page: { page: "stream-stored-payload", stripe: 0, stream: 1 },
      },
    }))).toMatchObject({ functionId: "paimon.child.orc.preview" });

    expect(projectPaimonPreview(bundledFormatFrontends, {
      page: "manifest",
      manifest: "manifest-1",
    })).toEqual({
      kind: "notApplicable",
      targetKind: "paimonTable",
      action: "preview",
    });

    expect(projectParquetPreview(
      bundledFormatFrontends,
      { page: "page-stored-payload", rowGroup: 0, column: 1, parquetPage: 2 },
    )).toMatchObject({
      kind: "function",
      functionId: "parquet.preview",
    });
  });

  test("keeps standalone and Paimon-member Parquet Page Introspect ownership separate", () => {
    const page = { page: "page", rowGroup: 0, column: 1, parquetPage: 2 } as const;
    expect(projectParquetPageIntrospect(bundledFormatFrontends, page)).toMatchObject({
      targetKind: "parquetFile",
      functionId: "parquet.page-introspect",
    });
    expect(projectPaimonParquetPageIntrospect(
      bundledFormatFrontends,
      paimonDataFile({ within: page }),
    )).toMatchObject({
      targetKind: "paimonTable",
      functionId: "paimon.child.parquet.page-introspect",
    });
    expect(projectParquetPageIntrospect(
      bundledFormatFrontends,
      { page: "overview" },
    )).toEqual({
      kind: "notApplicable",
      targetKind: "parquetFile",
      action: "pageIntrospect",
    });
  });

  test("keeps Paimon ORC Stream Introspect and Avro Block Detail distinct", () => {
    expect(projectPaimonOrcStreamIntrospect(
      bundledFormatFrontends,
      paimonDataFile({
        physical: {
          kind: "orcFile",
          page: { page: "stream", stripe: 0, stream: 1 },
        },
      }),
    )).toMatchObject({
      action: "streamIntrospect",
      functionId: "paimon.child.orc.stream-introspect",
    });
    expect(projectPaimonAvroBlockDetail(
      bundledFormatFrontends,
      paimonDataFile({
        physical: { kind: "avroFile", page: { page: "block", block: 2 } },
      }),
    )).toMatchObject({
      action: "blockDetail",
      functionId: "paimon.child.avro.block-detail",
    });
    expect(projectPaimonOrcStreamIntrospect(
      bundledFormatFrontends,
      paimonDataFile({
        physical: { kind: "avroFile", page: { page: "block", block: 2 } },
      }),
    ).kind).toBe("notApplicable");
  });

  test("does not claim Paimon Quick Look for ORC or Avro children", () => {
    expect(projectPaimonQuickLook(bundledFormatFrontends, paimonDataFile({
      within: { page: "row-group", rowGroup: 0 },
    }))).toMatchObject({
      kind: "function",
      functionId: "paimon.quick-look",
    });
    for (const physical of [
      { kind: "orcFile", page: { page: "overview" } },
      { kind: "avroFile", page: { page: "overview" } },
    ] as const) {
      const action = projectPaimonQuickLook(
        bundledFormatFrontends,
        paimonDataFile({ physical }),
      );
      expect(action.kind).toBe("notProvided");
      expect("functionId" in action).toBe(false);
    }
    expect(projectPaimonQuickLook(bundledFormatFrontends, {
      page: "manifest",
      manifest: "manifest-1",
    })).toEqual({
      kind: "notApplicable",
      targetKind: "paimonTable",
      action: "quickLook",
    });
  });

  test("uses Parquet's existing Quick Look subject mapping as action applicability", () => {
    expect(projectParquetQuickLook(
      bundledFormatFrontends,
      { page: "column-chunk", rowGroup: 0, column: 1 },
    )).toMatchObject({
      kind: "function",
      functionId: "parquet.quick-look",
    });
    expect(projectParquetQuickLook(
      bundledFormatFrontends,
      { page: "page", rowGroup: 0, column: 1, parquetPage: 2 },
    )).toEqual({
      kind: "notApplicable",
      targetKind: "parquetFile",
      action: "quickLook",
    });
  });

  test("keeps Paimon child capability closure independent of standalone Parquet", () => {
    const registry = createReducedFormatFrontendsForTest({
      available: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.parquet.structure",
        "paimon.child.parquet.preview",
      ],
    });
    expect(registry.decision("parquet.open").decision).toBe("notSelected");
    expect(registry.projectRoute({
      kind: "paimonTable",
      page: paimonDataFile({ within: { page: "row-group", rowGroup: 0 } }),
    }).required).toEqual({
      functionId: "paimon.child.parquet.structure",
      decision: "available",
    });
    expect(projectPaimonPreview(
      registry,
      paimonDataFile(),
      "parquet",
    )).toMatchObject({ decision: "available" });
  });

  test("represents a missing native action without inventing a function ID", () => {
    const csvIntrospect = projectFormatNativeAction(
      bundledFormatFrontends,
      "csvFile",
      "introspect",
      null,
    );
    expect(csvIntrospect).toEqual({
      kind: "notProvided",
      targetKind: "csvFile",
      action: "introspect",
    });
    expect("functionId" in csvIntrospect).toBe(false);
    expect(bundledFormatFrontends.decision("parquet.preview").decision).toBe("available");

    const invalidNotProvided = [{
      id: "parquet.preview",
      decision: "notProvided",
    }] as unknown as Parameters<typeof admitFormatFrontends>[0];
    expect(errorCode(() => admitFormatFrontends(invalidNotProvided))).toBe("invalidDecision");
  });

  test("maps Workbench Query from the descriptor without running route projection", () => {
    let routeProjectionCalls = 0;
    const queryDescriptorModule: FormatFrontendModule = {
      descriptor: {
        targetKind: "parquetFile",
        functionIds: [...parquetFrontendModule.descriptor.functionIds],
        queryFunctionId: "parquet.query",
      },
      dispatchOperation: parquetFrontendModule.dispatchOperation,
      projectRoute(route, admitted) {
        routeProjectionCalls += 1;
        return parquetFrontendModule.projectRoute(route, admitted);
      },
    };
    const registry = createReducedFormatFrontendsForTest({
      available: ["parquet.recognize", "parquet.open", "parquet.query"],
      modules: [queryDescriptorModule, paimonFrontendModule],
    });
    expect(registry.projectQuery("parquetFile")).toEqual({
      kind: "function",
      targetKind: "parquetFile",
      action: "query",
      functionId: "parquet.query",
      decision: "available",
    });
    expect(routeProjectionCalls).toBe(0);

    const queryImpersonator: FormatFrontendModule = {
      descriptor: {
        ...parquetFrontendModule.descriptor,
        queryFunctionId: "parquet.open",
      },
      dispatchOperation: parquetFrontendModule.dispatchOperation,
      projectRoute: parquetFrontendModule.projectRoute,
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({
      modules: [queryImpersonator, paimonFrontendModule],
    }))).toBe("invalidModule");
  });

  test("rejects unknown, duplicate, invalid, and null selections", () => {
    expect(errorCode(() => admitFormatFrontends([
      { id: "parquet.telepathy", decision: "available" },
    ]))).toBe("unknownFunction");
    expect(errorCode(() => admitFormatFrontends([
      { id: "parquet.open", decision: "available" },
      { id: "parquet.open", decision: "notSelected" },
    ]))).toBe("duplicateFunction");
    expect(errorCode(() => admitFormatFrontends(
      [null] as unknown as Parameters<typeof admitFormatFrontends>[0],
    ))).toBe("invalidSelection");
    expect(errorCode(() => admitFormatFrontends(
      null as unknown as Parameters<typeof admitFormatFrontends>[0],
    ))).toBe("invalidSelection");
    const invalidDecision = [
      { id: "parquet.recognize", decision: "enabled" },
    ] as unknown as Parameters<typeof admitFormatFrontends>[0];
    expect(errorCode(() => admitFormatFrontends(invalidDecision))).toBe("invalidDecision");
  });

  test("enforces dependency closure and rejects dependency cycles", () => {
    expect(Object.keys(DOCUMENTED_REQUIRES).sort()).toEqual([...ALL_FORMAT_FUNCTION_IDS].sort());
    validateFormatFunctionDependencyGraph(DOCUMENTED_REQUIRES);
    for (const functionId of ALL_FORMAT_FUNCTION_IDS) {
      const closure = documentedClosure(functionId);
      expect(() => createReducedFormatFrontendsForTest({ available: closure })).not.toThrow();
      for (const required of DOCUMENTED_REQUIRES[functionId]) {
        expect(errorCode(() => createReducedFormatFrontendsForTest({
          available: closure.filter((id) => id !== required),
        }))).toBe("incompleteFunctionClosure");
      }
    }
    const cyclic = {
      ...DOCUMENTED_REQUIRES,
      "parquet.recognize": ["parquet.open"],
    } as FormatFunctionDependencyGraph;
    expect(errorCode(() => validateFormatFunctionDependencyGraph(cyclic)))
      .toBe("functionDependencyCycle");
  });

  test("rejects duplicate targets, owner mismatch, and available functions without owners", () => {
    const duplicateParquet: FormatFrontendModule = {
      descriptor: {
        targetKind: "parquetFile",
        functionIds: [],
        queryFunctionId: null,
      },
      dispatchOperation: parquetFrontendModule.dispatchOperation,
      projectRoute: parquetFrontendModule.projectRoute,
    };
    expect(errorCode(() => admitFormatFrontends(
      [],
      [parquetFrontendModule, duplicateParquet],
    ))).toBe("duplicateTargetKind");

    const wrongOwner: FormatFrontendModule = {
      descriptor: {
        targetKind: "paimonTable",
        functionIds: ["parquet.schema"],
        queryFunctionId: null,
      },
      dispatchOperation: paimonFrontendModule.dispatchOperation,
      projectRoute: paimonFrontendModule.projectRoute,
    };
    expect(errorCode(() => admitFormatFrontends([], [wrongOwner])))
      .toBe("frontendOwnerMismatch");

    expect(errorCode(() => admitFormatFrontends([
      { id: "parquet.recognize", decision: "available" },
    ], [paimonFrontendModule]))).toBe("availableWithoutFrontendOwner");

    const bypassTransport: FormatFrontendModule = {
      ...parquetFrontendModule,
      dispatchOperation: (async () => {
        throw new Error("bypass");
      }) as FormatFrontendModule["dispatchOperation"],
    };
    expect(errorCode(() => createReducedFormatFrontendsForTest({
      modules: [bypassTransport, paimonFrontendModule],
    }))).toBe("invalidModule");
  });

  test("defensively freezes registrations, snapshots, actions, and mutable projections", () => {
    const ids = [...parquetFrontendModule.descriptor.functionIds];
    const mutableProjection: {
      targetKind: "parquetFile";
      required: ProjectedFormatFunction;
    } = {
      targetKind: "parquetFile",
      required: { functionId: "parquet.open", decision: "available" },
    };
    const mutableDescriptor: {
      targetKind: "parquetFile";
      functionIds: FormatFunctionId[];
      queryFunctionId: FormatFunctionId | null;
    } = {
        targetKind: "parquetFile",
        functionIds: ids,
        queryFunctionId: "parquet.query",
    };
    const mutableModule: {
      descriptor: typeof mutableDescriptor;
      dispatchOperation: FormatFrontendModule["dispatchOperation"];
      projectRoute: FormatFrontendModule["projectRoute"];
    } = {
      descriptor: mutableDescriptor,
      dispatchOperation: parquetFrontendModule.dispatchOperation,
      projectRoute: () => mutableProjection,
    };
    const registry = createReducedFormatFrontendsForTest({
      available: ["parquet.recognize", "parquet.open", "parquet.query"],
      modules: [mutableModule, paimonFrontendModule],
    });
    const projection = projectParquet(registry, { page: "overview" });
    ids.length = 0;
    mutableDescriptor.queryFunctionId = null;
    mutableModule.dispatchOperation = (async () => {
      throw new Error("mutated transport");
    }) as FormatFrontendModule["dispatchOperation"];
    mutableModule.projectRoute = () => { throw new Error("mutated registration"); };
    mutableProjection.required = {
      functionId: "parquet.schema",
      decision: "notSelected" as FormatFunctionDecision,
    };

    expect(projection).toEqual({
      targetKind: "parquetFile",
      required: { functionId: "parquet.open", decision: "available" },
    });
    expect(registry.projectQuery("parquetFile")).toMatchObject({
      functionId: "parquet.query",
      decision: "available",
    });
    expect(Object.isFrozen(registry.snapshot)).toBe(true);
    expect(Object.isFrozen(registry.decision("parquet.open"))).toBe(true);
    expect(Object.isFrozen(projection)).toBe(true);
    expect(Object.isFrozen(projection.required)).toBe(true);
    expect("set" in registry.snapshot).toBe(false);
    expect("add" in registry.snapshot).toBe(false);
    expect(Object.isFrozen(projectPaimonPreview(
      bundledFormatFrontends,
      { page: "overview" },
    ))).toBe(true);
  });

  test("validates malicious module projections against target, declaration, and snapshot", () => {
    const available = ["parquet.recognize", "parquet.open"] as const;
    const moduleWith = (
      projectRoute: FormatFrontendModule["projectRoute"],
      functionIds = parquetFrontendModule.descriptor.functionIds,
    ): FormatFrontendModule => ({
      descriptor: {
        ...parquetFrontendModule.descriptor,
        functionIds,
      },
      dispatchOperation: parquetFrontendModule.dispatchOperation,
      projectRoute,
    });

    const wrongTarget = moduleWith((route, admitted) => ({
      ...parquetFrontendModule.projectRoute(route, admitted),
      targetKind: "paimonTable",
    }));
    const wrongTargetRegistry = createReducedFormatFrontendsForTest({
      available,
      modules: [wrongTarget, paimonFrontendModule],
    });
    expect(errorCode(() => projectParquet(wrongTargetRegistry, { page: "overview" })))
      .toBe("projectionTargetMismatch");

    const missingOpen = moduleWith(
      parquetFrontendModule.projectRoute,
      parquetFrontendModule.descriptor.functionIds.filter((id) => id !== "parquet.open"),
    );
    const undeclaredRegistry = createReducedFormatFrontendsForTest({
      modules: [missingOpen, paimonFrontendModule],
    });
    expect(errorCode(() => projectParquet(undeclaredRegistry, { page: "overview" })))
      .toBe("undeclaredProjectedFunction");

    const staleDecision = moduleWith((route, admitted) => ({
      ...parquetFrontendModule.projectRoute(route, admitted),
      required: { functionId: "parquet.open", decision: "notSelected" },
    }));
    const staleRegistry = createReducedFormatFrontendsForTest({
      available,
      modules: [staleDecision, paimonFrontendModule],
    });
    expect(errorCode(() => projectParquet(staleRegistry, { page: "overview" })))
      .toBe("projectionDecisionMismatch");
  });

  test("fails closed on conflicting or contradicted Paimon child format evidence", () => {
    const conflicting = paimonDataFile({
      within: { page: "overview" },
      physical: { kind: "orcFile", page: { page: "overview" } },
    });
    expect(errorCode(() => bundledFormatFrontends.projectRoute({
      kind: "paimonTable",
      page: conflicting,
    }))).toBe("conflictingChildRoute");
    expect(errorCode(() => projectPaimonPreview(
      bundledFormatFrontends,
      conflicting,
      "parquet",
    ))).toBe("conflictingChildRoute");

    expect(errorCode(() => projectPaimonPreview(
      bundledFormatFrontends,
      paimonDataFile({ within: { page: "overview" } }),
      "orc",
    ))).toBe("resolvedChildFormatMismatch");
  });
});
