import { useI18n } from "../../i18n";
import { auditorText } from "../../i18n/plugins/parquet-auditor";
import type { FormatFilePresentationInput } from "./types";
import { defineCompleteFrontend } from "./completePlugin";
import { reduceAuditorPreview, type AuditorPreviewAction } from "./parquetAuditorPreviewState";
import type { FileTabRoute, InspectionPreviewState } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { hasFullParquetEvidence } from "../../shared/openEvidence";
import type { FileOverview, FileRoute, InspectionRoute, ParquetInspectorData } from "../../types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
} from "./types";

export const PARQUET_AUDITOR_PROVIDER_ID = "prisena.plugin.parquet-auditor.v1";
export const PARQUET_AUDITOR_FILE_KEY = "verification";

const overviewRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
};
const verificationRoute: InspectionRoute = {
  root: "file", file: {
    kind: "parquetFile", page: {
      page: "plugin", providerId: PARQUET_AUDITOR_PROVIDER_ID,
      key: PARQUET_AUDITOR_FILE_KEY,
    }
  },
};

function auditorFileRoute(route: FileRoute): "overview" | "verification" {
  if (route.kind !== "parquetFile") {
    throw new FormatFrontendError("routeTargetMismatch", "Auditor cannot own another format");
  }
  if (route.page.page === "overview") return "overview";
  if (route.page.page === "plugin"
    && route.page.providerId === PARQUET_AUDITOR_PROVIDER_ID
    && route.page.key === PARQUET_AUDITOR_FILE_KEY) return "verification";
  throw new FormatFrontendError("routeTargetMismatch", "Auditor did not admit this File page");
}

interface AuditorFileState { auditorModel: string; preview: InspectionPreviewState | null }
function fileState(value: unknown): AuditorFileState {
  if (!value || typeof value !== "object" || !("auditorModel" in value)
    || value.auditorModel !== "parquet-auditor-file-v1" || !("preview" in value)) {
    throw new Error("Auditor File state is foreign");
  }
  return value as AuditorFileState;
}

function AuditorFilePage({ session, route, onNavigate }: FormatFilePresentationInput) {
  const { t, locale, formats } = useI18n();
  const page = auditorFileRoute(route);
  return (
    <section className="parquet-auditor-file" aria-label={auditorText("fileLabel", undefined, locale)}>
      <h1>{auditorText(page === "overview" ? "sourceTitle" : "verification", undefined, locale)}</h1>
      <p>{session.tab.sourceName}</p>
      <p>{session.tab.sourceRevision}</p>
      {session.data.targetKind === "parquetFile" && session.data.overview && <>
        <p>{auditorText("shape", { rows: formats.number(session.data.overview.rowCount), columns: formats.number(session.data.overview.leafColumnCount) }, locale)}</p>
        <p>{auditorText("schemaFields", { captured: formats.number(Math.min(50, session.data.overview.schema.length)), total: formats.number(session.data.overview.schema.length) }, locale)}</p>
        <ul aria-label={auditorText("schemaLabel", undefined, locale)} style={{ overflowWrap: "anywhere" }}>{session.data.overview.schema.slice(0, 50).map(field => <li key={field.name}>{field.name}</li>)}</ul>
      </>}
      <button type="button" disabled={page !== "overview"}
        title={page === "overview" ? undefined : auditorText("previewFromOverview", undefined, locale)}
        onClick={() => void session.actions.loadPreview({ kind: "file" }, 0)}>{t("preview.action")}</button>
      <button type="button" onClick={() => onNavigate(page === "overview" ? verificationRoute : overviewRoute)}>
        {page === "overview" ? auditorText("verification", undefined, locale) : t("nav.overview")}
      </button>
      <button type="button" onClick={() => onNavigate({ root: "query" })}>{t("nav.query")}</button>
    </section>
  );
}

/** A small, independent File model; no default Parquet module or private state is reused. */
export const parquetAuditorFrontendModule = /* @__PURE__ */ defineCompleteFrontend({
  sessionState: Object.freeze({
    create: (overview: FileOverview) => Object.freeze({
      sourceRevision: overview.sourceRevision,
      auditorModel: "parquet-auditor-session-v1" as const,
    })
  }),
  fileState: Object.freeze({
    create: () => ({ auditorModel: "parquet-auditor-file-v1", preview: null }),
    readPreview: (value: unknown) => fileState(value).preview,
    withPreview: (value: unknown, preview: InspectionPreviewState | null) => ({ ...fileState(value), preview }),
    transitionPreview(value: unknown, route: FileTabRoute, action: unknown, busy: boolean) {
      const state = fileState(value);
      const preview = reduceAuditorPreview(state.preview, route, action as AuditorPreviewAction, busy);
      return preview === undefined ? undefined : { ...state, preview };
    },
  }),
  file: {
    view: {
      kind: "session", render: input => <AuditorFilePage {...input} />
    },
    projectRoute(route, capabilities) {
      auditorFileRoute(route);
      return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
    },
    acceptPrivateFileRoute: (key) => key === PARQUET_AUDITOR_FILE_KEY,
    navigation: {
      routeLabel(route) {
        return auditorText(auditorFileRoute(route) === "overview" ? "sourceRoute" : "verification");
      },
      projectSectionRoute(_session, _route, section) {
        return section === "query" ? { root: "query" } : overviewRoute;
      },
      projectNavigation(session, labels) {
        return {
          id: "auditor-file", label: session.tab.sourceName, route: overviewRoute,
          children: [
            { id: "auditor-open", label: labels.fileOverview, route: verificationRoute, children: [] },
            { id: "auditor-query", label: labels.query, route: { root: "query" }, children: [] },
          ]
        };
      },
      projectOutline(session, labels) {
        const routes = [
          { id: "auditor-file", label: labels.fileOverview, route: overviewRoute },
          { id: "auditor-verification", label: auditorText("verification"), route: verificationRoute },
          { id: "auditor-query", label: labels.query, route: { root: "query" } as InspectionRoute },
        ];
        return routes.map(({ id, label, route }) => ({
          id, label, route, depth: 0,
          current: inspectionRouteKey(session.route) === inspectionRouteKey(route),
          expandable: false, expanded: false
        }));
      },
      outlineAncestorIds: () => [],
      outlineLoadIsAvailable: () => false,
      outlineRouteAllowsExpansion: () => false,
      projectBreadcrumbs(session, items) {
        return session.route.root === "file"
          && session.route.file.kind === "parquetFile"
          && session.route.file.page.page === "plugin"
          ? [...items, {
            key: "auditor-verification", label: auditorText("verification"),
            tone: "file" as const
          }]
          : [...items];
      }
    }
  },
  metadata: {
    projectData(input): ParquetInspectorData {
      if (!hasFullParquetEvidence(input.overview)) {
        throw new FormatFrontendError("projectionTargetMismatch", "Auditor requires its validated metadata");
      }
      return {
        targetKind: "parquetFile", overview: input.overview, quickLook: {},
        rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0,
        columnPaths: {}, columnChunks: {}, pages: {}, preview: input.preview,
        pageDetail: null, query: null,
      };
    }
  },
  preview: {
    projectPreview(route, capabilities) {
      if (auditorFileRoute(route) !== "overview") return { kind: "notApplicable" as const,
        targetKind: "parquetFile" as const, action: "preview" as const };
      return { kind: "function" as const, targetKind: "parquetFile" as const, action: "preview" as const, ...projectedFunction(capabilities, "parquet.preview") };
    },
    readScopedPreview: (input) => input.readRows()
  },
  query: {
    defaultQuery: () => "SELECT COUNT(*) AS total FROM data",
    queryCompletionFields: () => []
  }
});
