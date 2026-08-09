import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  WorkbenchDockHost,
  dockInsertionIndex,
} from "../src/components/workbench/WorkbenchDockHost";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
} from "../src/workbenchLayout";

describe("Workbench Dock host", () => {
  test("resolves an exact insertion slot before, between, or after Views", () => {
    const spans = [
      { start: 0, end: 20 },
      { start: 20, end: 40 },
      { start: 40, end: 60 },
    ];
    expect(dockInsertionIndex(2, spans)).toBe(0);
    expect(dockInsertionIndex(22, spans)).toBe(1);
    expect(dockInsertionIndex(70, spans)).toBe(3);
    expect(dockInsertionIndex(58, spans)).toBe(3);
  });

  test("holds the chosen slot inside the sticky band of one View", () => {
    const spans = [{ start: 0, end: 100 }, { start: 100, end: 200 }];
    // Leading and trailing 40% commit outright.
    expect(dockInsertionIndex(30, spans, 1)).toBe(0);
    expect(dockInsertionIndex(70, spans, 0)).toBe(1);
    // The middle 20% keeps whichever neighbouring slot was already showing,
    // so a pointer resting near the midpoint cannot flicker between them.
    expect(dockInsertionIndex(50, spans, 0)).toBe(0);
    expect(dockInsertionIndex(50, spans, 1)).toBe(1);
    // With no slot to hold, the band falls back to the midpoint split.
    expect(dockInsertionIndex(45, spans, null)).toBe(0);
    expect(dockInsertionIndex(55, spans, null)).toBe(1);
    // A remembered slot that does not neighbour this View is ignored.
    expect(dockInsertionIndex(55, spans, 2)).toBe(1);
  });

  test("renders an origin Region as a drop destination after its final View moves", () => {
    const firstMove = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "evidence",
      toRegion: "secondarySidebar",
    });
    if (!firstMove.ok) throw new Error("expected move to succeed");
    const moved = transitionWorkbenchLayout(firstMove.state, {
      type: "view.move",
      view: "queryResults",
      toRegion: "secondarySidebar",
    });
    if (!moved.ok) throw new Error("expected move to succeed");
    const projected = projectWorkbenchLayout(moved.state, {
      width: 1440,
      height: 920,
    });
    if (!projected.ok) throw new Error("expected projection to succeed");

    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={moved.state}
          projection={projected.projection}
          activity={null}
          editor={<div>Editor</div>}
          renderView={(view) => <div>{view}</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain(
      'class="workbench-dock-empty-region" data-workbench-empty-region="bottomPanel"',
    );
    expect(markup).toContain('role="note" tabindex="0"');
    expect(markup).toContain('aria-label="Bottom Panel. Move a Tool View here"');
    expect(markup).toContain("Move a Tool View here");
  });
});
