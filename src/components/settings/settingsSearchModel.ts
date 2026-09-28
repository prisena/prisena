import type { ApplicationSettingsView, SettingsDomain } from "../../applicationSettings";
import type { SettingDescriptor } from "./settingsCatalog";

/**
 * The pure search, filter and validation model behind the settings surface.
 * Keeping it free of React lets the closed matching and rejection rules be
 * asserted directly, the way the native ranges are.
 */

export type CategoryFilter = "all" | SettingsDomain;

export interface SettingsQuery {
  text: string;
  modifiedOnly: boolean;
  category: CategoryFilter;
}

export interface SettingsFilterResult {
  /** Rows the query admits, before the advanced guard hides any. */
  matched: ReadonlyArray<SettingDescriptor>;
  /** Rows a closed guard is withholding, reported rather than swallowed. */
  hiddenByGuard: number;
  /** Rows the surface renders. */
  visible: ReadonlyArray<SettingDescriptor>;
  /** True when any filter is narrowing the list. */
  searching: boolean;
}

/** Word matching over the identifier, label and description, all terms required. */
export function matchesSearchText(
  haystack: string,
  text: string,
): boolean {
  const terms = text.toLowerCase().split(/\s+/).filter((term) => term.length > 0);
  if (terms.length === 0) return true;
  const target = haystack.toLowerCase();
  return terms.every((term) => target.includes(term));
}

export function filterSettings(
  catalog: ReadonlyArray<SettingDescriptor>,
  view: ApplicationSettingsView,
  query: SettingsQuery,
  guardedDomains: ReadonlySet<SettingsDomain>,
  revealedDomains: ReadonlySet<SettingsDomain>,
  searchText: (descriptor: SettingDescriptor) => string,
): SettingsFilterResult {
  const searching = query.text.trim().length > 0 || query.modifiedOnly;
  const matched = catalog.filter((descriptor) => {
    if (descriptor.present !== undefined && !descriptor.present(view)) return false;
    if (query.category !== "all" && descriptor.domain !== query.category) {
      return false;
    }
    if (query.modifiedOnly && !descriptor.read(view).modified) return false;
    return matchesSearchText(searchText(descriptor), query.text);
  });
  const visible = matched.filter(
    (descriptor) =>
      !guardedDomains.has(descriptor.domain) ||
      revealedDomains.has(descriptor.domain),
  );
  return {
    matched,
    hiddenByGuard: matched.length - visible.length,
    visible,
    searching,
  };
}

export type NumberFieldError =
  | { kind: "wholeNumber" }
  | { kind: "atLeast"; min: number }
  | { kind: "between"; min: number; max: number };

export type NumberFieldParse =
  | { ok: true; value: number | null }
  | { ok: false; error: NumberFieldError };

/**
 * Parses one typed number field. Mirrors the native stance exactly: an
 * out-of-range value is rejected, never clamped into range.
 */
export function parseNumberField(
  draft: string,
  bounds: { min: number; max: number | null; allowEmpty: boolean },
): NumberFieldParse {
  const trimmed = draft.trim();
  if (trimmed.length === 0) {
    return bounds.allowEmpty
      ? { ok: true, value: null }
      : { ok: false, error: { kind: "wholeNumber" } };
  }
  if (!/^-?\d+$/.test(trimmed)) {
    return { ok: false, error: { kind: "wholeNumber" } };
  }
  const parsed = Number(trimmed);
  if (!Number.isSafeInteger(parsed)) {
    return { ok: false, error: { kind: "wholeNumber" } };
  }
  if (bounds.max === null) {
    return parsed < bounds.min
      ? { ok: false, error: { kind: "atLeast", min: bounds.min } }
      : { ok: true, value: parsed };
  }
  if (parsed < bounds.min || parsed > bounds.max) {
    return {
      ok: false,
      error: { kind: "between", min: bounds.min, max: bounds.max },
    };
  }
  return { ok: true, value: parsed };
}
