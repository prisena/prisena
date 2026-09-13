import type {
  AvroFileRoute,
  OrcFileRoute,
  PaimonDataFileFormat,
  PaimonTableRoute,
  ParquetFileRoute,
} from "../../types";
import { paimonQuickLookSubject } from "../../components/paimon/quickLookPaimon";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  unresolvedChildFormatAction,
  type AdmittedFormatFunctions,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type PaimonFunctionId,
} from "./types";

export const PAIMON_FUNCTION_IDS = Object.freeze([
  "paimon.recognize",
  "paimon.open",
  "paimon.snapshot",
  "paimon.schema",
  "paimon.manifests",
  "paimon.membership",
  "paimon.layout",
  "paimon.changelog",
  "paimon.indexes",
  "paimon.quick-look",
  "paimon.logical-preview",
  "paimon.query",
  "paimon.generate",
  "paimon.child.parquet.structure",
  "paimon.child.parquet.preview",
  "paimon.child.parquet.page-introspect",
  "paimon.child.orc.structure",
  "paimon.child.orc.preview",
  "paimon.child.orc.stream-introspect",
  "paimon.child.avro.structure",
  "paimon.child.avro.preview",
  "paimon.child.avro.block-detail",
] satisfies readonly PaimonFunctionId[]);

type PaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }>;
type KnownPaimonChildFormat = Exclude<PaimonDataFileFormat, "unknown">;

function parquetChildRequired(route: ParquetFileRoute): PaimonFunctionId {
  return route.page === "page-stored-payload"
    ? "paimon.child.parquet.page-introspect"
    : "paimon.child.parquet.structure";
}

function orcChildRequired(route: OrcFileRoute): PaimonFunctionId {
  return route.page === "stream-entries" || route.page === "stream-stored-payload"
    ? "paimon.child.orc.stream-introspect"
    : "paimon.child.orc.structure";
}

function avroChildRequired(route: AvroFileRoute): PaimonFunctionId {
  return route.page === "block-stored-payload"
    ? "paimon.child.avro.block-detail"
    : "paimon.child.avro.structure";
}

function childFormatFromRoute(route: PaimonDataFileRoute): KnownPaimonChildFormat | null {
  if (route.within !== null && route.physical != null) {
    throw new FormatFrontendError(
      "conflictingChildRoute",
      "A Paimon data-file Route cannot address Parquet and ORC/Avro children together",
    );
  }
  if (route.within !== null) return "parquet";
  if (route.physical?.kind === "orcFile") return "orc";
  if (route.physical?.kind === "avroFile") return "avro";
  return null;
}

function resolveChildFormat(
  route: PaimonDataFileRoute,
  resolvedChildFormat: PaimonDataFileFormat | null,
): KnownPaimonChildFormat | null {
  const routed = childFormatFromRoute(route);
  const resolved = resolvedChildFormat === "unknown" ? null : resolvedChildFormat;
  if (routed !== null && resolved !== null && routed !== resolved) {
    throw new FormatFrontendError(
      "resolvedChildFormatMismatch",
      `Paimon child Route addresses ${routed}, but retained identity resolves ${resolved}`,
    );
  }
  return routed ?? resolved;
}

function childRequired(route: PaimonDataFileRoute): PaimonFunctionId | null {
  childFormatFromRoute(route);
  if (route.within !== null) return parquetChildRequired(route.within);
  if (route.physical?.kind === "orcFile") return orcChildRequired(route.physical.page);
  if (route.physical?.kind === "avroFile") return avroChildRequired(route.physical.page);
  return null;
}

function requiredFunction(route: PaimonTableRoute): PaimonFunctionId {
  switch (route.page) {
    case "overview":
    case "capabilities": return "paimon.open";
    case "snapshot":
    case "current-revision": return "paimon.snapshot";
    case "schema": return "paimon.schema";
    case "manifests":
    case "manifest":
    case "manifest-entry": return "paimon.manifests";
    case "data-files": return "paimon.membership";
    case "data-file": return childRequired(route) ?? "paimon.membership";
    case "layout": return "paimon.layout";
    case "changelog": return "paimon.changelog";
    case "index":
    case "deletion-vector": return "paimon.indexes";
  }
}

function isLogicalPreviewRoute(route: PaimonTableRoute): boolean {
  return route.page === "overview"
    || route.page === "snapshot"
    || route.page === "schema"
    || route.page === "current-revision"
    || route.page === "data-files"
    || route.page === "layout";
}

function childPreviewFunction(
  route: PaimonDataFileRoute,
  resolvedChildFormat: PaimonDataFileFormat | null,
): PaimonFunctionId | null {
  const childFormat = resolveChildFormat(route, resolvedChildFormat);
  switch (childFormat) {
    case "parquet": return "paimon.child.parquet.preview";
    case "orc": return "paimon.child.orc.preview";
    case "avro": return "paimon.child.avro.preview";
    case null: return null;
  }
}

/**
 * Preview is a Paimon-native action: table scopes use the logical projection,
 * while a member landing page needs its already-resolved retained file format.
 */
export function projectPaimonPreview(
  admitted: AdmittedFormatFunctions,
  route: PaimonTableRoute,
  resolvedChildFormat: PaimonDataFileFormat | null = null,
): FormatNativeActionProjection<"preview"> {
  if (isLogicalPreviewRoute(route)) {
    return projectFormatNativeAction(
      admitted,
      "paimonTable",
      "preview",
      "paimon.logical-preview",
    );
  }
  if (route.page !== "data-file") {
    return notApplicableFormatNativeAction("paimonTable", "preview");
  }
  const functionId = childPreviewFunction(route, resolvedChildFormat);
  if (functionId === null) {
    return unresolvedChildFormatAction("paimonTable", "preview");
  }
  return projectFormatNativeAction(
    admitted,
    "paimonTable",
    "preview",
    functionId,
  );
}

/**
 * Paimon's own Quick Look covers table scopes and nested Parquet subjects. ORC
 * and Avro children have no Paimon Quick Look counterpart in this contract.
 */
export function projectPaimonQuickLook(
  admitted: AdmittedFormatFunctions,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (route.page === "data-file") {
    const childFormat = childFormatFromRoute(route);
    if (childFormat === "orc" || childFormat === "avro") {
      return projectFormatNativeAction(
        admitted,
        "paimonTable",
        "quickLook",
        null,
      );
    }
  }
  if (paimonQuickLookSubject(route) === null) {
    return notApplicableFormatNativeAction("paimonTable", "quickLook");
  }
  return projectFormatNativeAction(
    admitted,
    "paimonTable",
    "quickLook",
    "paimon.quick-look",
  );
}

/** Explicit Parquet Page Introspect owned by a Paimon member-file route. */
export function projectPaimonParquetPageIntrospect(
  admitted: AdmittedFormatFunctions,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  let functionId: PaimonFunctionId | null = null;
  if (route.page === "data-file") {
    childFormatFromRoute(route);
    if (route.within?.page === "page") {
      functionId = "paimon.child.parquet.page-introspect";
    }
  }
  if (functionId === null) {
    return notApplicableFormatNativeAction("paimonTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    admitted,
    "paimonTable",
    "pageIntrospect",
    functionId,
  );
}

export const paimonFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "paimonTable",
    functionIds: PAIMON_FUNCTION_IDS,
    queryFunctionId: "paimon.query",
  }),
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    admitted: AdmittedFormatFunctions,
  ) {
    if (route.kind !== "paimonTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Paimon frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "paimonTable",
      projectedFunction(admitted, requiredFunction(route.page)),
    );
  },
});
