import type { MessageKey } from "../../i18n";
import { runOrdinalName } from "../../workbench/runDisplayName";
import { runTabsLeftOpen } from "../../workbench/runTabActions";

/**
 * "Kept open: Run 3, Run 5": the Run Tabs a batch action leaves open in its
 * scope (#657 D2), in scope order, or nothing when it leaves none. A Run Tab's
 * menu and the Runs menu both describe their batch actions with this one
 * sentence, from `runTabsLeftOpen`, as hover text and accessible description.
 */
export function runTabsKeptDescription(
  scope: readonly { readonly kind: string }[],
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): string | undefined {
  const kept = runTabsLeftOpen(scope);
  return kept.length > 0
    ? t("run.bulkCloseKept", { names: kept.map((tab) => runOrdinalName(tab.displayOrdinal, t)).join(", ") })
    : undefined;
}
