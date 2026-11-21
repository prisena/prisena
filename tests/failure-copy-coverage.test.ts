import { expect, test } from "bun:test";
import { failureHeadline } from "../src/components/workbench/FailureDetails";
import { DEFAULT_PRODUCT_FAILURE_CODES } from "../src/generated/failureCodes";
import { isMessageKey, messages, type MessageKey } from "../src/i18n";

function hasCopy(key: string): boolean {
  return isMessageKey(key) && messages[key].trim().length > 0;
}

test("the default product has localized copy for every generated failure code", () => {
  const missing = DEFAULT_PRODUCT_FAILURE_CODES.filter((code) =>
    !hasCopy("failure.shared." + code) && !hasCopy("failure.parquet." + code));
  expect(missing).toEqual([]);
});

test("product failures resolve through the same Workbench headline lookup", () => {
  const fallback = "Fallback from the validated failure";
  const t = (key: MessageKey) => messages[key];
  for (const code of DEFAULT_PRODUCT_FAILURE_CODES) {
    expect(failureHeadline({ code, message: fallback }, t, "parquet"), code).not.toBe(fallback);
  }
  expect(
    failureHeadline({ code: "paimonPreviewFileUnavailable", message: fallback }, t, "paimon"),
  ).toBe(fallback);
});
