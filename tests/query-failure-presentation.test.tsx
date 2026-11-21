import type { WorkbenchFailure } from "../src/types";
import { beforeAll, expect, spyOn, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryEditor } from "../src/components/query/QueryViews";
import { I18nProvider } from "../src/i18n";
import { FormatJobFailure } from "../src/api/formatOperation";
import { operationFailureFromError } from "../src/api/operationFailure";
import { inspectorApi } from "../src/api";
import { executeSessionQuery } from "../src/workbench/queryExecution";
import { createInspectorWorkspaceState } from "../src/workbench/workspaceReducer";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";
import { completeFormatFrontends } from "./workspaceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { mockOverview } from "./documentFixtures";
import { sessionBinding, sessionQuery } from "./sessionFixtures";
import { completeRun, failRun, submitRun } from "./runFixtures";
import { installWindowStub, paneOf, renderWorkbench } from "./workbenchFixtures";
import { elements, textOf } from "./markupQueries";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";

beforeAll(preloadDeferredPresentations);
const failure: WorkbenchFailure = {
  message: "The Worker Job failed: queryPlanningFailed (sql)",
  code: "queryPlanningFailed",
  subject: "sql",
  detailOmitted: false,
};
const render = (value: WorkbenchFailure = failure) => renderToStaticMarkup(
  <I18nProvider>
    <QueryEditor
      sessionId="source" query={sessionQuery({ refusal: value })} sql="SELECT * FROM missing"
      completion={{ fields: [], tables: [{ name: "retained_meta", columns: [] }] }}
      onSqlChange={() => {}} onRun={async () => {}}
    />
  </I18nProvider>,
);

test("planning failure leads with actionable copy and the retained Session tables", () => {
  const markup = render();
  expect(markup).toContain("This SQL could not be planned.");
  expect(markup).toContain("Check table and column names.");
  expect(markup).toContain("Tables in this Session:</span><code>data</code><code>retained_meta</code>");
  expect(markup).toContain("<code>queryPlanningFailed</code>");
  expect(markup).toContain("<code>sql</code>");
  expect(markup).not.toContain("The Worker Job failed:");
});

test("classified planning failures show the matching guidance", () => {
  const unknown = render({
    ...failure,
    diagnostic: { stage: "planning", planningCategory: "unknownTable", message: "Unknown table missing.", truncated: false },
  });
  expect(unknown).toContain("This SQL refers to an unknown table.");
  expect(unknown).toContain("Tables in this Session:");
  expect(unknown).toContain("Unknown table missing.");

  const readOnly = render({
    ...failure,
    diagnostic: { stage: "planning", planningCategory: "readOnlyRequired", message: "Only read-only queries are supported.", truncated: false },
  });
  expect(readOnly).toContain("Prisena accepts only read-only queries.");
  expect(readOnly).not.toContain("Check table and column names.");
  expect(readOnly).not.toContain("Tables in this Session:");
});

test("unclassified developer detail retains its label and escaped evidence", () => {
  const markup = render({
    ...failure,
    code: "queryExecutionFailed",
    subject: "datafusion",
    developerDetail: { message: "Invalid expression\\nmissing group", truncated: false, unclassified: true },
  });
  expect(markup).toContain("Unclassified developer detail");
  expect(markup).toContain("Invalid expression\\nmissing group");
});

test("a Query failure has one primary alert and no shell/Properties duplicate", () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  installWindowStub();
  try {
    const markup = renderWorkbench([
      paneOf(sessionBinding({ route: { root: "query" }, query: { refusal: failure } })),
    ]);
    // The shell retains an empty Open failure alert region for live announcements.
    const nonemptyAlerts = elements(markup, (tag) => tag.includes('role="alert"'))
      .filter((element) => textOf(element).trim());
    expect(nonemptyAlerts).toHaveLength(1);
    // The narrow presentation repeats the full reason in its hover title;
    // there is still one visible copy, owned by the one primary alert.
    expect(textOf(markup).match(/This SQL could not be planned\./g)).toHaveLength(1);
    expect(markup).not.toContain("evidence-warnings is-standalone");
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("the execution seam preserves structured Job failure fields through the reducer", async () => {
  const ref = { current: createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }, undefined, [], "2026-10-22T00:00:00.000Z") };
  const dispatch = (action: Parameters<typeof reduceWorkspaceAction>[1]) => {
    const next = reduceWorkspaceAction(ref.current, action);
    ref.current = next.state;
    return next.accepted;
  };
  const diagnostic = { stage: "planning" as const, message: "Column X\n<original engine leaf>", truncated: true };
  const spy = spyOn(inspectorApi, "runQuery").mockRejectedValueOnce(
    new FormatJobFailure("job", "failed", "queryPlanningFailed", "sql", diagnostic),
  );
  try {
    expect(await executeSessionQuery(
      ref, dispatch, "source", "source", "SELECT * FROM missing", completeFormatFrontends,
    )).toBe("failed");
    expect(ref.current.sessions.source.refusal).toMatchObject({
      code: "queryPlanningFailed", subject: "sql", diagnostic, detailOmitted: false,
    });
    expect(ref.current.sessions.source.error).toBeNull();
  } finally {
    spy.mockRestore();
  }
});

for (const truncated of [false, true]) {
  test(`retained diagnostic remains verbatim, truncated=${truncated}`, () => {
    const diagnostic = { stage: "planning" as const, message: "original leaf\n<SQL remains raw>", truncated };
    const markup = render({ ...failure, diagnostic });
    expect(markup).toContain("original leaf\n&lt;SQL remains raw&gt;");
    expect(markup.includes("[Diagnostic truncated]")).toBe(truncated);
    expect(markup).not.toContain("Diagnostic detail omitted");
  });
}

test("omitted detail stays explicit without inventing a diagnostic", () => {
  const markup = render({ ...failure, detailOmitted: true });
  expect(markup).toContain("[Diagnostic detail omitted to fit the response limit]");
  expect(markup).not.toContain("<pre>");
});

test("unknown codes keep today's sentence and raw code/subject", () => {
  const markup = render({
    ...failure,
    code: "futureQueryCode",
    subject: "rawSubject",
    message: "The Worker Job failed: futureQueryCode (rawSubject)",
  });
  expect(markup).toContain("The Worker Job failed: futureQueryCode (rawSubject)");
  expect(markup).toContain("<code>futureQueryCode</code>");
  expect(markup).toContain("<code>rawSubject</code>");
  expect(markup).not.toContain("This SQL could not be planned.");
});

test("the next submission clears a refusal and keeps the earlier Run", () => {
  let state = createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }, undefined, [], "2026-10-22T00:00:00.000Z");
  state = completeRun(state, "source", { ...mockQueryRun, runId: "old" }, { attemptId: "attempt-old" });
  const older = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = failRun(submitRun(state, "source", { attemptId: "attempt-refused" }), "source", failure, { attemptId: "attempt-refused" });
  expect(state.sessions.source.refusal).toBe(failure);
  expect(state.nextRunOrdinal).toBe(2);
  state = completeRun(state, "source", { ...mockQueryRun, runId: "new" }, { attemptId: "attempt-new" });
  expect(state.sessions.source.refusal).toBeNull();
  expect(state.sessions.source.error).toBeNull();
  expect(state.tabs[older.id]).toBe(older);
  expect(state.sessions.source.runs.at(-1)?.displayOrdinal).toBe(2);
});

test("Worker loss keeps native code, subject and Origin in Failure details", () => {
  const origin = "crates/prisena-core/src/host.rs:120:9";
  const job = new FormatJobFailure("job", "failed", "workerEpochFailed", "worker-epoch", undefined, false, false, { origin });
  const host = JSON.stringify({
    code: "workerEpochFailed",
    subject: "worker-epoch",
    operationFailure: { code: "workerEpochFailed", subject: "worker-epoch", origin, detailOmitted: false },
  });

  for (const error of [job, host]) {
    const converted = operationFailureFromError(error);
    expect(converted).toMatchObject({
      code: "workerLost",
      originalCode: "workerEpochFailed",
      subject: "worker-epoch",
      origin,
    });
    const markup = render(converted);
    expect(markup).toContain("<code>workerEpochFailed</code>");
    expect(markup).toContain("<code>worker-epoch</code>");
    expect(markup).toContain("<code>" + origin + "</code>");
    expect(markup).not.toContain("<code>workerLost</code>");
  }
});
