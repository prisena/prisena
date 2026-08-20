import type { ReactNode } from "react";
import type { Formatters } from "../../format";
import type { VirtualColumn, VirtualColumnTone } from "./VirtualTable";

/**
 * A column whose whole body is one measured reading of the row.
 *
 * Written out by hand, such a column names its field three times — once to
 * sort by, once to render, once in the key — and nothing keeps the first two
 * in step. A column that sorts by `compressedBytes` while printing
 * `uncompressedBytes` still type-checks, still renders, and is only visible to
 * someone who clicks the header and reads the order. One `value` accessor
 * removes that class of drift outright.
 *
 * End alignment is not a caller's choice here either: a measured quantity is
 * read by its last digit, so the column grammar owns it.
 */
export interface MeasuredColumnSpec<T> {
  key: string;
  label: ReactNode;
  width: VirtualColumn<T>["width"];
  minWidth?: number;
  maxWidth?: number;
  grow?: number;
  tone?: VirtualColumnTone;
  /** Only needed when `label` carries markup rather than plain text. */
  accessibilityLabel?: string;
  /** `undefined` means the source did not retain this measurement. */
  value(item: T): number | undefined;
  /**
   * What stands in for a measurement the source never retained. The default
   * em dash says "not present" without implying zero.
   */
  absent?: ReactNode;
}

/**
 * Binds the measured-column grammar to a locale's formatters.
 *
 * Callers hold `formats` from `useI18n()` already, so passing it once here
 * keeps the factories plain functions — no hook, no rules-of-hooks constraint
 * on where a column list may be built.
 */
export function evidenceColumns(formats: Formatters) {
  return {
    /** A count: rows, values, ordinals. */
    number<T>(spec: MeasuredColumnSpec<T>): VirtualColumn<T> {
      return measuredColumn(spec, formats.number);
    },
    /** A size or an offset, rendered in binary units. */
    bytes<T>(spec: MeasuredColumnSpec<T>): VirtualColumn<T> {
      return measuredColumn(spec, formats.bytes);
    },
  };
}

function measuredColumn<T>(
  spec: MeasuredColumnSpec<T>,
  format: (value: number) => string,
): VirtualColumn<T> {
  const { value, absent = "—", ...rest } = spec;
  return {
    ...rest,
    align: "end",
    sortValue: value,
    render(item: T) {
      const measurement = value(item);
      return measurement === undefined ? absent : format(measurement);
    },
  };
}
