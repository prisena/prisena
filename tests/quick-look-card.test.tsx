import { describe, expect, test } from "bun:test";
import { QUICK_LOOK_LIMITS } from "../plugins/formats/parquet/frontend/quicklook/quickLookDecode";
import {
  indexNodes,
  PictureColumnTotals,
  QuickLookCard,
  SelectionStrip,
  type QuickLookCardProps,
} from "../plugins/formats/parquet/frontend/quicklook/QuickLookCard";
import {
  QUICK_LOOK_ROW,
  QUICK_LOOK_ROW_OVERSCAN,
  QUICK_LOOK_VISIBLE_ROWS,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookGrid";
import {
  axisMembers,
  axisPluralKey,
  buildQuickLookLut,
  cellIndex,
  cellKey,
  columnNodeKey,
  evenShare,
  expectedLoad,
  fillAt,
  firstMemberIndex,
  foldedReveal,
  headCrossings,
  headMembers,
  loadValue,
  metricWord,
  quickLookInfoParagraphs,
  quickLookColumnTracks,
  quickLookMaxima,
  quickLookTotals,
  QUICK_LOOK_COLUMN_EXPANDED_CAP,
  QUICK_LOOK_FALLBACK_RAMP,
  QUICK_LOOK_ROW_HEAD_TRACK,
  rowNodeKey,
  sharePosition,
  subjectLabel,
  type QuickLookMetric,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookModel";
import { declaredAccountBody } from "../src/components/primitives/accountEvidence";
import {
  layoutRegionKey,
  layoutRegionRows,
  layoutTreeKey,
  litRegions,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookFileLayout";
import type {
  QuickLookAccount,
  QuickLookFileLayout,
  QuickLookHead,
  QuickLookRequest,
  QuickLookState,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookTypes";
import {
  cell,
  formats,
  head,
  load,
  pictureAccount as absent,
  recordedQuickLook,
  syntheticTargetAccount,
  t,
} from "./quickLookFixtures";
import { elementWith, elements, englishMarkup, labelled } from "./markupQueries";
import { createPresentationMemory } from "../src/shared/presentationMemory";
import { stylesheet } from "./stylesheet";

/**
 * The picture, as markup (ADR-0087).
 *
 * The structural gate for the two states of detail (Phase 7): that the folded
 * account draws the whole layer elided into ranges with a strip that states the
 * fold and offers the rest by its TRUE member counts, that a folded head is a
 * head with no gesture at all, that the un-elided account replaces the folded
 * one in place once the Tab's choice is remembered and it has landed, that a
 * refused one leaves the folded picture standing with the bound named, and that
 * the file's layout (ADR-0156) belongs to the target in both states.
 */

const noop = () => undefined;

const TARGET: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const ALL: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };

function state(
  data: QuickLookAccount | null,
  overrides: Partial<QuickLookState> = {},
): QuickLookState {
  return {
    requestId: "quick-look-test",
    request: TARGET,
    data,
    loading: false,
    error: null,
    ...overrides,
  };
}

function render(props: Partial<QuickLookCardProps> & Pick<QuickLookCardProps, "folded">) {
  return englishMarkup(
    <QuickLookCard
      all={null}
      expanded={false}
      onExpand={noop}
      hoverKey={null}
      onHover={noop}
      {...props}
    />,
  );
}

/** The drawn row heads, by their role: the table twin's are `th scope="row"`. */
function rowHeads(markup: string): number {
  return (markup.match(/role="rowheader"/g) ?? []).length;
}

/** The fold strip alone, which is where the two states are stated. */
function strip(markup: string): string {
  const at = markup.indexOf('class="quick-look-fold"');
  if (at === -1) return "";
  return markup.slice(at, markup.indexOf("</div>", at));
}

/** The column totals beneath the grid, which is the picture's other margin. */
function totals(markup: string): string {
  const at = markup.indexOf('class="quick-look-columns"');
  if (at === -1) return "";
  return markup.slice(at, markup.indexOf("</div>", markup.indexOf("is-total", at)));
}

/** One line per column, in the order the list drew them: every button the list holds. */
function totalLines(markup: string): string[] {
  return elements(totals(markup), (tag) => tag.startsWith("<button"));
}

/** Enough Row Groups to fold: the recorded target inventory, scaled. */
const ROW_GROUPS = 320;
const target = syntheticTargetAccount(ROW_GROUPS, TARGET);
const whole = syntheticTargetAccount(ROW_GROUPS, ALL);
const COLUMNS = whole.columns.length;

/** The folded target once its Tab asked for the whole layer, with the ask in `all`'s state. */
function asked(all: QuickLookState, props: Partial<QuickLookCardProps> = {}): string {
  return render({ folded: state(target), all, expanded: true, ...props });
}

/**
 * A hand-built two-by-two account whose numbers are chosen rather than read:
 * 400 bytes over four crossings is an even share of 100, so the heavy cell is
 * at 2×, the row that holds it at 1.5×, and the light row at 0.5×.
 */
const skewed = absent({
  rows: [
    head("row:0", "#0", load(300, 30, 3)),
    head("row:1", "#1", load(100, null, 2)),
  ],
  columns: [
    head("column:0", "vendor_id", load(250, null, 3)),
    head("column:1", "fare", load(150, null, 2)),
  ],
  cells: [
    cell(0, 0, load(200, 20, 2)),
    cell(0, 1, load(100, 10, 1)),
    cell(1, 0, load(50, null, 1)),
    cell(1, 1, load(50, null, 1)),
  ],
  coverage: { kind: "complete", leaves: 5 },
});

/**
 * A retained account of `count` rows, one column wide.
 *
 * The `all` bounds are 2,048 rows and 32,768 cells, which is what "large" means
 * for a picture the retained arena could actually hand over — and Parquet's
 * 2,048 Row Groups reach it, which is why the virtual window belongs to the
 * shared picture (Phase 13).
 */
function tall(count: number): QuickLookAccount {
  return absent({
    detail: "all",
    rows: Array.from(
      { length: count },
      (_unused, index) => head(`row:${index}`, `#${index}`, load(100, 10, 1)),
    ),
    columns: [head("column:0", "vendor_id", load(100 * count, 10 * count, count))],
    cells: Array.from(
      { length: count },
      (_unused, index) => cell(index, 0, load(100, 10, 1)),
    ),
    coverage: { kind: "complete", leaves: count },
  });
}

/** The same two-by-two layer with its second column folded into a range. */
const foldedColumn = absent({
  ...skewed,
  columns: [skewed.columns[0], { ...skewed.columns[1], folded: 13 }],
});

/**
 * The same layer whose FIRST column is a node with a page of its own, and whose
 * second is not: a Parquet leaf column opens the Schema field page (ADR-0087,
 * Phase 10), and one account carrying both answers whether the affordance
 * follows the account's identity or the host's callback alone.
 */
const openableColumn = absent({
  ...skewed,
  columns: [
    {
      ...skewed.columns[0],
      identity: { kind: "parquetColumn", column: 0, fieldId: "vendor_id" },
    },
    skewed.columns[1],
  ],
});

/** The ramp the card reads with no document to ask, which is the tokens'. */
const lut = buildQuickLookLut(QUICK_LOOK_FALLBACK_RAMP);

/**
 * The column totals alone.
 *
 * Rendered directly, as the pinned strip is, because the three things this list
 * changes with — the metric on screen, the pin and the rested hover — are the
 * picture's own state and a static render has no pointer to put it into any of
 * them. Every argument is what `QuickLookPicture` hands the same component.
 */
function columnTotals(
  account: QuickLookAccount,
  metric: QuickLookMetric,
  marks: { pinnedKey?: string; hoverKey?: string; drills?: boolean } = {},
): string {
  const sums = quickLookTotals(account);
  return englishMarkup(
    <PictureColumnTotals
      columns={account.columns}
      metric={metric}
      span="4x"
      lut={lut}
      even={evenShare(account, metric)}
      columnMax={quickLookMaxima(account, sums, metric).column}
      rowMembers={axisMembers(account.rows)}
      drills={marks.drills ?? false}
      columnsWord={t(axisPluralKey(account.columnKind))}
      measured={metricWord(metric, account, t)}
      subject={subjectLabel(account.subject, t, formats)}
      total={loadValue(sums.all, metric)}
      hoverKey={marks.hoverKey ?? null}
      pinnedKey={marks.pinnedKey ?? null}
      t={t}
      formats={formats}
    />,
  );
}

/** The fill the head's own ramp position gives, which is what its bar carries. */
function headFill(
  account: QuickLookAccount,
  column: QuickLookHead,
  metric: QuickLookMetric,
): string {
  const position = sharePosition(
    loadValue(column.load, metric),
    expectedLoad(evenShare(account, metric), headCrossings(column, axisMembers(account.rows))),
    "4x",
  );
  const fill = position === null ? null : fillAt(lut, position);
  if (fill === null) throw new Error("the column sits nowhere on the ramp");
  return fill.background;
}

/** The pinned reading of one node, which is what the tip states without a pointer. */
function pinned(
  account: QuickLookAccount,
  key: string,
  metric: QuickLookMetric,
): string {
  const node = indexNodes(account, cellIndex(account), t, formats).get(key) ?? null;
  if (node === null) throw new Error(`the account has no node ${key}`);
  return englishMarkup(
    <SelectionStrip
      node={node}
      metric={metric}
      even={evenShare(account, metric)}
      onClear={noop}
    />,
  );
}

describe("the Quick Look card", () => {
  test("draws the folded matrix, its margins and the strip that states the fold", () => {
    const markup = render({ folded: state(target) });

    expect(markup).toContain('aria-label="Row Groups by Columns"');
    // The folded form draws every range it carries and caps nothing beneath
    // them: there is no third state between elided and whole.
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);

    // The strip states what the fold did, with the true member counts on both
    // axes — never the drawn ones.
    expect(strip(markup)).toContain(
      `${ROW_GROUPS} Row Groups drawn as 24 ranges`
        + ` · ${COLUMNS} Columns`,
    );
    expect(strip(markup)).toContain(
      `Load all ${ROW_GROUPS} × ${COLUMNS}`,
    );
    // The fold is a height rule and not a coverage one: the margins and the
    // grand total below it already count every member. The row margin is beside
    // the rows; the column margin is the list under the grid.
    expect(markup).toContain('role="columnheader">Row total</div>');

    // Head labels are the account's own verbatim evidence, never translated.
    expect(markup).toContain('title="vendor_id"');
    expect(markup).toContain("0–12");
    // The format's own words come from the catalog by the account's enums.
    expect(markup).toContain(">Bytes</button>");
    expect(markup).toContain(">Values</button>");
    expect(markup).toContain(">Pages</button>");

    // The ramp is drawn from the same lookup table the cells take their fills
    // from; what the ramp MEANS is one gesture away (Phase 11).
    expect(markup).toContain("--quick-look-ink:");
    expect(markup).toContain("linear-gradient(to right, #2e9848 0.0%");

    // No footer (ADR-0157): the picture is the account's own derivation, which
    // its ⓘ explains, and a complete account states no coverage chip.
    expect(markup).not.toContain("account-card__footer");
    expect(markup).not.toContain("account derived");
    expect(markup).not.toContain("account-chip--coverage");
    // Numbers are the reader's to ask for, beside the other two choices, and
    // off until they do: a cell's value is its tip's and its label's.
    expect(labelled(markup, "Numbers")).toContain('aria-pressed="true">Off</button>');
    expect(markup).toContain('data-numbers="off"');
  });

  test("states what one colour means: the even share per crossing, and the range around it", () => {
    const markup = render({ folded: state(target) });
    const even = evenShare(target, "bytes");
    if (even === null) throw new Error("the mock target declares bytes");

    // 1× is a load per ONE crossing of the two axes — the singular words —
    // because that is the unit the share is taken over, and a range that
    // stands for thirteen Row Groups is expected to carry thirteen of them.
    // Since Phase 11 the legend prints the ramp and its two marks alone, so the
    // sentence lives in the group's accessible name and behind the ⓘ.
    expect(markup).toContain(
      `aria-label="Bytes against the even share: 1× is ${formats.bytes(even)}`
        + ` per Row Group × Column."`,
    );
    // The ends of the ramp are the chosen range, on both sides of even.
    expect(markup).toContain("≤ 1/4×");
    expect(markup).toContain("≥ 4×");

    // The range the reader picks: three spans, the middle one held.
    expect(markup).toContain('aria-label="Range"');
    for (const factor of [2, 4, 8]) {
      expect(markup).toContain(
        `Red at ${factor}× the even share or more, green at 1/${factor} of it or less`,
      );
      expect(markup).toContain(`>${factor}×</button>`);
    }
    expect(markup).toContain('aria-pressed="true" aria-label="Red at 4×');
  });

  test("starts from the reader's remembered choices and refuses one it does not offer", () => {
    // ADR-0173: the block's memory holds what the reader last chose above any
    // picture, so a new card, Tab or launch starts there.
    const remembered = render({
      folded: state(target),
      memory: createPresentationMemory({ metric: "records", span: "8x", numbers: "on" }),
    });
    expect(remembered).toContain('class="is-active" aria-pressed="true">Values</button>');
    expect(remembered).toContain('aria-pressed="true" aria-label="Red at 8×');
    expect(labelled(remembered, "Numbers")).toContain('aria-pressed="true">On</button>');
    expect(remembered).toContain('data-numbers="on"');

    // A token this build does not offer, or no longer does, is the default.
    const unknown = render({
      folded: state(target),
      memory: createPresentationMemory({ metric: "pages", span: "16x", numbers: "sometimes" }),
    });
    expect(unknown).toContain('class="is-active" aria-pressed="true">Bytes</button>');
    expect(unknown).toContain('aria-pressed="true" aria-label="Red at 4×');
    expect(labelled(unknown, "Numbers")).toContain('aria-pressed="true">Off</button>');
  });

  test("moves every hint behind one ⓘ and keeps the states in the flow", () => {
    const markup = render({ folded: state(target) });

    // The trigger is a control on the card's header, named by its words rather
    // than by the letter it draws.
    expect(markup).toMatch(
      /<button type="button"[^>]* aria-label="About this picture" title="About this picture"/,
    );
    // Radix's surface is a portal that a closed popover does not render, which
    // is exactly why the words are a pure function and not markup: the five
    // sentences are asserted in the model's own test.
    //
    // None of the five is in the flow any more. They are guidance — the same
    // words on every picture — and the owner measured what they cost above a
    // 480px card.
    for (const hint of [
      "Colour reads each cell against its even share",
      "each cell sums its pages",
      "Not colour-blind safe",
      "not a layer the source wrote",
      "Click a cell or a head to pin its reading here",
    ]) {
      expect(markup).not.toContain(hint);
    }
    // Nothing pinned draws nothing at all rather than an empty strip.
    expect(markup).not.toContain('aria-label="Clear the pinned reading"');

    // What stays is what is true of THIS account and nothing else: the labels
    // it had to fold, and — on a metric no layer declares — why every cell is
    // empty.
    expect(markup).toContain("Folded or omitted in this account");
    // The one caveat left in the flow is the `metricAbsent` one, and it is a
    // state of the metric on screen: a picture drawn by Bytes never shows it,
    // so a card in its opening state now carries no caveat rail at all.
    expect(markup).not.toContain("every cell draws empty");
  });

  test("says how far from its even share a pinned node sits, for a head and a cell alike", () => {
    // The tip and the pinned strip state the same readings from the same node
    // index; the strip is the one that survives the pointer moving away, and
    // the one a test with no DOM can read.
    const heavy = pinned(skewed, cellKey(skewed.rows[0], skewed.columns[0]), "bytes");
    expect(heavy).toContain("Against the even share");
    expect(heavy).toContain("2.0×");

    // A head reads on the same scale: row #0 stands for two crossings and was
    // expected to carry 200 bytes, so its 300 are one and a half shares.
    expect(pinned(skewed, rowNodeKey(skewed.rows[0]), "bytes")).toContain("1.5×");
    expect(pinned(skewed, rowNodeKey(skewed.rows[1]), "bytes")).toContain("0.5×");
    expect(pinned(skewed, columnNodeKey(skewed.columns[1]), "bytes")).toContain("0.8×");

    // A node that declares nothing on the metric on screen has no ratio, and
    // says so rather than printing one against a denominator nobody has.
    expect(pinned(skewed, rowNodeKey(skewed.rows[1]), "records"))
      .toContain("<em>Against the even share</em> not declared");
    // The file's layout is bytes rather than load: it crosses no axis, so a
    // region has no even share to be measured against and states none.
    const footer = target.layout?.regions.findIndex((region) => region.kind === "footer") ?? -1;
    expect(pinned(target, layoutRegionKey(footer), "bytes")).not.toContain("Against the even share");
    expect(pinned(target, layoutTreeKey("columnChunks"), "bytes")).not.toContain("Against the even share");
  });

  test("reads the column totals as a list beneath the grid, in axis order", () => {
    const markup = render({ folded: state(target) });
    const lines = totalLines(markup);

    // One line per column head, in the account's own order and never by size:
    // the order is the file's, and a ranking would be one the source never
    // wrote (ADR-0087's rejected "heaviest first").
    expect(lines).toHaveLength(target.columns.length);
    target.columns.forEach((column, index) => {
      expect(lines[index]).toContain(`data-node="${columnNodeKey(column)}"`);
      expect(lines[index]).toContain(`title="${column.label}">${column.label}`);
    });

    // The header names the two numbers on the right, and the footer states the
    // whole subject with no bar and no ratio: the grand total is not on the
    // columns' scale. Both sit in the lines' value and ratio tracks, so the
    // header and the total end where every column's value ends.
    expect(totals(markup)).toContain(
      "<span>Column total</span><span aria-hidden=\"true\"></span>"
        + "<span class=\"quick-look-columns__value\">Bytes</span>"
        + "<span class=\"quick-look-columns__ratio\">vs 1×</span>",
    );
    expect(totals(markup)).toContain(
      `<span>This target</span><span aria-hidden="true"></span>`
        + `<strong class="quick-look-columns__value">${formats.bytes(target.rows.reduce((sum, row) => sum + row.load.bytes, 0))}`
        + `</strong><span class="quick-look-columns__ratio" aria-hidden="true"></span>`,
    );
  });

  test("draws every column's bar against the heaviest column, and colours it by the head's own reading", () => {
    const markup = render({ folded: state(target) });
    const lines = totalLines(markup);
    const heaviest = target.columns.reduce(
      (top, column) => (column.load.bytes > top.load.bytes ? column : top),
      target.columns[0],
    );

    // A length is not a colour: the bar is max-relative, as the row bars are,
    // so the heaviest column fills its track exactly.
    expect(lines[target.columns.indexOf(heaviest)]).toContain("width:100.00%");
    expect((totals(markup).match(/width:100\.00%/g) ?? []).length).toBe(1);
    target.columns.forEach((column, index) => {
      const share = (column.load.bytes / heaviest.load.bytes) * 100;
      expect(lines[index]).toContain(`width:${share.toFixed(2)}%`);
      // And the fill is the head's own place on the ramp — the same reading
      // the grid's column head is coloured by, not the bar's own length.
      expect(lines[index]).toContain(`background:${headFill(target, column, "bytes")}`);
    });
  });

  test("states each column's ratio against the even share, and says when it declares none", () => {
    // 400 bytes over four crossings is an even share of 100, so the column that
    // carries 250 of them across two rows is at 1.25× and the other at 0.75×.
    const bytes = totalLines(columnTotals(skewed, "bytes"));
    expect(bytes[0]).toContain(">1.3×</span>");
    expect(bytes[1]).toContain(">0.8×</span>");

    // The columns of this layer declare no record count at all, so their lines
    // print the caveat rather than a ratio against a denominator nobody has —
    // and their bars draw the empty surface rather than the ramp's foot.
    const records = totalLines(columnTotals(skewed, "records"));
    expect(records[0]).toContain(">not declared</span>");
    expect(records[0]).toContain("background:var(--quick-look-empty)");
    expect(records[0]).not.toContain("#");
  });

  test("says how many columns a folded line stands for", () => {
    const lines = totalLines(columnTotals(foldedColumn, "bytes"));

    expect(lines[0]).not.toContain("Stands for");
    expect(lines[1]).toContain(">Stands for 13 Columns</span>");
    expect(lines[1]).toContain('aria-label="Stands for 13 Columns"');
  });

  test("marks the pinned column's line, and the rested hover's, and neither otherwise", () => {
    const key = columnNodeKey(skewed.columns[1]);
    const pinnedLines = totalLines(columnTotals(skewed, "bytes", { pinnedKey: key }));

    expect(pinnedLines[1]).toContain('class="quick-look-columns__line is-pinned"');
    expect(pinnedLines[0]).toContain('class="quick-look-columns__line"');
    // The rested hover, or the Outline's; never the live pointer, which the
    // overlay rings without touching a class (ADR-0087, Phase 7).
    expect(totalLines(columnTotals(skewed, "bytes", { hoverKey: key }))[1])
      .toContain('class="quick-look-columns__line is-hover"');
    expect(totalLines(columnTotals(skewed, "bytes"))[1])
      .toContain('class="quick-look-columns__line"');
  });

  test("draws a column head compact, as a toggle that spells its name out", () => {
    // Every leaf column of the Parquet target opens the Schema field page, and
    // none of them says so on the head itself: the head is compact — the name's
    // trailing segment, ellipsized, with the whole name in the tooltip — and
    // its click expands that one column (ADR-0087, Phase 10.4). The head is a
    // div because it holds buttons and a button cannot.
    const markup = render({ folded: state(target), onDrill: noop });
    const first = target.columns[0];

    // The head is the grid's own `columnheader` and its own control since the
    // picture grew one roving tab stop (Phase 13): a focusable toggle button
    // inside a cell is exactly what a one-tab-stop grid cannot have, so the
    // action, the disclosure state and the name moved onto the head itself.
    expect(markup).toContain(
      `role="columnheader" data-node="${columnNodeKey(first)}"`
        + ' data-matrix-row="-1" data-matrix-column="0" data-action="toggle-column"'
        + ' tabindex="-1" aria-expanded="false"'
        + ` aria-label="Expand ${first.label}" title="${first.label}">`,
    );
    // The head still carries the node key the ring, the tip and the pointer
    // delegation read, and nothing but the row heads carries a mark: the open
    // button belongs to an expanded head, and nothing is expanded on arrival.
    expect(markup).not.toContain('data-action="open"');
  });

  test("opens a column from its total line exactly as from its head", () => {
    // The line carries the column's node key, so the card's one delegated click
    // already drills it; the affordance and the wording have to agree with the
    // head or the two margins would say different things about one column.
    const opened = totalLines(columnTotals(openableColumn, "bytes", { drills: true }));
    expect(opened[0]).toContain('aria-label="Open vendor_id"');
    // The column with no page of its own keeps the plain reading.
    expect(opened[1]).toContain('aria-label="fare"');

    // And no host to open one means no affordance on either line.
    const closed = totalLines(columnTotals(openableColumn, "bytes"));
    expect(closed[0]).toContain('aria-label="vendor_id"');
  });

  test("draws no strip at all on a layer that folded nothing", () => {
    const chunk = recordedQuickLook({
      subject: { kind: "parquetColumnChunk", rowGroup: 0, column: 0 },
      detail: "folded",
    });

    expect(chunk.rows.every((row) => row.folded === null)).toBe(true);
    expect(render({ folded: state(chunk) })).not.toContain("Load all");
  });

  test("draws a folded head as the way to the whole layer, never to a page of its own", () => {
    const markup = render({ folded: state(target), onDrill: noop });
    const folded = target.rows[0];

    // A range stands for several heads, so it carries no chevron and no page
    // of its own; a click on it is the strip's own ask, and says so.
    expect(markup).toContain(
      `aria-label="Stands for ${folded.folded} Row Groups · loads all of them and goes to the first"`,
    );
    // Its cells ask the same way.
    expect(markup).toContain("quick-look-cell is-drill");
    expect(markup).not.toMatch(/aria-label="Stands for \d+ Row Groups"/);

    // Once the whole layer was refused by its bounds there is nothing to ask
    // for: the fold stands, the strip states the bound, and the heads pin.
    const refused = asked(state(
      absent({ coverage: { kind: "notRetained", axis: "rows", attempted: 3_000, limit: 2_048 } }),
      { request: ALL },
    ), { onDrill: noop });
    expect(refused).not.toContain("loads all of them");
    expect(refused).toContain(`aria-label="Stands for ${folded.folded} Row Groups"`);
  });

  test("knows which member a folded node lands on once the whole layer is drawn", () => {
    const second = target.rows[1];
    expect(foldedReveal(target, rowNodeKey(second)))
      .toEqual({ row: headMembers(target.rows[0]), column: null });
    expect(foldedReveal(target, cellKey(second, target.columns[2])))
      .toEqual({ row: headMembers(target.rows[0]), column: 2 });
    expect(firstMemberIndex(target.rows, 3))
      .toBe(headMembers(target.rows[0]) + headMembers(target.rows[1]) + headMembers(target.rows[2]));
    // Nothing folded, nothing to reveal: an un-elided node opens its own page.
    expect(foldedReveal(whole, rowNodeKey(whole.rows[7]))).toBeNull();
    expect(foldedReveal(whole, cellKey(whole.rows[7], whole.columns[0]))).toBeNull();
    expect(foldedReveal(target, "no such node")).toBeNull();
  });

  test("puts the un-elided picture in the folded one's place once the Tab asked", () => {
    const markup = asked(state(whole, { request: ALL }), { onDrill: noop });

    // One window of rows, not all 320 of them: the grid is virtualized on one
    // published pitch since Phase 13, and every row the window does not draw is
    // counted by the two spacers and printed whole in the table twin.
    expect(rowHeads(markup)).toBe(QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2);
    expect(markup).toContain(`aria-rowcount="${ROW_GROUPS + 1}"`);
    expect(markup).not.toContain("Stands for");
    // Every head is a node now, so every one of them is a way down.
    expect(markup).toContain('aria-label="Open 0"');
    // The strip stays, stating that the whole layer is what is on screen.
    expect(strip(markup)).toContain(
      `All ${ROW_GROUPS} × ${COLUMNS} drawn`,
    );
    expect(strip(markup)).not.toContain("Load all");
    // The layout is not the picture; it belongs to the target in both states.
    expect(markup).toContain('aria-label="File layout"');
    expect(markup).toContain(`data-node="${layoutTreeKey("footer")}"`);
    // A wide picture scrolls sideways inside the card rather than eliding, and
    // the un-elided one is the bounded box: two states, two geometries.
    expect(markup).toContain('data-detail="all"');
  });

  test("the folded overview is whole and only the un-elided picture is a bounded box", () => {
    // The elided picture is an overview, and an overview the reader has to
    // scroll to see the end of is not one: its box declares the folded state
    // and the sheet bounds only the `all` box (Phase 13).
    const folded = render({ folded: state(target), onDrill: noop });
    expect(folded).toContain('data-detail="folded"');
    expect(folded).not.toContain('data-detail="all"');
  });

  test("draws one window of a 2,048-row account and states the rest as spacers", () => {
    const markup = render({ folded: state(tall(2048)) });
    const drawn = QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2;

    // The window plus its overscan, and never the account: 2,048 rows of even
    // one cell each is 4,096 elements the reader is not looking at.
    expect(rowHeads(markup)).toBe(drawn);
    // Every row the window does not draw is still counted, and the reader is
    // told how many there are, not how many are drawn.
    expect(markup).toContain('aria-rowcount="2049"');
    // One row pitch, published to the sheet out of the constant the window
    // above was measured with — never a second literal in the CSS.
    expect(markup).toContain(`--quick-look-row:${QUICK_LOOK_ROW}px`);

    // One tab stop into the whole grid, and it roves.
    expect([...markup.matchAll(/tabindex="0"/g)]).toHaveLength(1);
    expect(markup).toContain('data-roving="true" tabindex="0"');

    // No table twin restates the grid (ADR-0159): each cell names its row,
    // column and value to assistive technology, the roving keyboard reaches
    // every row, and Numbers prints every value for a reader the palette
    // fails.
    expect(markup).not.toContain("quick-look-twin");
    expect(markup).not.toContain("As a table");
  });

  test("gives the row heads a fixed track, and the corner the gesture that widens it", () => {
    const markup = render({ folded: state(tall(2048)) });

    // Never content-sized: only the drawn rows have a content width, so a
    // `minmax` first track would resize the whole template as the reader
    // scrolls (Phase 13). The other two tracks keep their bounds.
    expect(markup).toContain(
      `grid-template-columns:${QUICK_LOOK_ROW_HEAD_TRACK.max}px repeat(`,
    );
    expect(markup).not.toContain("grid-template-columns:minmax");
    // The corner is that track's control, built as a column head is built: the
    // cell itself, at the roving model's (−1, −1), naming the two axes and
    // stating the action it performs.
    expect(markup).toContain(
      'role="columnheader"'
        + ' data-action="toggle-row-heads" data-matrix-row="-1" data-matrix-column="-1"'
        + ' tabindex="-1" aria-expanded="false" aria-label="Row Groups by Columns"'
        + ' title="Widen the Row Groups column"',
    );
    // The two widths the toggle moves between, as the template spells them.
    const opened = quickLookColumnTracks(
      tall(2).columns,
      new Set(),
      `${QUICK_LOOK_COLUMN_EXPANDED_CAP}px`,
    );
    expect(opened.startsWith(`${QUICK_LOOK_COLUMN_EXPANDED_CAP}px `)).toBe(true);
    expect(opened).not.toContain("minmax(96px");
  });

  test("keeps the folded picture up while the whole layer is being read", () => {
    const markup = asked(state(null, { request: ALL, loading: true }));

    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);
    expect(strip(markup)).toContain("reading…");
    expect(strip(markup)).not.toContain("Load all");
  });

  test("states the bound when the whole layer is more than one picture holds", () => {
    const refused = state(
      absent({
        detail: "all",
        coverage: {
          kind: "notRetained",
          axis: "partitions",
          attempted: 5_120,
          limit: QUICK_LOOK_LIMITS.allRows,
        },
      }),
      { request: ALL },
    );
    const markup = asked(refused);

    // The folded picture stands: a refusal draws nothing, and the elided form
    // is still the whole layer.
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);
    expect(strip(markup)).toContain(
      "All of it is more than one picture holds: partitions would be 5,120,"
        + " and 2,048 is the bound.",
    );
  });

  test("states a failed read and offers the ask again", () => {
    const markup = asked(state(null, { request: ALL, error: "the projection could not be made" }));

    expect(strip(markup))
      .toContain("The whole layer could not be read: the projection could not be made");
    expect(strip(markup)).toContain(
      `Load all ${ROW_GROUPS} × ${COLUMNS}`,
    );
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);
  });

  test("renders no body and the reason when a subject has no picture", () => {
    const markup = render({ folded: state(absent({})) });

    expect(markup).toContain("not applicable · a page has no members to cross");
    // A card that renders no body reports no reading, so it names no origin.
    expect(markup).not.toContain("account-card__body");
    expect(markup).not.toContain("account derived");
    expect(markup).not.toContain('role="grid"');
    // The reason is the whole of it: no footer repeats the question.
    expect(markup).not.toContain("account-card__footer");
  });

  test("states a bound that was reached with the axis and both numbers", () => {
    const markup = render({
      folded: state(absent({
        coverage: { kind: "notRetained", axis: "partitions", attempted: 5120, limit: 24 },
      })),
    });

    // Never a silent prefix: the axis is evidence, and a limit only informs
    // when it is named beside what was attempted.
    expect(markup).toContain("not retained · partitions stopped at 24 of 5,120");
    expect(markup).not.toContain("account-card__body");
  });

  test("draws the file's layout above a stated reason, where the account kept one", () => {
    // A `notRetained` target keeps its layout natively: the file's layout is
    // a reading even where the crossing is not, and a card that gated its
    // whole body on a complete crossing drew neither (Phase 13, V7). The
    // reason itself is the coverage chip in the header.
    const markup = render({
      folded: state(absent({
        layout: target.layout,
        coverage: { kind: "notRetained", axis: "partitions", attempted: 5120, limit: 24 },
      })),
    });

    expect(markup).toContain("not retained · partitions stopped at 24 of 5,120");
    expect(markup).toContain("account-card__body");
    expect(markup).toContain('class="quick-look is-layout-only"');
    expect(labelled(markup, "File layout")).toContain("346,300 B");
    // Still no grid, no totals and no ⓘ: there is no picture to read.
    expect(markup).not.toContain('role="grid"');
    expect(markup).not.toContain("Column total");
    expect(markup).not.toContain('aria-label="About this picture"');
    expect(markup).not.toContain("account-card__footer");
  });

  test("reads a request in flight and a failed one as the card's own states", () => {
    expect(render({ folded: null })).toContain("reading…");
    expect(render({ folded: state(null, { loading: true }) })).toContain("reading…");
    expect(render({ folded: state(null, { error: "the projection could not be made" }) }))
      .toContain("unavailable · the projection could not be made");
  });

  test("draws the target file to scale in byte order, stating only its bytes when every one is declared", () => {
    const recorded = recordedQuickLook(TARGET);
    const layout = recorded.layout;
    if (layout === null) throw new Error("Expected the recorded target's layout");
    const section = labelled(render({ folded: state(recorded), onDrill: noop }), "File layout");
    // A whole account says nothing more (ADR-0175); a shortfall is stated.
    expect(section).toContain('<span class="quick-look-layout__total">346,300 B</span>');

    // One node per region, in byte order, each as wide as its bytes.
    const strip = labelled(section, "The file in byte order, 346,300 bytes");
    expect(elements(strip, (tag) => tag.includes(' data-node="layout:'))).toHaveLength(layout.regions.length);
    const region = (index: number) => elementWith(strip, "data-node", layoutRegionKey(index));
    expect(region(0)).toContain('aria-label="Magic, 4 B (0.0%)"');
    expect(region(0)).toContain("flex-grow:4");
    // A Row Group's pages are a way down to its page, numbered by its ordinal.
    expect(region(1)).toMatch(/^<button/);
    expect(region(1)).toContain('aria-label="Open Row Group #0 · Pages, 16.6 KiB (4.9%)"');
    expect(region(1)).toContain(">0</span>");
    expect(region(2)).toContain('aria-label="Open Row Group #0 · Bloom filters, 7.45 KiB (2.2%)"');
    // The file's own regions open nothing, so they are pictures, not buttons.
    const footer = layout.regions.findIndex((each) => each.kind === "footer");
    expect(region(footer)).toMatch(/^<span/);
    expect(region(footer)).toContain('role="img" aria-label="Footer, 25.4 KiB (7.5%)"');
    expect(region(layout.regions.length - 1)).toContain('aria-label="Tail, 8 B (0.0%)"');

    // The references a reader follows from the tail, each a node of its own.
    const node = (name: Parameters<typeof layoutTreeKey>[0]) => elementWith(section, "data-node", layoutTreeKey(name));
    expect(node("tail")).toContain("8 B");
    expect(node("footer")).toContain("v2 · 25.4 KiB · 7.5%");
    expect(node("rowGroups")).toContain(">12</span>");
    expect(node("columnChunks")).toContain(">180</span>");
    // Each structure a Column Chunk locates, with its share of the whole file.
    expect(node("pages")).toContain("198 KiB");
    expect(node("pages")).toContain(">59%</span>");
    expect(node("bloomFilters")).toContain(">26%</span>");
    expect(node("columnIndex")).toContain(">4.9%</span>");
    expect(node("offsetIndex")).toContain(">2.5%</span>");
  });

  test("hangs the four branches under the column chunks in a narrow card", () => {
    // Native acceptance of #525 found the branches' bars and shares clipped
    // off a card narrower than the node and its branches side by side.
    const narrow = stylesheet.match(/@container account-card \(max-width: 440px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(narrow).toMatch(/\.quick-look-layout__hub \{[^}]*flex-wrap: wrap;/);
    expect(narrow).toMatch(/\.quick-look-layout__fan \{[^}]*flex-basis: 100%;/);
  });

  test("says the bytes no declaration covers and a structure placed without a length", () => {
    // A bloom filter the footer places without a length is a point, and the
    // bytes after it are nobody's rather than the filter's.
    const declared: QuickLookFileLayout = {
      fileBytes: 40,
      footerBytes: 12,
      version: null,
      rowGroups: 1,
      columnChunks: 1,
      regions: [
        { kind: "magic", start: 0, end: 4, rowGroups: null, count: 1 },
        { kind: "pages", start: 4, end: 16, rowGroups: { first: 0, last: 0 }, count: 1 },
        { kind: "bloomFilters", start: 16, end: null, rowGroups: { first: 0, last: 0 }, count: 1 },
        { kind: "undeclared", start: 16, end: 20, rowGroups: null, count: 0 },
        { kind: "footer", start: 20, end: 32, rowGroups: null, count: 1 },
        { kind: "tail", start: 32, end: 40, rowGroups: null, count: 1 },
      ],
      totals: [
        { kind: "magic", bytes: 4, count: 1, unknownLengths: 0 },
        { kind: "pages", bytes: 12, count: 1, unknownLengths: 0 },
        { kind: "bloomFilters", bytes: 0, count: 1, unknownLengths: 1 },
        { kind: "footer", bytes: 12, count: 1, unknownLengths: 0 },
        { kind: "tail", bytes: 8, count: 1, unknownLengths: 0 },
        { kind: "undeclared", bytes: 4, count: 0, unknownLengths: 0 },
      ],
    };
    const section = labelled(render({ folded: state(absent({ layout: declared })) }), "File layout");
    expect(section).toContain("40 B · 4 B not declared · 1 length not declared");
    expect(section).not.toContain("every byte accounted for");
    const point = elementWith(section, "data-node", layoutRegionKey(2));
    expect(point).toContain("is-point");
    expect(point).toContain("at byte 16, length not declared");
    // A point has no width of its own.
    expect(point).not.toContain("flex-grow");
    expect(elementWith(section, "data-node", layoutRegionKey(3))).toContain('aria-label="Not declared, 4 B (10%)"');
    // The footer states no version it did not declare.
    expect(elementWith(section, "data-node", layoutTreeKey("footer")))
      .toContain('<span class="quick-look-layout__node-value">12 B · 30%</span>');

    // The node index reads the same regions: its bytes, its length and what locates it.
    const nodes = indexNodes(absent({ layout: declared }), cellIndex(absent()), t, formats);
    const undeclared = nodes.get(layoutRegionKey(3));
    expect(undeclared?.identity).toBeNull();
    expect(undeclared?.lines.map((line) => line.value)).toEqual([
      "16 – 20",
      "4 B · 10%",
      "Nothing: no declaration covers these bytes",
    ]);
    expect(nodes.get(layoutRegionKey(2))?.lines.map((line) => line.value)).toEqual([
      "16",
      "not declared",
      "1 filter",
      "ColumnMetaData.bloom_filter_offset · bloom_filter_length",
    ]);
  });

  test("lights what a node of the tree locates, and a Row Group's regions wherever it is pointed at", () => {
    const recorded = recordedQuickLook(TARGET);
    const layout = recorded.layout;
    if (layout === null) throw new Error("Expected the recorded target's layout");
    const kinds = (lit: ReadonlySet<number> | null) => [...(lit ?? [])].map((index) => layout.regions[index]?.kind);
    const none = () => null;
    // The tail locates the footer; the footer every structure it lists.
    expect(kinds(litRegions(layout, layoutTreeKey("tail"), none))).toEqual(["footer", "tail"]);
    expect(new Set(kinds(litRegions(layout, layoutTreeKey("footer"), none))))
      .toEqual(new Set(["pages", "bloomFilters", "columnIndex", "offsetIndex", "footer"]));
    expect(kinds(litRegions(layout, layoutTreeKey("columnIndex"), none))).toEqual(["columnIndex"]);
    // A region lights itself.
    expect([...(litRegions(layout, layoutRegionKey(3), none) ?? [])]).toEqual([3]);
    // A node that stands for a Row Group — its head, a cell of it, its page in
    // the Outline — lights that Row Group's pages and bloom filters and never
    // the index every Row Group shares.
    const rowGroupThree = litRegions(layout, "row:3", (key) => (key === "row:3" ? 3 : null));
    expect([...(rowGroupThree ?? [])].map((index) => layout.regions[index]?.rowGroups))
      .toEqual([{ first: 3, last: 3 }, { first: 3, last: 3 }]);
    expect(litRegions(layout, "column:0", none)).toBeNull();
    expect(litRegions(layout, null, none)).toBeNull();

    // Pointing at a Row Group's region rings that Row Group's row in the
    // matrix, as pointing at the row lights its regions: the one row the
    // native acceptance of #525 found the strip left dark.
    const rows = layoutRegionRows(recorded);
    const row = (rowGroup: number) => `row:${recorded.rows[rowGroup]!.key}`;
    const pagesOf = (rowGroup: number) => layout.regions.findIndex((region) => region.kind === "pages"
      && region.rowGroups?.first === rowGroup);
    expect(rows.get(layoutRegionKey(pagesOf(3)))).toBe(row(3));
    expect(rows.get(layoutRegionKey(pagesOf(3) + 1))).toBe(row(3));
    const footer = layout.regions.findIndex((region) => region.kind === "footer");
    expect(rows.has(layoutRegionKey(footer))).toBe(false);
    // A Row Group inside a folded range has no row of its own to ring.
    expect(layoutRegionRows(syntheticTargetAccount(ROW_GROUPS, TARGET)).size).toBe(0);

    // The Tab's rested pointer lights the strip as the card draws it.
    const markup = render({ folded: state(recorded), hoverKey: layoutTreeKey("tail") });
    const strip = labelled(markup, "The file in byte order, 346,300 bytes");
    expect(strip).toMatch(/^<div class="quick-look-layout__strip has-lit"/);
    expect(elements(strip, (tag) => tag.includes(" is-lit"))).toHaveLength(2);
  });

  test("names a cell as one leaf only on the picture whose cells are leaves", () => {
    const pages = recordedQuickLook({
      subject: { kind: "parquetRowGroup", rowGroup: 0 },
      detail: "folded",
    });
    expect(pages.cells.every((cell) => cell.load.leaves <= 1)).toBe(true);
    // The reading guide is behind the card's ⓘ since Phase 11, so the words
    // are read where they are composed rather than out of the markup.
    const guide = quickLookInfoParagraphs(pages, "bytes", "4x", t, formats)[0];
    expect(guide).toContain("Columns down · Page positions across · one cell is one page");
    expect(guide).not.toContain("each cell sums");
    expect(render({ folded: state(pages) })).toContain('aria-label="About this picture"');
  });

  test("declares a picture body for whichever account is on screen", () => {
    const pending = declaredAccountBody(QuickLookCard, { folded: null });
    const drawn = declaredAccountBody(QuickLookCard, { folded: state(target) });
    const reason = declaredAccountBody(QuickLookCard, {
      folded: state(absent({
        coverage: { kind: "notApplicable", reason: "a Page has no members to cross" },
      })),
    });
    expect(pending).toBe("picture");
    expect(drawn).toBe("picture");
    expect(reason).toBe("none");
  });

  test("says when a column axis is a reading rather than a layer the source wrote", () => {
    const native = render({ folded: state(target) });
    // Parquet's Columns are a layer the file wrote, so nothing is claimed here.
    expect(target.columnsNative).toBe(true);
    expect(native).not.toContain("is-classified");

    // A zero-load crossing is a gap in the matrix, never the ramp's first step.
    const [first, ...rest] = target.cells;
    if (!first) throw new Error("the Parquet target draws cells");
    const gapped = {
      ...target,
      cells: [{ ...first, load: { bytes: 0, records: null, deleteRecords: null, leaves: 0 } }, ...rest],
    };
    expect(render({ folded: state(gapped) })).toMatch(/class="quick-look-cell is-empty[ "]/);

    // The sentence moved behind the ⓘ (Phase 11), and the picture keeps its own
    // mark on the heads so a reader can still tell an address from a reading
    // without opening anything.
    const reading = { ...target, columnsNative: false };
    expect(render({ folded: state(reading) })).toContain("quick-look-head is-classified");
  });
});
