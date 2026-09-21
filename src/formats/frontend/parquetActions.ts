import type { ParquetFileRoute } from "../../types";
import { parquetQuickLookSubject } from "../../components/parquet/quickLookParquet";
import {
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "./types";

/** Explicit Page Introspect for a standalone Parquet Session. */
export function projectParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: ParquetFileRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "page") {
    return notApplicableFormatNativeAction("parquetFile", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "pageIntrospect",
    "parquet.page-introspect",
  );
}

/** Every standalone Parquet structural Route retains a bounded Preview scope. */
export function projectParquetPreview(
  capabilities: FormatCapabilities,
  _route: ParquetFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "preview",
    "parquet.preview",
  );
}

/** Use the existing format-native subject mapper as the applicability owner. */
export function projectParquetQuickLook(
  capabilities: FormatCapabilities,
  route: ParquetFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (parquetQuickLookSubject(route) === null) {
    return notApplicableFormatNativeAction("parquetFile", "quickLook");
  }
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "quickLook",
    "parquet.quick-look",
  );
}
