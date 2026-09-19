import type { HudiTableRoute, ParquetFileRoute } from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type HudiFunctionId,
} from "./types";

export const HUDI_FUNCTION_IDS = Object.freeze([
  "hudi.recognize",
  "hudi.open",
  "hudi.instant",
  "hudi.timeline",
  "hudi.layout",
  "hudi.artifacts",
  "hudi.raw-values",
  "hudi.provider-inventory",
  "hudi.quick-look",
  "hudi.query",
  "hudi.generate",
  "hudi.child.parquet.structure",
  "hudi.child.parquet.preview",
  "hudi.child.parquet.page-introspect",
] satisfies readonly HudiFunctionId[]);

function parquetChild(route: ParquetFileRoute): HudiFunctionId {
  return route.page === "page-stored-payload"
    ? "hudi.child.parquet.page-introspect"
    : "hudi.child.parquet.structure";
}

/** The one Function that owns each Hudi Route. */
export function hudiRouteFunction(route: HudiTableRoute): HudiFunctionId {
  switch (route.page) {
    case "overview": return "hudi.open";
    case "bound-instant":
    case "table-contract":
    case "operations":
    case "capabilities":
    case "resource-account": return "hudi.instant";
    case "provider-inventory": return "hudi.provider-inventory";
    case "timeline":
    case "instant-metadata": return "hudi.timeline";
    case "partitions":
    case "file-groups":
    case "file-slices": return "hudi.layout";
    case "artifacts":
    case "artifact":
    case "log-blocks":
    case "active-base-files": return "hudi.artifacts";
    case "active-base-file": return route.within === null ? "hudi.artifacts" : parquetChild(route.within);
    case "raw-values":
    case "raw-value": return "hudi.raw-values";
  }
}

export function projectHudiQuickLook(
  capabilities: FormatCapabilities,
  _route: HudiTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "hudiTable", "quickLook", "hudi.quick-look");
}

/** Explicit Parquet Page Introspect owned by a Hudi base-file route. */
export function projectHudiParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: HudiTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "active-base-file" || route.within?.page !== "page") {
    return notApplicableFormatNativeAction("hudiTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "hudiTable",
    "pageIntrospect",
    "hudi.child.parquet.page-introspect",
  );
}

export const hudiFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "hudiTable",
    formatId: "hudi",
    functionIds: HUDI_FUNCTION_IDS,
    queryFunctionId: "hudi.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "hudiTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Hudi frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "hudiTable",
      projectedFunction(capabilities, hudiRouteFunction(route.page)),
    );
  },
});
