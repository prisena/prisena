import type { AvroFileRoute } from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type AvroFunctionId,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
} from "./types";

export const AVRO_FUNCTION_IDS = Object.freeze([
  "avro.recognize",
  "avro.open",
  "avro.header",
  "avro.schema",
  "avro.blocks",
  "avro.quick-look",
  "avro.preview",
  "avro.block-detail",
  "avro.query",
  "avro.generate",
] satisfies readonly AvroFunctionId[]);

/** The one Function that owns each standalone Avro Route. */
export function avroRouteFunction(route: AvroFileRoute): AvroFunctionId {
  switch (route.page) {
    case "overview": return "avro.open";
    case "header": return "avro.header";
    case "schema": return "avro.schema";
    case "blocks":
    case "block": return "avro.blocks";
    case "block-stored-payload": return "avro.block-detail";
  }
}

/** Explicit Block Detail for a standalone Avro Session. */
export function projectAvroBlockDetail(
  capabilities: FormatCapabilities,
  route: AvroFileRoute,
): FormatNativeActionProjection<"blockDetail"> {
  if (route.page !== "block") {
    return notApplicableFormatNativeAction("avroFile", "blockDetail");
  }
  return projectFormatNativeAction(capabilities, "avroFile", "blockDetail", "avro.block-detail");
}

export function projectAvroPreview(
  capabilities: FormatCapabilities,
  _route: AvroFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "avroFile", "preview", "avro.preview");
}

export function projectAvroQuickLook(
  capabilities: FormatCapabilities,
  _route: AvroFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "avroFile", "quickLook", "avro.quick-look");
}

export const avroFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "avroFile",
    formatId: "avro",
    functionIds: AVRO_FUNCTION_IDS,
    queryFunctionId: "avro.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "avroFile",
      projectedFunction(capabilities, avroRouteFunction(route.page)),
    );
  },
});
