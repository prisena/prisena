import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { QueryEditor } from "../src/components/query/QueryViews";
import type { QueryFailure, RunRecord, SessionQueryState } from "../src/types";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { sessionQuery } from "./sessionFixtures";

const run: RunRecord = {
  runId: "run-7", displayOrdinal: 7, state: "succeeded", tabId: "tab-7", durationMs: 25,
  closedSequence: null,
  input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
};

function editor(query: SessionQueryState, actions: {
  useSql?(runId: string): void;
  cancel?(): void;
  metrics?(choice: "collect" | "off"): void;
} = {}) {
  return <I18nProvider><QueryEditor sessionId="responsive-query" sql="SELECT 2" query={query}
    sourceName="a source name that must remain available.parquet"
    completion={{ fields: ["source_column"], tables: [{ name: "retained_metadata", columns: ["metadata_column"] }] }}
    onSqlChange={() => {}} onRun={async () => {}} onGoToRun={() => {}}
    onUseRunSql={actions.useSql} onCancel={actions.cancel} onRuntimeMetrics={actions.metrics}
  /></I18nProvider>;
}

test("compact labels keep the full metrics and changed-SQL names and the original SQL action", async () => {
  const used: string[] = [];
  const metrics: string[] = [];
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run] }), {
    useSql: (id) => used.push(id), metrics: (choice) => metrics.push(choice),
  }));
  try {
    const checkbox = dom.container.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(checkbox.getAttribute("aria-label")).toBe("Collect metrics");
    expect(dom.container.querySelector(".query-metrics-check__short")?.textContent).toBe("Metrics");
    await dom.click(checkbox);
    expect(metrics).toEqual(["off"]);

    const changed = buttonNamed(dom.container, "SQL changed since Run 7");
    expect(changed.title).toBe("SQL changed since Run 7");
    expect(buttonNamed(dom.container, "Runs (1)").getAttribute("aria-label")).toBe("Runs (1)");
    await dom.click(changed);
    const dialog = document.querySelector('[role="dialog"][aria-label="Run 7\'s SQL"]')!;
    expect(dialog.textContent).toContain("Run 7 ran this SQL");
    expect(dialog.querySelector("code")?.textContent).toBe("SELECT 1");
    await dom.click(buttonNamed(dialog, "Use this SQL"));
    expect(used).toEqual(["run-7"]);
  } finally { await dom.dispose(); }
});

test("binding help retains the full source and metadata tables when the explanatory row gives up its space", async () => {
  const dom = await mountReactDom(editor(sessionQuery()));
  try {
    const help = buttonNamed(dom.container, "Query table bindings");
    expect(help.getAttribute("aria-description")).toContain("a source name that must remain available.parquet");
    expect(help.getAttribute("aria-description")).toContain("retained_metadata");
    await dom.click(help);
    const dialog = document.querySelector('[role="dialog"][aria-label="Query table bindings"]')!;
    expect(dialog.querySelector('[role="note"]')?.getAttribute("aria-label")).toContain("retained_metadata");
    expect(dialog.textContent).toContain("a source name that must remain available.parquet");
    expect(dialog.querySelector('[data-query-tables="retained_metadata"]')?.textContent).toBe("retained_metadata");
  } finally { await dom.dispose(); }
});

test("a compact refusal exposes its full reason and diagnostic, then acceptance restores the Current Run", async () => {
  const refusal: QueryFailure = {
    code: "queryPlanningFailed", subject: "sql", detailOmitted: false,
    message: "The Worker Job failed: queryPlanningFailed (sql)",
    diagnostic: { stage: "planning", message: "original engine leaf\n<verbatim SQL detail>", truncated: true },
  };
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run], refusal })));
  try {
    expect(dom.container.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(dom.container.querySelector(".query-refusal")?.getAttribute("title")).toBe(
      "This SQL could not be planned.\noriginal engine leaf\n<verbatim SQL detail>",
    );
    await dom.click(buttonNamed(dom.container, "Failure details"));
    const dialog = document.querySelector('[role="dialog"][aria-label="Failure details"]')!;
    expect(dom.container.querySelector(".query-refusal__alert")?.getAttribute("aria-hidden")).toBe("true");
    expect(dialog.querySelector("pre")?.textContent).toBe("original engine leaf\n<verbatim SQL detail>");
    expect(dialog.textContent).toContain("[Diagnostic truncated]");
    expect(dialog.textContent).toContain("retained_metadata");

    await dom.update(editor(sessionQuery({ runs: [{ ...run, state: "queued" }] }), { cancel() {} }));
    expect(dom.container.querySelector(".query-refusal")).toBeNull();
    expect(dom.container.querySelector('[role="status"]')?.textContent).toContain("Queued");
    expect(document.querySelector('[role="dialog"][aria-label="Failure details"]')).toBeNull();
    expect(buttonNamed(dom.container, "Cancel query").title).toBe("Cancel this Run");
  } finally { await dom.dispose(); }
});
