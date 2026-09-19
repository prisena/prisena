import type { DeltaTableRoute, ParquetFileRoute } from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type DeltaFunctionId,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
} from "./types";

export const DELTA_FUNCTION_IDS = Object.freeze([
  "delta.recognize",
  "delta.open",
  "delta.revision",
  "delta.log",
  "delta.files",
  "delta.change-data",
  "delta.tombstones",
  "delta.provider-inventory",
  "delta.quick-look",
  "delta.query",
  "delta.generate",
  "delta.child.parquet.structure",
  "delta.child.parquet.preview",
  "delta.child.parquet.page-introspect",
] satisfies readonly DeltaFunctionId[]);

function parquetChild(route: ParquetFileRoute): DeltaFunctionId {
  return route.page === "page-stored-payload"
    ? "delta.child.parquet.page-introspect"
    : "delta.child.parquet.structure";
}

/** The one Function that owns each Delta Route. */
export function deltaRouteFunction(route: DeltaTableRoute): DeltaFunctionId {
  switch (route.page) {
    case "overview": return "delta.open";
    case "bound-version":
    case "protocol":
    case "metadata":
    case "capabilities": return "delta.revision";
    case "log-artifacts":
    case "log-artifact":
    case "retained-raw":
    case "action-occurrences":
    case "action-occurrence": return "delta.log";
    case "cdf": return "delta.change-data";
    case "cdf-file": return route.within === null ? "delta.change-data" : parquetChild(route.within);
    case "active-files":
    case "partition-values":
    case "statistics":
    case "deletion-vector": return "delta.files";
    case "active-file": return route.within === null ? "delta.files" : parquetChild(route.within);
    case "tombstones":
    case "tombstone": return "delta.tombstones";
    case "provider-inventory": return "delta.provider-inventory";
  }
}

export function projectDeltaQuickLook(
  capabilities: FormatCapabilities,
  _route: DeltaTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "deltaTable", "quickLook", "delta.quick-look");
}

/** Explicit Parquet Page Introspect owned by a Delta member-file route. */
export function projectDeltaParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: DeltaTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  const within = route.page === "active-file" || route.page === "cdf-file" ? route.within : null;
  if (within?.page !== "page") {
    return notApplicableFormatNativeAction("deltaTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "deltaTable",
    "pageIntrospect",
    "delta.child.parquet.page-introspect",
  );
}

export const deltaFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "deltaTable",
    formatId: "delta",
    functionIds: DELTA_FUNCTION_IDS,
    queryFunctionId: "delta.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "deltaTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Delta frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "deltaTable",
      projectedFunction(capabilities, deltaRouteFunction(route.page)),
    );
  },
});
