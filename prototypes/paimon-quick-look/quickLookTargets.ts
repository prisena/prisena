// PROTOTYPE / THROWAWAY. The catalog of everything the quick look draws, in
// two families — table formats and single-file formats — and the one lookup
// the view uses. Kept apart from the two generator modules so neither has to
// import the other.

import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import {
  lakeTable,
  type FileFormat,
  type LakeFormat,
  type LakeSize,
  type LakeTable,
  type TargetFamily,
  type TargetKind,
} from "./lakeModel";
import { fileTable } from "./fileModel";

export interface TargetEntry {
  key: TargetKind;
  family: TargetFamily;
  label: string;
  icon: WorkbenchIconName;
}

export const TARGETS: readonly TargetEntry[] = [
  { key: "paimon", family: "table", label: "Paimon", icon: "paimon" },
  { key: "iceberg", family: "table", label: "Iceberg", icon: "iceberg" },
  { key: "delta", family: "table", label: "Delta Lake", icon: "delta" },
  { key: "hudi", family: "table", label: "Hudi", icon: "hudi" },
  { key: "parquet", family: "file", label: "Parquet", icon: "parquet" },
  { key: "orc", family: "file", label: "ORC", icon: "orc" },
  { key: "avro", family: "file", label: "Avro", icon: "avro" },
  { key: "csv", family: "file", label: "CSV", icon: "csv" },
];

export const FAMILIES: ReadonlyArray<{ key: TargetFamily; label: string; note: string }> = [
  { key: "table", label: "Table formats", note: "a bound revision over many data files" },
  { key: "file", label: "File formats", note: "one file's own physical structure" },
];

const TABLE_KEYS = new Set<string>(["paimon", "iceberg", "delta", "hudi"]);

export function isTableFormat(kind: TargetKind): kind is LakeFormat {
  return TABLE_KEYS.has(kind);
}

export function targetsInFamily(family: TargetFamily): readonly TargetEntry[] {
  return TARGETS.filter((target) => target.family === family);
}

export function targetEntry(kind: TargetKind): TargetEntry {
  return TARGETS.find((target) => target.key === kind) ?? TARGETS[0];
}

export function quickLookTarget(kind: TargetKind, size: LakeSize): LakeTable {
  return isTableFormat(kind) ? lakeTable(kind, size) : fileTable(kind as FileFormat, size);
}
