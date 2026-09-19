import type { CsvFileRoute } from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectFormatNativeAction,
  projectedFunction,
  type CsvFunctionId,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
} from "./types";

export const CSV_FUNCTION_IDS = Object.freeze([
  "csv.recognize",
  "csv.open",
  "csv.contract",
  "csv.quick-look",
  "csv.preview",
  "csv.query",
  "csv.generate",
] satisfies readonly CsvFunctionId[]);

/** The one Function that owns each CSV Route. */
export function csvRouteFunction(route: CsvFileRoute): CsvFunctionId {
  switch (route.page) {
    case "overview": return "csv.open";
    case "contract": return "csv.contract";
  }
}

export function projectCsvPreview(
  capabilities: FormatCapabilities,
  _route: CsvFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "csvFile", "preview", "csv.preview");
}

export function projectCsvQuickLook(
  capabilities: FormatCapabilities,
  _route: CsvFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "csvFile", "quickLook", "csv.quick-look");
}

export const csvFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "csvFile",
    formatId: "csv",
    functionIds: CSV_FUNCTION_IDS,
    queryFunctionId: "csv.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "csvFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "csvFile",
      projectedFunction(capabilities, csvRouteFunction(route.page)),
    );
  },
});
