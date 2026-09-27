import { interpolate, type Locale } from "../index";

// This typed catalog is imported only by the non-shipping auditor contribution.
// It is not added to the default application's common message bundle.
const en = {
  fileLabel: "Parquet auditor",
  sourceTitle: "Verified Parquet source",
  sourceRoute: "Verified source",
  verification: "Open verification",
  shape: "{rows} rows · {columns} columns",
  schemaFields: "Top-level schema fields: {captured} of {total}",
  schemaLabel: "Auditor schema",
  previewFromOverview: "Open Overview to preview data",
  opening: "Verifying source · {message}",
  generating: "Generating auditor Parquet…",
  previewLoading: "Reading auditor Preview…",
  previewUnavailable: "Preview unavailable",
  previewRows: "Auditor Preview rows",
} as const;

type Key = keyof typeof en;
const catalogs = { en } satisfies Record<Locale, Record<Key, string>>;

export function auditorText(key: Key, params?: Record<string, string | number>, locale: Locale = "en"): string {
  return interpolate(catalogs[locale][key], params);
}
