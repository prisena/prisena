import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, messages as catalog } from "../src/i18n";
import { WorkspaceWelcome } from "../src/components/workbench/WorkspaceWelcome";
import { openableFormatManifests } from "../src/formats/frontend/targetPresentation";
import { elements, labelled, textOf } from "./markupQueries";
import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS } from "../src/generated/semanticMarks";

/** One target row per format a selected plugin presents, in Open-menu order. */
const openable = openableFormatManifests();
/** The catalog with the selected plugins' own messages, as the Welcome reads it. */
const messages: Readonly<Record<string, string>> = catalog;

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

/** Every command row of one Welcome column. */
const links = (column: string) => elements(column, (tag) => tag.startsWith("<button"));

describe("Workspace Welcome", () => {
  test("draws the Getting Started header, not a tile and a kicker", () => {
    const markup = renderWelcome(false);

    expect(markup).toContain("<h1>Prisena</h1>");
    expect(markup).toContain("Your data engineering workbench");
    expect(markup).toContain("Open a supported file to inspect its structure and data, or add a local folder to explore.");
    // The eyebrow kicker and the two split-button cards left with the
    // composition they belonged to.
    expect(markup).not.toContain('class="eyebrow"');
    expect(markup).not.toContain('aria-haspopup="menu"');
  });

  test("offers three Start commands and the Quick Access shortcut", () => {
    const start = labelled(renderWelcome(false), "Start");

    expect(start).toContain(">Start</h2>");
    expect(links(start)).toHaveLength(3);
    expect(start).toContain("<span>Open File…</span>");
    expect(start).toContain("<span>Open Folder…</span>");
    expect(start).toContain("<span>Open from Connection…</span>");
    // Every row states what it will do; the ellipsis says a picker follows.
    expect(start).toContain(
      'title="Choose one file through the native picker"',
    );
    expect(start).toContain(
      'title="Discover candidates from a local folder or mounted storage path"',
    );
    expect(start).toContain('title="Search and open a mounted storage path"');

    // The keybinding is two upstream keys, not one "⌘P" string, so each key
    // gets its own chip.
    expect(start).toContain("<dt>Quick Access</dt>");
    expect(start).toContain("<dd><kbd>⌘</kbd><kbd>P</kbd></dd>");
  });

  test("lists every supported target in Open-menu order with its hint", () => {
    const markup = renderWelcome(false);
    const targets = labelled(markup, "Supported targets");

    expect(targets).toContain(">Supported targets</h2>");
    expect(links(targets)).toHaveLength(openable.length);
    // Each row reads as its link's label, then the hint that says what binds.
    expect(elements(targets, (tag) => tag.startsWith("<li")).map(textOf)).toEqual(openable.map((manifest) => (
      `${messages[manifest.open.label]} ${messages[manifest.open.hint]}`
    )));
    expect(targets).toContain("Parquet file");
    expect(targets).toContain(".parquet · .pq");
    // Each target uses its declared registry mark, authored or provider-backed.
    const rows = elements(targets, (tag) => tag.startsWith("<li"));
    openable.forEach((manifest, index) => {
      const rendition = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[manifest.open.icon]].renditions.standard;
      const iconClass = rendition.kind === "provider"
        ? `codicon-${rendition.name}` : `workbench-icon--${manifest.open.icon}`;
      expect(rows[index]).toContain(iconClass);
    });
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
