import type { OrcFileRoute } from "../../types";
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
  type OrcFunctionId,
} from "./types";

export const ORC_FUNCTION_IDS = Object.freeze([
  "orc.recognize",
  "orc.open",
  "orc.schema",
  "orc.stripes",
  "orc.streams",
  "orc.quick-look",
  "orc.preview",
  "orc.stream-introspect",
  "orc.query",
  "orc.generate",
] satisfies readonly OrcFunctionId[]);

/** The one Function that owns each standalone ORC Route. */
export function orcRouteFunction(route: OrcFileRoute): OrcFunctionId {
  switch (route.page) {
    case "overview": return "orc.open";
    case "schema": return "orc.schema";
    case "stripes":
    case "stripe": return "orc.stripes";
    case "stripe-streams":
    case "column":
    case "stream": return "orc.streams";
    case "stream-entries":
    case "stream-stored-payload": return "orc.stream-introspect";
  }
}

/** Explicit Stream Introspect for a standalone ORC Session. */
export function projectOrcStreamIntrospect(
  capabilities: FormatCapabilities,
  route: OrcFileRoute,
): FormatNativeActionProjection<"streamIntrospect"> {
  if (route.page !== "stream") {
    return notApplicableFormatNativeAction("orcFile", "streamIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "orcFile",
    "streamIntrospect",
    "orc.stream-introspect",
  );
}

export function projectOrcPreview(
  capabilities: FormatCapabilities,
  _route: OrcFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "orcFile", "preview", "orc.preview");
}

export function projectOrcQuickLook(
  capabilities: FormatCapabilities,
  _route: OrcFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "orcFile", "quickLook", "orc.quick-look");
}

export const orcFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "orcFile",
    formatId: "orc",
    functionIds: ORC_FUNCTION_IDS,
    queryFunctionId: "orc.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "orcFile",
      projectedFunction(capabilities, orcRouteFunction(route.page)),
    );
  },
});
