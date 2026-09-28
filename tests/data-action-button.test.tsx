import { describe, expect, test } from "bun:test";
import {
  DataActionButton,
  type DataActionButtonProps,
} from "../src/components/primitives/DataActionButton";
import { englishMarkup } from "./markupQueries";

/** A control at rest: not busy, and invoking it does nothing. */
const idle = { kind: "run", busy: false, onInvoke() {} } as const;

describe("DataActionButton", () => {
  test("owns the SQL Run language without claiming a Tool relationship", () => {
    const markup = renderAction(idle);

    expect(markup).toContain('data-data-action="run"');
    expect(markup).toContain('aria-busy="false"');
    expect(markup).toContain("Run &amp; Observe");
    expect(markup).toContain("codicon-run");
    expect(markup).not.toContain("aria-controls");
  });

  test("owns its busy state and disables repeat activation", () => {
    const run = renderAction({ ...idle, busy: true });

    expect(run).toContain('aria-busy="true"');
    expect(run).toContain("disabled");
    expect(run).toContain("Running…");
    expect(run).not.toContain("Run &amp; Observe");
  });

  test("keeps a blocked Run distinct from a running Run", () => {
    const markup = renderAction({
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
