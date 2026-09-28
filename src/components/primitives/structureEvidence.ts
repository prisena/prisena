import type { ReactNode } from "react";
import type { WorkbenchIconName } from "./WorkbenchIcon";
import type { OverviewDetailTone } from "./OverviewDetailCard";

/**
 * Typed structure evidence.
 *
 * The definition rows this replaced took `Array<[string, ReactNode]>`, so a
 * row's value arrived already rendered and presentation could never ask what it
 * was. A record count, a commit identifier, and a share of a declared total all
 * landed in the same right-aligned cell with the same weight. This module
 * carries the value instead of its rendering, so a presentation can mark a
 * magnitude and leave every other reading alone.
 */
export type EvidenceValue =
  /**
   * `of` names the whole this reading is part of, and only the caller knows it:
   * a Row Group's row count belongs to the file's row count, but a Parquet
   * format version belongs to nothing. Omitting it is how a caller says "this
   * number is not a share", which is the common case.
   */
  | { kind: "count"; value: number; of?: number }
  | { kind: "bytes"; value: number; of?: number }
  /** A share by definition, so it needs no `of` to be a magnitude. */
  | { kind: "coverage"; value: number }
  | { kind: "text"; value: string }
  /** Evidence shown exactly as the source wrote it. */
  | { kind: "code"; value: string }
  | { kind: "chips"; values: readonly string[] }
  /**
   * A state whose meaning carries a judgement — readable versus refused, clean
   * versus degraded. Distinct from `chips`, which names a thing without saying
   * whether it is good news.
   */
  | { kind: "status"; label: string; tone: "positive" | "warning" }
  /**
   * A value whose presentation belongs to its own domain — a codec tag, a
   * storage type, a compression band, an availability state. The ledger has no
   * business knowing Parquet semantics, and reimplementing those widgets here
   * would fork their meaning from the CSS that defines it.
   *
   * This is deliberately not a bare `ReactNode` slot: `label` forces the caller
   * to state the reading in words, so tests, accessible names, and any future
   * non-visual rendering still have something to read. A `rendered` value never
   * carries a magnitude, because the ledger cannot inspect what it holds.
   */
  | { kind: "rendered"; label: string; content: ReactNode }
  /** The source did not report this. `label` is caller-supplied UI copy. */
  | { kind: "missing"; label: string };

/**
 * What a reader reaches for first, and what they only reach for when something
 * looks wrong. `support` is the default and needs no declaration.
 */
export type EvidenceRank = "lead" | "support" | "trace";

export interface EvidenceRow {
  term: string;
  value: EvidenceValue;
  rank?: EvidenceRank;
  /** A mark drawn beside the term; the term stays its accessible name. */
  icon?: WorkbenchIconName;
  /** A short description of the term, offered as its tooltip. */
  description?: string;
}

export interface EvidenceGroup {
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
  subtitle: string;
  rows: readonly EvidenceRow[];
}

export interface EvidenceMagnitude {
  /** Clamped to 0–1 so a malformed pair cannot draw outside its cell. */
  fraction: number;
  /**
   * The row that *is* the whole. Its mark carries no reading — it only shows
   * the scale the parts are measured against — so a presentation draws it as a
   * faint reference rather than a solid mark.
   */
  isBasis: boolean;
}

/**
 * A magnitude exists only when the caller declared what the whole is. Without
 * that, a mark would encode an invented ceiling rather than the evidence.
 */
export function evidenceMagnitude(value: EvidenceValue): EvidenceMagnitude | null {
  // Coverage states its own scale. 100% coverage is a reading — "fully
  // covered" — not a declaration that this row is the yardstick, so it stays
  // solid rather than dropping to a reference.
  if (value.kind === "coverage") {
    if (!Number.isFinite(value.value)) return null;
    return { fraction: Math.min(1, Math.max(0, value.value)), isBasis: false };
  }
  if (value.kind !== "count" && value.kind !== "bytes") return null;
  const whole = value.of;
  if (whole === undefined || !Number.isFinite(whole) || whole <= 0) return null;
  if (!Number.isFinite(value.value)) return null;

  return {
    fraction: Math.min(1, Math.max(0, value.value / whole)),
    isBasis: value.value === whole,
  };
}
