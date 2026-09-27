import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { WorkspaceWelcome } from "../src/components/workbench/WorkspaceWelcome";
import { openableFormatManifests } from "../src/formats/frontend/targetPresentation";
import { en } from "../src/i18n/en";

/** One target row per format a selected plugin presents, in Open-menu order. */
const openable = openableFormatManifests();
const messages: Readonly<Record<string, string>> = en;

function renderWelcome(busy: boolean) {
  const noop = () => {};
  return renderToStaticMarkup(
    <I18nProvider>
      <WorkspaceWelcome
        busy={busy}
        onOpenFormat={noop}
        onOpenWorkspaceRoot={noop}
        onOpenConnection={noop}
      />
    </I18nProvider>,
  );
}

describe("Workspace Welcome", () => {
  test("draws the Getting Started header, not a tile and a kicker", () => {
    const markup = renderWelcome(false);

    expect(markup).toContain('<div class="workspace-empty-column workspace-welcome">');
    expect(markup).toContain('<div class="workspace-welcome__container">');
    expect(markup).toContain("<h1>Prisena</h1>");
    expect(markup).toContain(
      '<p class="workspace-welcome__subtitle">Your data engineering workbench</p>',
    );
    expect(markup).toContain('class="workspace-welcome__description"');
    expect(markup).toContain("Open a supported file to inspect its structure and data, or add a local folder to explore.");
    // The icon tile, the eyebrow kicker and the two split-button cards left
    // with the composition they belonged to.
    expect(markup).not.toContain("workspace-welcome__mark");
    expect(markup).not.toContain('class="eyebrow"');
    expect(markup).not.toContain("workspace-welcome-command");
    expect(markup).not.toContain('aria-haspopup="menu"');
  });

  test("offers three Start commands and the Quick Access shortcut", () => {
    const markup = renderWelcome(false);
    const start = markup.match(
      /<section class="workspace-welcome__column workspace-welcome__column--left"[\s\S]*?<\/section>/,
    )?.[0] ?? "";

    expect(start).toContain('aria-label="Start"');
    expect(start).toContain(
      '<h2 class="workspace-welcome__category-title">Start</h2>',
    );
    expect(start.match(/class="workspace-welcome__link"/g) ?? []).toHaveLength(3);
    expect(start).toContain("<span>Open File…</span>");
    expect(start).toContain("<span>Open Folder…</span>");
    expect(start).toContain("<span>Open from Connection…</span>");
    // Every row states what it will do; the ellipsis says a picker follows.
    expect(start).toContain(
      'title="Choose one file through the native picker"',
    );
    expect(start).toContain(
      'title="Discover candidates from a local folder or mounted S3 path"',
    );
    expect(start).toContain('title="Search and open a mounted S3 path"');

    // The keybinding is two upstream keys, not one "⌘P" string, so each key
    // gets its own chip.
    expect(start).toContain('<dl class="workspace-welcome__shortcuts">');
    expect(start).toContain("<dt>Quick Access</dt>");
    expect(start).toContain("<dd><kbd>⌘</kbd><kbd>P</kbd></dd>");
  });

  test("lists every supported target in Open-menu order with its hint", () => {
    const markup = renderWelcome(false);
    const targets = markup.match(
      /<section class="workspace-welcome__column workspace-welcome__column--right"[\s\S]*?<\/section>/,
    )?.[0] ?? "";

    expect(targets).toContain('aria-label="Supported targets"');
    expect(targets).toContain(
      '<h2 class="workspace-welcome__category-title">Supported targets</h2>',
    );
    expect(targets.match(/class="workspace-welcome__link"/g) ?? [])
      .toHaveLength(openable.length);
    expect([...targets.matchAll(/<span>([^<]+)<\/span>/g)].map((m) => m[1]))
      .toEqual(openable.map((manifest) => messages[manifest.open.label]));
    expect([
      ...targets.matchAll(/<span class="workspace-welcome__path">([^<]+)<\/span>/g),
    ].map((m) => m[1])).toEqual(openable.map((manifest) => messages[manifest.open.hint]));
    expect(targets).toContain("Parquet file");
    expect(targets).toContain(".parquet · .pq");
    // Each format keeps its own mark rather than a generic file glyph.
    for (const manifest of openable) expect(targets).toContain(`workbench-icon--${manifest.open.icon}`);
    // Three Start commands and one row per target, and nothing else clickable.
    expect(markup.match(/<button/g) ?? []).toHaveLength(3 + openable.length);
  });

  test("closes every command while another Run owns admission", () => {
    const markup = renderWelcome(true);

    expect(markup.match(/aria-busy="true"/g) ?? []).toHaveLength(2);
    expect(markup.match(/ disabled=""/g) ?? []).toHaveLength(3 + openable.length);
    // One spinner, on the row that owns the attempt — a page of four
    // spinners would say four things are opening.
    expect(markup.match(/class="spinner"/g) ?? []).toHaveLength(1);
    expect(markup).toContain(
      '<span class="spinner" aria-hidden="true"></span><span>Open File…</span>',
    );
    // The other three rows keep their own mark, so a busy page still reads as
    // the same list rather than a row of identical placeholders.
    expect(markup.match(/class="workbench-icon/g) ?? []).toHaveLength(2 + openable.length);
  });

  test("keeps the idle page free of busy state", () => {
    const markup = renderWelcome(false);

    expect(markup.match(/aria-busy="false"/g) ?? []).toHaveLength(2);
    expect(markup).not.toContain("disabled=");
    expect(markup).not.toContain('class="spinner"');
  });
});
