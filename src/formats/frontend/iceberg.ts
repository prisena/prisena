import type { AvroFileRoute, IcebergTableRoute, OrcFileRoute, ParquetFileRoute } from "../../types";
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
  type IcebergFunctionId,
} from "./types";

export const ICEBERG_FUNCTION_IDS = Object.freeze([
  "iceberg.recognize",
  "iceberg.open",
  "iceberg.snapshot",
  "iceberg.schema",
  "iceberg.partition-specs",
  "iceberg.sort-orders",
  "iceberg.manifests",
  "iceberg.files",
  "iceberg.retained-values",
  "iceberg.quick-look",
  "iceberg.query",
  "iceberg.generate",
  "iceberg.child.parquet.structure",
  "iceberg.child.parquet.preview",
  "iceberg.child.parquet.page-introspect",
  "iceberg.child.orc.structure",
  "iceberg.child.orc.preview",
  "iceberg.child.orc.stream-introspect",
  "iceberg.child.avro.structure",
  "iceberg.child.avro.preview",
  "iceberg.child.avro.block-detail",
] satisfies readonly IcebergFunctionId[]);

type IcebergFileIdentityRoute = Extract<IcebergTableRoute, { page: "file-identity" }>;

function parquetChild(route: ParquetFileRoute): IcebergFunctionId {
  return route.page === "page-stored-payload"
    ? "iceberg.child.parquet.page-introspect"
    : "iceberg.child.parquet.structure";
}

function orcChild(route: OrcFileRoute): IcebergFunctionId {
  return route.page === "stream-entries" || route.page === "stream-stored-payload"
    ? "iceberg.child.orc.stream-introspect"
    : "iceberg.child.orc.structure";
}

function avroChild(route: AvroFileRoute): IcebergFunctionId {
  return route.page === "block-stored-payload"
    ? "iceberg.child.avro.block-detail"
    : "iceberg.child.avro.structure";
}

/** A member file addresses one physical child at a time. */
function fileIdentityFunction(route: IcebergFileIdentityRoute): IcebergFunctionId {
  if (route.within !== null && route.physical !== null) {
    throw new FormatFrontendError(
      "conflictingChildRoute",
      "An Iceberg file-identity Route cannot address Parquet and ORC/Avro children together",
    );
  }
  if (route.within !== null) return parquetChild(route.within);
  if (route.physical?.kind === "orcFile") return orcChild(route.physical.page);
  if (route.physical?.kind === "avroFile") return avroChild(route.physical.page);
  return "iceberg.files";
}

/** The one Function that owns each Iceberg Route. */
export function icebergRouteFunction(route: IcebergTableRoute): IcebergFunctionId {
  switch (route.page) {
    case "overview": return "iceberg.open";
    case "bound-snapshot": return "iceberg.snapshot";
    case "schema": return "iceberg.schema";
    case "partition-specs": return "iceberg.partition-specs";
    case "sort-orders": return "iceberg.sort-orders";
    case "manifest-occurrences":
    case "manifest-artifacts":
    case "manifest-occurrence":
    case "manifest":
    case "manifest-entry": return "iceberg.manifests";
    case "file-identities": return "iceberg.files";
    case "file-identity": return fileIdentityFunction(route);
    case "retained-value": return "iceberg.retained-values";
  }
}

export function projectIcebergQuickLook(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (route.page === "file-identity" && route.physical !== null) {
    return notApplicableFormatNativeAction("icebergTable", "quickLook");
  }
  return projectFormatNativeAction(capabilities, "icebergTable", "quickLook", "iceberg.quick-look");
}

/** Explicit Parquet Page Introspect owned by an Iceberg member-file route. */
export function projectIcebergParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "file-identity" || route.within?.page !== "page") {
    return notApplicableFormatNativeAction("icebergTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "icebergTable",
    "pageIntrospect",
    "iceberg.child.parquet.page-introspect",
  );
}

export const icebergFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "icebergTable",
    formatId: "iceberg",
    functionIds: ICEBERG_FUNCTION_IDS,
    queryFunctionId: "iceberg.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "icebergTable",
      projectedFunction(capabilities, icebergRouteFunction(route.page)),
    );
  },
});
