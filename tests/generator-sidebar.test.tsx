import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GeneratorSidebar } from "../src/components/generator/GeneratorSidebar";
import { ActivityBar } from "../src/components/workbench/ActivityBar";
import { I18nProvider } from "../src/i18n";
import { createGenerationDraft } from "../src/generator/generationModel";
import { createDefaultGenerationFormatOptions } from "../src/generator/formatOptions";
import type { GeneratorController } from "../src/generator/useGenerator";
import type { GenerationSnapshot } from "../src/types";

function controller(snapshot: GenerationSnapshot | null = null): GeneratorController {
  return { draft: createGenerationDraft(), snapshot, busy: null, failure: null,
    active: snapshot !== null && ["preparing", "generating", "finalizing", "canceling"].includes(snapshot.phase),
    edit() {}, async pickDirectory() {}, async start() {}, async cancel() {}, async useOutput() {}, async retryStatus() {}, newBatch() {},
  };
}
function render(state: GeneratorController) {
  return renderToStaticMarkup(<I18nProvider><GeneratorSidebar controller={state} root={null} visible opening={false} browserPreview /></I18nProvider>);
}
const job = (phase: GenerationSnapshot["phase"]): GenerationSnapshot => ({
  jobId: "job", phase, scaleFactor: "0.01", tables: ["region"], formats: ["orc"], directoryName: "test",
  formatOptions: createDefaultGenerationFormatOptions(),
  destinationDisplayPath: "/Data/test", currentTable: "region", currentFormat: "orc", rowsWritten: 3,
  completedOutputs: phase === "completed" ? 1 : 0, totalOutputs: 1,
  outputs: phase === "completed" ? [{ outputId: "output", table: "region", format: "orc", rowCount: 5, bytes: 100, displayPath: "/Data/test/orc/region.orc", targetKind: "orcFile" }] : [],
  error: phase === "failed" ? { code: "writeFailed", message: "Native output failed." } : null,
});

describe("Generator Activity", () => {
  test("adds an accessible third Activity with one roving selected tab", () => {
    const markup = renderToStaticMarkup(<I18nProvider><ActivityBar activeActivity="generator" explorerVisible onSelectActivity={() => {}} onToggleExplorer={() => {}} onOpenSettings={() => {}} /></I18nProvider>);
    expect(markup).toContain('id="activity-generator" type="button" role="tab" aria-selected="true" tabindex="0"');
    expect(markup.match(/role="tab"/g)).toHaveLength(3);
    expect(markup.match(/aria-selected="true"/g)).toHaveLength(1);
  });
  test("defaults to the fixed TPC-H controls and asks for a local destination without changing the Workspace", () => {
    const markup = render(controller());
    expect(markup).toContain('value="0.01" selected=""');
    expect(markup.match(/type="radio"/g)).toHaveLength(8);
    expect(markup.match(/<input(?=[^>]*name="generator-format")(?=[^>]*checked="")[^>]*>/g)).toHaveLength(1);
    expect(markup.match(/type="checkbox"/g)).toHaveLength(10);
    expect(markup.match(/checked=""/g)).toHaveLength(11);
    expect(markup).toContain('id="generator-format-options"');
    expect(markup).toContain("Parquet generation settings");
    expect(markup).not.toContain("ORC generation settings");
    expect(markup).not.toContain("generator-sidebar__advanced");
    expect(markup).toContain("No local Workspace folder is open");
    expect(markup).toContain("Generate 8 outputs");
    expect(markup).toContain('type="submit" disabled=""');
    expect(markup).toContain("no files are written");
    expect(markup).not.toContain('role="dialog"');
  });
  test("puts running state in view with no actionable Generate and no results before publication", () => {
    const markup = render(controller(job("generating")));
    expect(markup).toContain("Generating");
    expect(markup).toContain("Current output rows");
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain("generator-sidebar__form");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain("Open region");
    expect(markup).not.toContain("role=\"progressbar\"");
  });
  test("keeps cancellation pending until native drain and places failures before editable configuration", () => {
    const canceling = render(controller(job("canceling")));
    expect(canceling).toContain("Waiting for writers to stop");
    expect(canceling).toContain('type="button" disabled="">Cancel generation');
    const failed = render(controller(job("failed")));
    expect(failed.indexOf("Native output failed.")).toBeLessThan(failed.indexOf("generator-sidebar__form"));
    expect(failed).not.toContain("Reveal in Finder");
    expect(failed).toContain("No output batch was published.");
  });
  test("offers one explicit Open per completed target and an overall directory reveal", () => {
    const markup = render(controller(job("completed")));
    expect(markup).toContain("Reveal in Finder");
    expect(markup).toContain('aria-label="Open region · ORC"');
    expect(markup).toContain("5 rows");
    expect(markup).toContain("New batch");
    expect(markup).not.toContain('type="submit"');
  });
});
