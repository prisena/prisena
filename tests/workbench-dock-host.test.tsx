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
  test("uses one Panel title row with View, maximize, and close actions", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(state, { width: 1440, height: 920 });
    if (!projected.ok) throw new Error("expected projection to succeed");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={state}
          projection={projected.projection}
          activity={null}
          editor={<div>Editor</div>}
          renderView={(view) => <div>{view}-content</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );

    const panelStart = markup.indexOf('aria-label="Bottom Panel"');
    const panelEnd = markup.indexOf("</section>", panelStart);
    const panel = markup.slice(panelStart, panelEnd);
    expect(panel).toContain('role="tablist"');
    expect(panel).toContain('aria-label="Move Evidence"');
    expect(panel).toContain('aria-label="Maximize Panel"');
    expect(panel).toContain('aria-label="Close Panel"');
    const activePanelStart = panel.indexOf(
      'id="workbench-dock-panel-bottomPanel-evidence"',
    );
    const activePanelEnd = panel.indexOf("</article>", activePanelStart);
    expect(panel.slice(activePanelStart, activePanelEnd)).not.toContain("<header");
  });

  test("mounts a bottom Panel beside the center stack at the Shell grid seam", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(state, { width: 1440, height: 920 });
    if (!projected.ok) throw new Error("expected projection to succeed");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={state}
          projection={projected.projection}
          activity={<div>Activity</div>}
          editor={<div data-editor-marker="true">Editor</div>}
          renderView={(view) => <div>{view}-content</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );

    const closedCenterStack = [
      '<div class="workspace-center-stack">',
      '<div class="workspace-editor-host">',
      '<div data-editor-marker="true">Editor</div>',
      "</div>",
      "</div>",
    ].join("");
    const centerEnd = markup.indexOf(closedCenterStack) + closedCenterStack.length;
    const sashStart = markup.indexOf(
      'class="workbench-dock-resizer is-bottomPanel"',
    );
    const panelStart = markup.indexOf(
      'class="workbench-dock-region is-bottomPanel is-tabbed',
    );

    expect(markup).toContain(closedCenterStack);
    expect(centerEnd).toBeGreaterThan(closedCenterStack.length - 1);
    expect(sashStart).toBeGreaterThan(centerEnd);
    expect(panelStart).toBeGreaterThan(sashStart);
    expect(markup.slice(sashStart, panelStart)).toContain(
      'aria-orientation="horizontal"',
    );
  });

  test("keeps side-docked Panel ordering and vertical resize geometry", () => {
    for (const position of ["left", "right"] as const) {
      const moved = transitionWorkbenchLayout(createWorkbenchLayout(), {
        type: "panel.move",
        position,
      });
      if (!moved.ok) throw new Error(`expected ${position} move to succeed`);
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
      const centerStart = markup.indexOf('class="workspace-center-stack"');
      const panelStart = markup.indexOf(
        'class="workbench-dock-region is-bottomPanel is-tabbed',
      );
      const sashStart = markup.indexOf(
        'class="workbench-dock-resizer is-bottomPanel"',
      );

      expect(centerStart).toBeGreaterThan(-1);
      expect(panelStart).toBeGreaterThan(-1);
      expect(sashStart).toBeGreaterThan(-1);
      expect(
        position === "left"
          ? panelStart < sashStart && sashStart < centerStart
          : centerStart < sashStart && sashStart < panelStart,
      ).toBe(true);
      expect(markup.slice(sashStart, sashStart + 500)).toContain(
        'aria-orientation="vertical"',
      );
    }
  });

  test("exposes Restore Panel Size while maximized", () => {
    const maximized = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.toggleMaximized",
    });
    if (!maximized.ok) throw new Error("expected maximize to succeed");
    const projected = projectWorkbenchLayout(maximized.state, {
      width: 1440,
      height: 920,
    });
    if (!projected.ok) throw new Error("expected projection to succeed");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={maximized.state}
          projection={projected.projection}
          activity={null}
          editor={<div>Editor</div>}
          renderView={(view) => <div>{view}</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("is-panel-maximized");
    expect(markup).toContain('aria-label="Restore Panel Size"');
  });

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
