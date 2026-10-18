import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";
import { RunMetricsBudgetInEffect } from "../src/components/settings/RunMetricsBudgetInEffect";
import { editableCopy } from "../src/shared/editable";
import { mountReactDom } from "./reactDomFixture";

test("states the budget Runs use while the saved one leaves the staged pool short of its headroom (ADR-0183)", async () => {
  const saved = editableCopy(DEFAULT_SETTINGS_VIEW);
  saved.workerJobs.stagedEvidenceMib = { value: 64, modified: true, default: 256 };
  saved.workerJobs.runMetricsMibInEffect = 48;
  const dom = await mountReactDom(
    <I18nProvider><RunMetricsBudgetInEffect workerJobs={saved.workerJobs} /></I18nProvider>,
  );
  try {
    const note = dom.container.querySelector("[data-run-metrics-in-effect]");
    expect(note?.getAttribute("role")).toBe("status");
    expect(note?.textContent).toBe(
      "Runs use 48 MiB: a budget of 64 MiB does not leave Staged evidence (64 MiB) the 16 MiB one Run's plan phases need beside it. Lower this budget to 48 MiB or raise Staged evidence to 80 MiB.",
    );
    // The saved budget in effect needs no statement.
    await dom.update(
      <I18nProvider><RunMetricsBudgetInEffect workerJobs={DEFAULT_SETTINGS_VIEW.workerJobs} /></I18nProvider>,
    );
    expect(dom.container.querySelector("[data-run-metrics-in-effect]")).toBeNull();
  } finally {
    await dom.dispose();
  }
});
