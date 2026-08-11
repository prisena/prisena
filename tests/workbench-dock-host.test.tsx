import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  WorkbenchDockHost,
  dockInsertionIndex,
  projectedInsertionIndexToStateIndex,
} from "../src/components/workbench/WorkbenchDockHost";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
} from "../src/workbenchLayout";

function buttonOpeningTag(markup: string, ariaLabel: string): string {
  const labelIndex = markup.indexOf(`aria-label="${ariaLabel}"`);
  const buttonStart = markup.lastIndexOf("<button", labelIndex);
  const buttonEnd = markup.indexOf(">", labelIndex);
  return markup.slice(buttonStart, buttonEnd + 1);
}

describe("Workbench Dock host", () => {
  test("renders only File-context Evidence and Preview with a coherent tablist", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "evidence", "preview"],
    );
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

    expect(markup).toContain('data-workbench-dock-tab-view="evidence"');
    expect(markup).toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="runResult"');
    expect(markup).toContain("is-panel-align-justify");
    expect(buttonOpeningTag(markup, "Maximize Panel")).toContain('disabled=""');
    expect(markup).toContain(
      'id="workbench-dock-tab-bottomPanel-evidence" type="button" role="tab" aria-selected="true" aria-controls="workbench-dock-panel-bottomPanel-evidence" tabindex="0"',
    );
    expect(markup).toContain(
      'id="workbench-dock-panel-bottomPanel-evidence" role="tabpanel" aria-labelledby="workbench-dock-tab-bottomPanel-evidence"',
    );
    expect(markup).toContain("preview-content");
    expect(markup).not.toContain("runResult-content");
  });

  test("projects a Run Result as the sole effective Panel tab", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "runResult"],
    );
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

    expect(markup).toContain('data-workbench-dock-tab-view="runResult"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="evidence"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).toContain(
      'id="workbench-dock-tab-bottomPanel-runResult" type="button" role="tab" aria-selected="true" aria-controls="workbench-dock-panel-bottomPanel-runResult" tabindex="0"',
    );
    expect(markup).toContain("runResult-content");
    expect(markup).not.toContain("evidence-content");
    expect(markup).not.toContain("preview-content");
  });

  test("keeps a requested-visible Region as an explicit contextual drop target", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline"],
    );
    if (!projected.ok) throw new Error("expected projection to succeed");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={state}
          projection={projected.projection}
          activity={null}
          editor={<div>Editor</div>}
          renderView={(view) => <div>{view}</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );

    const panelStart = markup.indexOf('aria-label="Bottom Panel"');
    const panelEnd = markup.indexOf("</section>", panelStart);
    const panel = markup.slice(panelStart, panelEnd);
    expect(panel).not.toContain('role="tablist"');
    expect(panel).toContain(
      'class="workbench-dock-empty-region" data-workbench-empty-region="bottomPanel"',
    );
  });

  test("maps contextual insertion slots without rewriting hidden View order", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "evidence", "preview"],
    );
    if (!projected.ok) throw new Error("expected projection to succeed");

    expect(projectedInsertionIndexToStateIndex(
      state,
      projected.projection,
      "evidence",
      "bottomPanel",
      1,
    )).toBe(1);
    const reordered = transitionWorkbenchLayout(state, {
      type: "view.reorder",
      view: "evidence",
      toIndex: 1,
    });
    expect(reordered).toMatchObject({
      ok: true,
      state: {
        regions: {
          bottomPanel: { views: ["preview", "evidence", "runResult"] },
        },
      },
    });
  });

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

  test("projects every Panel alignment as a Shell modifier", () => {
    for (const alignment of ["left", "center", "right", "justify"] as const) {
      const aligned = transitionWorkbenchLayout(createWorkbenchLayout(), {
        type: "panel.align",
        alignment,
      });
      if (!aligned.ok) throw new Error(`expected ${alignment} alignment to succeed`);
      const projected = projectWorkbenchLayout(aligned.state, {
        width: 1440,
        height: 920,
      });
      if (!projected.ok) throw new Error("expected projection to succeed");
      const markup = renderToStaticMarkup(
        <I18nProvider>
          <WorkbenchDockHost
            state={aligned.state}
            projection={projected.projection}
            activity={null}
            editor={<div>Editor</div>}
            renderView={(view) => <div>{view}</div>}
            onTransition={() => {}}
          />
        </I18nProvider>,
      );

      expect(markup).toContain(`is-panel-align-${alignment}`);
      expect(buttonOpeningTag(markup, "Maximize Panel").includes('disabled=""'))
        .toBe(alignment !== "center");
    }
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
      expect(buttonOpeningTag(markup, "Maximize Panel"))
        .not.toContain('disabled=""');
    }
  });

  test("exposes Restore Panel Size while maximized", () => {
    const centered = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.align",
      alignment: "center",
    });
    if (!centered.ok) throw new Error("expected center alignment to succeed");
    const maximized = transitionWorkbenchLayout(centered.state, {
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
    const secondMove = transitionWorkbenchLayout(firstMove.state, {
      type: "view.move",
      view: "preview",
      toRegion: "secondarySidebar",
    });
    if (!secondMove.ok) throw new Error("expected second move to succeed");
    const moved = transitionWorkbenchLayout(secondMove.state, {
      type: "view.move",
      view: "runResult",
      toRegion: "secondarySidebar",
    });
    if (!moved.ok) throw new Error("expected third move to succeed");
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
