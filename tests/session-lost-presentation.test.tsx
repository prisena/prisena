import { describe, expect, test } from "bun:test";
import {
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
} from "../src/formats/frontend";
import { mockOverview } from "./documentFixtures";
import type {
  InspectionSessionBinding,
  SessionPresentationState,
} from "../src/types";
import { buttonsNamed, elements } from "./markupQueries";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { installWindowStub, paneOf, renderWorkbench } from "./workbenchFixtures";

// The theme reads the system appearance while the Shell renders on the server.
installWindowStub();

const PARQUET_FUNCTIONS = [
  "parquet.recognize",
  "parquet.open",
  "parquet.schema",
  "parquet.row-groups",
  "parquet.column-chunks",
  "parquet.pages",
  "parquet.quick-look",
  "parquet.preview",
  "parquet.page-introspect",
  "parquet.query",
  "parquet.generate",
];

function session(presentation: SessionPresentationState): InspectionSessionBinding {
  return sessionBinding({
    tab: fileTabBinding(mockOverview, {
      sessionId: "session-1",
      presentation,
      resourceReport: presentation.state === "lost" ? "lastReported" : "notReported",
    }),
  });
}

function render(current: InspectionSessionBinding, capabilities: FormatCapabilities): string {
  return renderWorkbench([paneOf(current)], undefined, { formats: capabilities });
}

/** The inert wrapper around delivered evidence: an `aria-disabled` element holding the Overview. */
const inertEvidence = (markup: string) => elements(markup, (tag) => tag.includes('aria-disabled="true"'))
  .filter((element) => element.includes(mockOverview.sourceName));

const LOST: SessionPresentationState = {
  state: "lost",
  entryReference: "worker-entry-test",
  epochReference: "worker-entry-test:1",
  directoryRevision: "4",
};

describe("lost Session presentation", () => {
  test("keeps last delivered evidence visible and inert with a Reopen that waits on the Worker", () => {
    const failed = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "failed" });
    const markup = render(session(LOST), failed);
    expect(markup).toContain("Worker connection lost");
    expect(markup).toContain('data-entry-reference="worker-entry-test"');
    expect(markup).toContain('data-epoch-reference="worker-entry-test:1"');
    expect(inertEvidence(markup)).toHaveLength(1);
    expect(markup).toContain("Last reported");
    expect(markup).toContain('data-reopen="blocked"');
    expect(markup).toContain("Retry the Worker from Worker status before reopening.");
    expect(markup).toContain("Show Worker status");
    // The Overview evidence below the banner is still rendered.
    expect(markup).toContain(mockOverview.sourceName);

    const starting = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "starting" });
    const waiting = render(session(LOST), starting);
    expect(waiting).toContain('data-reopen="waits"');
    expect(waiting).toContain("waits for the Worker to start");

    const ready = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS });
    const reopenable = render(session(LOST), ready);
    expect(reopenable).toContain('data-reopen="ready"');
    expect(buttonsNamed(reopenable, "Reopen")[0]).not.toContain("aria-disabled");
  });

  test("a live Session draws no banner and no inert wrapper", () => {
    const ready = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS });
    const markup = render(session({ state: "live" }), ready);
    expect(markup).not.toContain("Worker connection lost");
    expect(inertEvidence(markup)).toEqual([]);
    expect(markup).toContain(mockOverview.sourceName);
  });

  test("an unavailable route explains its Callability and links Worker status instead of dispatching", () => {
    const failed = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "failed" });
    const markup = render(session({ state: "live" }), failed);
    expect(markup).toContain('data-format-function-id="parquet.open"');
    expect(markup).toContain('data-callability="workerFailed"');
    expect(markup).toContain("Open Worker status for the explanation and retry");
    const lazy = createReducedFormatFrontendsForTest({ declared: PARQUET_FUNCTIONS, workerStatus: "notStarted" });
    expect(render(session({ state: "live" }), lazy)).not.toContain("data-callability=");
  });
});
