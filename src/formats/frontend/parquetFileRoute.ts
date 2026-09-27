import type { FileRoute, ParquetFileRoute, TargetKind } from "../../types";

/** The target kind the Parquet plugins' manifests declare. */
export const PARQUET_TARGET_KIND = "parquetFile" satisfies TargetKind;

/** Wraps a Parquet page as a Parquet File Route. */
export function parquetRoute(page: ParquetFileRoute): FileRoute {
  return { kind: PARQUET_TARGET_KIND, page };
}
