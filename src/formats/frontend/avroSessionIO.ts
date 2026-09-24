import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { inspectorApi } from "../../api";
import { errorMessage } from "../../shared/errors";
import type { InspectionRoute } from "../../types";
import { addressedAvroBlock } from "../../workbench/inspectionRoute";
import { structureWindowRows } from "../../workbench/inspectionPaging";
import {
  getSessionState,
  getTabState,
} from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import {
  FormatFrontendError,
  type FormatFunctionId,
  type FormatSessionIOContribution,
} from "./types";

export interface AvroSessionIO extends FormatSessionIOContribution {
  loadAvroSchemaPage(sessionId: string, offset: number): Promise<void>;
  loadAvroBlockPage(sessionId: string, offset: number): Promise<void>;
  introspectAvroBlock(
    sessionId: string,
    tabId: string,
    block: number,
  ): Promise<void>;
}

function requireFunction(
  runtime: LegacyFormatSessionIORuntime,
  functionId: FormatFunctionId,
): boolean {
  try {
    runtime.formatFunctions.requireRequestable(functionId);
    return true;
  } catch (error) {
    if (error instanceof FormatFrontendError && error.code === "functionUnavailable") {
      return false;
    }
    throw error;
  }
}

function ownsLiveSession(runtime: LegacyFormatSessionIORuntime, sessionId: string): boolean {
  const session = getSessionState(runtime.getWorkspace(), sessionId);
  return Boolean(
    session
    && sessionIsLive(session)
    && session.overview.targetKind === "avroFile",
  );
}

function publishFailure(
  runtime: LegacyFormatSessionIORuntime,
  sessionId: string,
  error: unknown,
): void {
  runtime.dispatch({
    type: "avro/metadata-failed",
    sessionId,
    error: errorMessage(error),
  });
}

/** Standalone Avro structure and Block Detail reads owned by the Avro module. */
export function createAvroSessionIO(runtime: LegacyFormatSessionIORuntime): AvroSessionIO {
  const loadAvroHeader = async (sessionId: string) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "avro.header")) return;
    try {
      const header = await inspectorApi.getAvroHeader(sessionId);
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "avro/header-loaded",
        sessionId,
        subjectKey: "session",
        header,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadAvroSchemaPage = async (sessionId: string, offset: number) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "avro.schema")) return;
    try {
      const page = await inspectorApi.getAvroSchema(
        sessionId,
        offset,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "avro/schema-loaded",
        sessionId,
        subjectKey: "session",
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadAvroBlockPage = async (sessionId: string, offset: number) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "avro.blocks")) return;
    try {
      const page = await inspectorApi.getAvroBlocks(
        sessionId,
        offset,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "avro/blocks-loaded",
        sessionId,
        subjectKey: "session",
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadInitialStructure = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const initialFunctionIds = [
      "avro.header",
      "avro.schema",
      "avro.blocks",
    ] as const satisfies readonly FormatFunctionId[];
    const completeStructureSelected = initialFunctionIds.every(
      (functionId) => requireFunction(runtime, functionId),
    );
    if (!completeStructureSelected) {
      await Promise.all([
        loadAvroHeader(sessionId),
        loadAvroSchemaPage(sessionId, 0),
        loadAvroBlockPage(sessionId, 0),
      ]);
      return;
    }
    try {
      const [header, schema, blocks] = await Promise.all([
        inspectorApi.getAvroHeader(sessionId),
        inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows()),
        inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows()),
      ]);
      if (
        !ownsLiveSession(runtime, sessionId)
        || !runtime.routeIsOpen(sessionId, route)
      ) return;
      runtime.dispatch({
        type: "avro/structure-loaded",
        sessionId,
        subjectKey: "session",
        header,
        schema,
        blocks,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    if (
      route.root !== "file"
      || route.file.kind !== "avroFile"
      || !ownsLiveSession(runtime, sessionId)
      || !runtime.routeIsOpen(sessionId, route)
    ) return;
    const required = runtime.formatFunctions.projectRoute(route.file).required.functionId;
    if (!requireFunction(runtime, required)) return;
    await runtime.ensureQuickLook(sessionId, route);
    if (!runtime.routeIsOpen(sessionId, route)) return;

    switch (route.file.page.page) {
      case "overview":
        await loadInitialStructure(sessionId, route);
        return;
      case "header":
        await loadAvroHeader(sessionId);
        return;
      case "schema":
        await Promise.all([
          loadAvroHeader(sessionId),
          loadAvroSchemaPage(sessionId, 0),
        ]);
        return;
      case "blocks":
      case "block":
      case "block-stored-payload":
        await loadAvroBlockPage(sessionId, 0);
    }
  };

  const introspectAvroBlock = async (
    sessionId: string,
    tabId: string,
    block: number,
  ) => {
    if (
      !ownsLiveSession(runtime, sessionId)
      || !requireFunction(runtime, "avro.block-detail")
    ) return;
    const tab = getTabState(runtime.getWorkspace(), tabId);
    const addressed = tab?.kind === "file" && tab.sessionId === sessionId
      ? addressedAvroBlock(tab.route)
      : null;
    if (addressed !== block) return;

    const subjectKey = "session";
    const requestId = runtime.nextDetailRequestId();
    const retained = getSessionState(runtime.getWorkspace(), sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      ? retained.avroBlockDetails[block]
      : undefined;
    const started = runtime.dispatch({
      type: "avro/block-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      block,
    });
    if (!started) return;
    if (retainedDetail) {
      runtime.dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectAvroBlock(sessionId, block);
      runtime.dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail,
      });
    } catch (error) {
      runtime.dispatch({
        type: "avro/block-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        error: errorMessage(error),
      });
    }
  };

  return {
    loadAvroSchemaPage,
    loadAvroBlockPage,
    introspectAvroBlock,
    ensureRouteData,
    initializeSession: ensureRouteData,
  };
}
