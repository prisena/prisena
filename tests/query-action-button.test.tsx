import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryEditor } from "../src/components/InspectorViews";
import { QueryActionButton } from "../src/components/primitives/QueryActionButton";
import { I18nProvider } from "../src/i18n";

describe("QueryActionButton", () => {
  test("shares one control interface without merging Run and preview semantics", () => {
    const preview = renderAction({
      label: "Query current data",
      busyLabel: "Querying…",
      controlsId: "workbench-tool-view-queryResults",
    });
    const run = renderAction({
      label: "Run & Observe",
      busyLabel: "Running…",
    });

    for (const markup of [preview, run]) {
      expect(markup).toContain('class="query-action-button"');
      expect(markup).toContain('aria-busy="false"');
      expect(markup).toContain("<svg");
      expect(markup).not.toContain("spinner");
      expect(markup).not.toContain("disabled");
    }
    expect(preview).toContain("Query current data");
    expect(preview).toContain(
      'aria-controls="workbench-tool-view-queryResults"',
    );
    expect(run).toContain("Run &amp; Observe");
    expect(run).not.toContain("aria-controls");
  });

  test("owns the shared busy state and disables repeat activation", () => {
    const markup = renderToStaticMarkup(
      <QueryActionButton
        label="Query current data"
        busyLabel="Querying…"
        busy
        onAction={() => {}}
      />,
    );

    expect(markup).toContain('class="query-action-button"');
    expect(markup).toContain('aria-busy="true"');
    expect(markup).toContain("disabled");
    expect(markup).toContain('class="spinner"');
    expect(markup).toContain("Querying…");
    expect(markup).not.toContain("Query current data");
  });

  test("does not call a globally blocked editor Running", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <QueryEditor
          sessionId="session-query"
          query={null}
          sql="SELECT * FROM data"
          running={false}
          disabled
          sourceName="events.parquet"
          completionFields={[]}
          onSqlChange={() => {}}
          onRun={async () => {}}
        />
      </I18nProvider>,
    );
    const action = markup.match(
      /<button[^>]*class="query-action-button"[\s\S]*?<\/button>/,
    )?.[0] ?? "";

    expect(action).toContain("disabled");
    expect(action).toContain("Run &amp; Observe");
    expect(action).not.toContain("Running…");
    expect(markup).not.toContain('class="run-button"');
  });
});

function renderAction({
  label,
  busyLabel,
  controlsId,
}: {
  label: string;
  busyLabel: string;
  controlsId?: string;
}) {
  return renderToStaticMarkup(
    <QueryActionButton
      label={label}
      busyLabel={busyLabel}
      busy={false}
      controlsId={controlsId}
      onAction={() => {}}
    />,
  );
}
