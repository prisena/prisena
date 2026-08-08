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
    expect(dockInsertionIndex(10, [20, 40, 60])).toBe(0);
    expect(dockInsertionIndex(30, [20, 40, 60])).toBe(1);
    expect(dockInsertionIndex(70, [20, 40, 60])).toBe(3);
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
