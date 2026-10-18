import { expect, test } from "bun:test";
import { PlanPane } from "../src/components/plan/PlanPane";
import { englishMarkup } from "./markupQueries";
import { mockQueryRun } from "./tabularFixtures";
import { stylesheet } from "./stylesheet";

test("fill Plans keep a usable surface and a keyboard scroll route past expanded warnings", () => {
  const markup = englishMarkup(<PlanPane runId={mockQueryRun.runId} evidence={mockQueryRun.evidence} height="fill" />);
  expect(markup).toMatch(/class="plan-pane__artifact" role="tabpanel"[^>]*tabindex="0"/);
  expect(stylesheet).toMatch(/\.plan-pane\.is-fill \.plan-pane__artifact\s*\{[^}]*overflow:\s*auto/);
  expect(stylesheet).toMatch(/\.plan-pane\.is-fill \.plan-pane__surface\s*\{[^}]*min-height:\s*240px;[^}]*flex:\s*1 0 240px/);
});

test("capture warnings keep their bounded, labeled keyboard scroll region", () => {
  const evidence = { ...mockQueryRun.evidence, plan: { ...mockQueryRun.evidence.plan, warnings: ["native warning"] } };
  const markup = englishMarkup(<PlanPane runId={mockQueryRun.runId} evidence={evidence} height="fill" />);
  expect(markup).toMatch(/class="plan-pane__warnings" role="region" aria-label="[^"]+ capture warnings" tabindex="0"/);
  expect(stylesheet).toMatch(/\.plan-pane__warnings\s*\{[^}]*max-height:\s*128px;[^}]*overflow:\s*auto/);
});
