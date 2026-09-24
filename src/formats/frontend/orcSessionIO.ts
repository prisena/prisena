import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { inspectorApi } from "../../api";
import { errorMessage } from "../../shared/errors";
import type { InspectionRoute } from "../../types";
import { addressedOrcStream } from "../../workbench/inspectionRoute";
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

export interface OrcSessionIO extends FormatSessionIOContribution {
  loadOrcSchemaPage(sessionId: string, offset: number): Promise<void>;
  loadOrcStripePage(sessionId: string, offset: number): Promise<void>;
  loadOrcColumnPage(sessionId: string, stripe: number, offset: number): Promise<void>;
  loadOrcStreamPage(sessionId: string, stripe: number, column: number): Promise<void>;
  introspectOrcStream(
    sessionId: string,
    tabId: string,
    stripe: number,
    stream: number,
    offset?: number,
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
    && session.overview.targetKind === "orcFile",
  );
}

function publishFailure(
  runtime: LegacyFormatSessionIORuntime,
  sessionId: string,
  error: unknown,
): void {
  runtime.dispatch({
    type: "orc/metadata-failed",
    sessionId,
    error: errorMessage(error),
  });
}

/** Standalone ORC structure reads owned by the selected ORC frontend module. */
export function createOrcSessionIO(runtime: LegacyFormatSessionIORuntime): OrcSessionIO {
  const loadOrcSchemaPage = async (sessionId: string, offset: number) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "orc.schema")) return;
    try {
      const page = await inspectorApi.getOrcSchema(
        sessionId,
        offset,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "orc/schema-loaded",
        sessionId,
        subjectKey: "session",
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadOrcStripePage = async (sessionId: string, offset: number) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "orc.stripes")) return;
    try {
      const page = await inspectorApi.getOrcStripes(
        sessionId,
        offset,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "orc/stripes-loaded",
        sessionId,
        subjectKey: "session",
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadOrcColumnPage = async (
    sessionId: string,
    stripe: number,
    offset: number,
  ) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "orc.streams")) return;
    try {
      const page = await inspectorApi.getOrcStripeColumns(
        sessionId,
        stripe,
        offset,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "orc/columns-loaded",
        sessionId,
        subjectKey: "session",
        stripe,
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const loadOrcStreamPage = async (
    sessionId: string,
    stripe: number,
    column: number,
  ) => {
    if (!ownsLiveSession(runtime, sessionId) || !requireFunction(runtime, "orc.streams")) return;
    try {
      const page = await inspectorApi.getOrcStreams(
        sessionId,
        stripe,
        column,
        0,
        structureWindowRows(),
      );
      if (!ownsLiveSession(runtime, sessionId)) return;
      runtime.dispatch({
        type: "orc/streams-loaded",
        sessionId,
        subjectKey: "session",
        key: `${stripe}:${column}`,
        page,
      });
    } catch (error) {
      publishFailure(runtime, sessionId, error);
    }
  };

  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    if (
      route.root !== "file"
      || route.file.kind !== "orcFile"
      || !ownsLiveSession(runtime, sessionId)
      || !runtime.routeIsOpen(sessionId, route)
    ) return;
    const required = runtime.formatFunctions.projectRoute(route.file).required.functionId;
    if (!requireFunction(runtime, required)) return;
    await runtime.ensureQuickLook(sessionId, route);
    if (!runtime.routeIsOpen(sessionId, route)) return;

    const page = route.file.page;
    if (page.page === "overview" || page.page === "schema") {
      await loadOrcSchemaPage(sessionId, 0);
    }
    if (page.page === "overview" || page.page === "stripes") {
      await loadOrcStripePage(sessionId, 0);
      return;
    }
    if (page.page === "stripe") {
      if (!requireFunction(runtime, "orc.streams")) return;
      try {
        const [columns, streams] = await Promise.all([
          inspectorApi.getOrcStripeColumns(
            sessionId,
            page.stripe,
            0,
            structureWindowRows(),
          ),
          inspectorApi.getOrcStreams(
            sessionId,
            page.stripe,
            undefined,
            0,
            structureWindowRows(),
          ),
        ]);
        if (!runtime.routeIsOpen(sessionId, route) || !ownsLiveSession(runtime, sessionId)) return;
        runtime.dispatch({
          type: "orc/columns-loaded",
          sessionId,
          subjectKey: "session",
          stripe: page.stripe,
          page: columns,
        });
        runtime.dispatch({
          type: "orc/streams-loaded",
          sessionId,
          subjectKey: "session",
          key: `${page.stripe}:all`,
          page: streams,
        });
      } catch (error) {
        publishFailure(runtime, sessionId, error);
      }
      return;
    }
    if (page.page === "column") {
      await loadOrcStreamPage(sessionId, page.stripe, page.column);
      return;
    }
    if (page.page === "stream" || page.page === "stream-stored-payload") {
      if (!requireFunction(runtime, "orc.streams")) return;
      try {
        const streams = await inspectorApi.getOrcStreams(
          sessionId,
          page.stripe,
          undefined,
          0,
          structureWindowRows(),
        );
        if (!runtime.routeIsOpen(sessionId, route) || !ownsLiveSession(runtime, sessionId)) return;
        runtime.dispatch({
          type: "orc/streams-loaded",
          sessionId,
          subjectKey: "session",
          key: `${page.stripe}:all`,
          page: streams,
        });
      } catch (error) {
        publishFailure(runtime, sessionId, error);
      }
    }
  };

  const introspectOrcStream = async (
    sessionId: string,
    tabId: string,
    stripe: number,
    stream: number,
    offset = 0,
  ) => {
    if (
      !ownsLiveSession(runtime, sessionId)
      || !requireFunction(runtime, "orc.stream-introspect")
    ) return;
    const tab = getTabState(runtime.getWorkspace(), tabId);
    const addressed = tab?.kind === "file" && tab.sessionId === sessionId
      ? addressedOrcStream(tab.route)
      : null;
    if (!addressed || addressed.stripe !== stripe || addressed.stream !== stream) return;

    const subjectKey = "session";
    const key = `${stripe}:${stream}`;
    const requestId = runtime.nextDetailRequestId();
    const retained = getSessionState(runtime.getWorkspace(), sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      && retained.orcStreamDetails[key]?.storageEntries.offset === offset
      ? retained.orcStreamDetails[key]
      : undefined;
    const started = runtime.dispatch({
      type: "orc/stream-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      stripe,
      stream,
      offset,
      limit: structureWindowRows(),
    });
    if (!started) return;
    if (retainedDetail) {
      runtime.dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectOrcStream(
        sessionId,
        stripe,
        stream,
        undefined,
        offset,
        structureWindowRows(),
      );
      runtime.dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail,
      });
    } catch (error) {
      runtime.dispatch({
        type: "orc/stream-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        stripe,
        stream,
        offset,
        limit: structureWindowRows(),
        error: errorMessage(error),
      });
    }
  };

  return {
    loadOrcSchemaPage,
    loadOrcStripePage,
    loadOrcColumnPage,
    loadOrcStreamPage,
    introspectOrcStream,
    ensureRouteData,
    initializeSession: ensureRouteData,
  };
}
