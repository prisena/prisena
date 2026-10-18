import type { RunProfileDisclosure } from "../../../types";

/**
 * How a Run page presents its Profile while the page is shown (#655): the
 * Operators tree's order and search, the inspector's chosen metric, order
 * and reading, and the table's search, toggles, facets, chosen metric, order
 * and reading. Kept by the page, so a view chosen away and back finds them as
 * the reader left them; presentation only, it owns no evidence. Facets name
 * the Profile model's own numbering of instances, names, partitions and
 * labels, which is fixed for one Run's evidence.
 *
 * The two two-state toggles are not here: they are the Run Tab's own state
 * (`RunProfileDisclosure`, #655 D1), so they follow the Tab.
 */
export interface ProfilePageState {
  readonly layout: "plan" | "time";
  readonly operatorQuery: string;
  /** The metric the inspector's "All" lists alone, by metric id; `null` for every metric. */
  readonly inspectorMetric: number | null;
  readonly inspectorByValue: boolean;
  readonly inspectorReading: ProfilePageReading;
  readonly tableQuery: string;
  readonly flags: ReadonlySet<"notRecorded" | "repeated" | "native">;
  readonly operators: ReadonlySet<number>;
  readonly names: ReadonlySet<number>;
  readonly partitions: ReadonlySet<number>;
  readonly labels: ReadonlySet<number>;
  /** The metric the table lists alone, chosen from its row (#655 D1). */
  readonly tableMetric: number | null;
  readonly sort: { readonly key: "plan" | "value" | "metric" | "partition"; readonly descending: boolean };
  readonly tableReading: ProfilePageReading;
}

export type ProfilePageReading =
  | { readonly kind: "observation"; readonly position: number }
  | { readonly kind: "metric"; readonly metric: number }
  | null;

const NONE: ReadonlySet<never> = new Set<never>();

export const INITIAL_PROFILE_PAGE: ProfilePageState = Object.freeze({
  layout: "plan",
  operatorQuery: "",
  inspectorMetric: null,
  inspectorByValue: false,
  inspectorReading: null,
  tableQuery: "",
  flags: NONE,
  operators: NONE,
  names: NONE,
  partitions: NONE,
  labels: NONE,
  tableMetric: null,
  sort: Object.freeze({ key: "plan", descending: false }),
  tableReading: null,
});

/** Both lists folded: the rest state of a Run Tab's Profile (#655 D1). */
export const FOLDED_PROFILE: RunProfileDisclosure = Object.freeze({ inspector: "metrics", table: "metrics" });
