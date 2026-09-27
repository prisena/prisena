import { quickLookKey } from "../../api/quickLookDecode";
import type {
  InspectionSessionBinding,
  QuickLookAccount,
  QuickLookSubject,
} from "../../types";
import { quickLookFilteredSubject } from "./quickLookModel";

/** The retained folded/all account that the current Route's page is drawing. */
export function drawnQuickLookAccount(
  session: InspectionSessionBinding,
  routeSubject: QuickLookSubject,
): QuickLookAccount | null {
  const accounts = session.data.quickLook;
  const subject = quickLookFilteredSubject(
    routeSubject,
    session.ui.quickLookRowFilter[
      quickLookKey({ subject: routeSubject, detail: "folded" })
    ],
  );
  const foldedKey = quickLookKey({ subject, detail: "folded" });
  const all = accounts[quickLookKey({ subject, detail: "all" })]?.data ?? null;
  if (
    session.ui.quickLookExpanded.includes(foldedKey)
    && all !== null
    && all.coverage.kind !== "notRetained"
  ) {
    return all;
  }
  return accounts[foldedKey]?.data ?? null;
}
