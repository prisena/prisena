import { describe, expect, test } from "bun:test";
import {
  DataActionButton,
  type DataActionButtonProps,
} from "../src/components/primitives/DataActionButton";
import { englishMarkup } from "./markupQueries";

/** A control at rest: not busy, and invoking it does nothing. */
const idle = { busy: false, onInvoke() {} };

describe("DataActionButton", () => {
  test("owns the bounded Preview language and Tool relationship", () => {
    const markup = renderAction({ kind: "preview", ...idle });

    expect(markup).toContain('data-data-action="preview"');
    expect(markup).toContain('aria-busy="false"');
    expect(markup).toContain(
      'aria-controls="workbench-tool-view-preview"',
    );
    expect(markup).toContain("Preview data");
    expect(markup).toContain("codicon-preview");
    expect(markup).not.toContain("Run &amp; Observe");
  });

  test("owns the SQL Run language without claiming a Preview relationship", () => {
    const markup = renderAction({ kind: "run", ...idle });

    expect(markup).toContain('data-data-action="run"');
    expect(markup).toContain('aria-busy="false"');
    expect(markup).toContain("Run &amp; Observe");
    expect(markup).toContain("codicon-run");
    expect(markup).not.toContain("aria-controls");
    expect(markup).not.toContain("Preview data");
  });

  test("owns the Editor Introspect language without claiming a Tool relationship", () => {
    const markup = renderAction({ kind: "introspect", ...idle });

    expect(markup).toContain('data-data-action="introspect"');
    expect(markup).toContain("Introspect");
    expect(markup).toContain("codicon-inspect");
    expect(markup).not.toContain("aria-controls");
  });

  test("owns each variant's busy state and disables repeat activation", () => {
    const preview = renderAction({ kind: "preview", ...idle, busy: true });
    const run = renderAction({ kind: "run", ...idle, busy: true });

    for (const markup of [preview, run]) {
      expect(markup).toContain('aria-busy="true"');
      expect(markup).toContain("disabled");
    }
    expect(preview).toContain("Loading preview…");
    expect(preview).not.toContain("Preview data");
    expect(run).toContain("Running…");
    expect(run).not.toContain("Run &amp; Observe");
  });

  test("keeps a blocked Run distinct from a running Run", () => {
    const markup = renderAction({
      kind: "run",
      ...idle,
      disabled: true,
      title: "This target is unavailable",
    });

    expect(markup).toContain("disabled");
    expect(markup).toContain('title="This target is unavailable"');
    expect(markup).toContain("Run &amp; Observe");
    expect(markup).not.toContain("Running…");
  });
});

function renderAction(props: DataActionButtonProps) {
  return englishMarkup(<DataActionButton {...props} />);
}
