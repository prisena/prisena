import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { QUICK_LOOK_LIMITS } from "../src/api/quickLookDecode";
import {
  indexNodes,
  PictureColumnTotals,
  QuickLookCard,
  SelectionStrip,
  type QuickLookCardProps,
} from "../src/components/quicklook/QuickLookCard";
import {
  QUICK_LOOK_ROW,
  QUICK_LOOK_ROW_OVERSCAN,
  QUICK_LOOK_VISIBLE_ROWS,
} from "../src/components/quicklook/quickLookGrid";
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
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { declaredAccountBody } from "../src/components/primitives/accountEvidence";
import { createFormatters } from "../src/format";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { mockOverview } from "../src/mockData";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";

/**
 * The picture, as markup (ADR-0087).
 *
 * The structural gate for the two states of detail (Phase 7): that the folded
 * account draws the whole layer elided into ranges with a strip that states the
 * fold and offers the rest by its TRUE member counts, that a folded head is a
 * head with no gesture at all, that the un-elided account replaces the folded
 * one in place once the Tab's choice is remembered and it has landed, that a
 * refused one leaves the folded picture standing with the bound named, and that
 * the ribbon belongs to the target whose lineage it is in both states.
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
  return renderToStaticMarkup(
    <I18nProvider>
      <QuickLookCard
        all={null}
        expanded={false}
        onExpand={noop}
        hoverKey={null}
        onHover={noop}
        {...props}
      />
    </I18nProvider>,
  );
}

/** Row heads only; `quick-look-rowhead__label` shares the prefix. */
function rowHeads(markup: string): number {
  return (markup.match(/class="quick-look-rowhead[ "]/g) ?? []).length;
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

/** One line per column, in the order the list drew them. */
function totalLines(markup: string): string[] {
  return [...totals(markup).matchAll(
    /<button [^>]*class="quick-look-columns__line[^"]*"[^>]*>.*?<\/button>/g,
  )].map(([line]) => line);
}

function absent(overrides: Partial<QuickLookAccount>): QuickLookAccount {
  return {
    subject: { kind: "target" },
    detail: "folded",
    rowKind: "rowGroup",
    columnKind: "column",
    rowsNative: true,
    columnsNative: true,
    leafKind: "page",
    recordWord: "values",
    rows: [],
    columns: [],
    cells: [],
    ribbon: null,
    coverage: { kind: "notApplicable", reason: "a page has no members to cross" },
    provenance: "accountDerived",
    notes: [],
    ...overrides,
  };
}

const target = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, TARGET);
const whole = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, ALL);

/** The catalog and the formatters as the card holds them, for the node index. */
const t: QuickLookTranslate = (key, params) => {
  const template: string = en[key];
  if (params === undefined) return template;
  let text = template;
  for (const [name, value] of Object.entries(params)) {
    text = text.replaceAll(`{${name}}`, String(value));
  }
  return text;
};
const formats = createFormatters("en");

function load(bytes: number, records: number | null, leaves: number): QuickLookLoad {
  return { bytes, records, deleteRecords: null, leaves };
}

function pictureHead(key: string, label: string, value: QuickLookLoad): QuickLookHead {
  return { key, label, short: label, load: value, identity: null, folded: null };
}

function pictureCell(row: number, column: number, value: QuickLookLoad): QuickLookCell {
  return { row, column, load: value, identity: null, flags: [] };
}

/**
 * A hand-built two-by-two account whose numbers are chosen rather than read:
 * 400 bytes over four crossings is an even share of 100, so the heavy cell is
 * at 2×, the row that holds it at 1.5×, and the light row at 0.5×.
 */
const skewed = absent({
  rows: [
    pictureHead("row:0", "#0", load(300, 30, 3)),
    pictureHead("row:1", "#1", load(100, null, 2)),
  ],
  columns: [
    pictureHead("column:0", "vendor_id", load(250, null, 3)),
    pictureHead("column:1", "fare", load(150, null, 2)),
  ],
  cells: [
    pictureCell(0, 0, load(200, 20, 2)),
    pictureCell(0, 1, load(100, 10, 1)),
    pictureCell(1, 0, load(50, null, 1)),
    pictureCell(1, 1, load(50, null, 1)),
  ],
  coverage: { kind: "complete", leaves: 5 },
});

/**
 * A retained account of `count` rows, one column wide.
 *
 * The `all` bounds are 2,048 rows and 32,768 cells, which is what "large" means
 * for a picture the retained arena could actually hand over — and Parquet's
 * 2,048 Row Groups reach it more often than any other format's axis does, which
 * is why the virtual window is the shared picture's and no longer Paimon's
 * (Phase 13).
 */
function tall(count: number): QuickLookAccount {
  return absent({
    detail: "all",
    rows: Array.from(
      { length: count },
      (_unused, index) => pictureHead(`row:${index}`, `#${index}`, load(100, 10, 1)),
    ),
    columns: [pictureHead("column:0", "vendor_id", load(100 * count, 10 * count, count))],
    cells: Array.from(
      { length: count },
      (_unused, index) => pictureCell(index, 0, load(100, 10, 1)),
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
  return renderToStaticMarkup(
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
  return renderToStaticMarkup(
    <I18nProvider>
      <SelectionStrip
        node={node}
        metric={metric}
        even={evenShare(account, metric)}
        onClear={noop}
      />
    </I18nProvider>,
  );
}

describe("the Quick Look card", () => {
  test("draws the folded matrix, its margins and the strip that states the fold", () => {
    const markup = render({ folded: state(target) });

    // A picture is a `picture`, not a ledger of terms filed under one: ADR-0077
    // counts accounts at a rank, and a matrix that could not be told from a
    // facts card could not be counted separately from one.
    expect(markup).toContain('class="account-card is-data is-body-picture is-wide"');
    expect(markup).toContain('aria-label="Row Groups by Columns"');
    // The folded form draws every range it carries and caps nothing beneath
    // them: there is no third state between elided and whole.
    expect(target.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);

    // The strip states what the fold did, with the true member counts on both
    // axes — never the drawn ones.
    expect(strip(markup)).toContain(
      `${mockOverview.rowGroupCount} Row Groups drawn as 24 ranges`
        + ` · ${mockOverview.leafColumnCount} Columns`,
    );
    expect(strip(markup)).toContain(
      `Load all ${mockOverview.rowGroupCount} × ${mockOverview.leafColumnCount}`,
    );
    // The fold is a height rule and not a coverage one: the margins and the
    // grand total below it already count every member. The row margin is beside
    // the rows; the column margin is the list under the grid.
    expect(markup).toContain(
      'class="quick-look-head is-margin" role="columnheader">Row total</div>',
    );
    expect(totals(markup)).toContain("<span>Column total</span>");

    // Head labels are the account's own verbatim evidence, never translated.
    expect(markup).toContain('title="vendor_id"');
    expect(markup).toContain("#0–#12");
    // The format's own words come from the catalog by the account's enums.
    expect(markup).toContain("Bytes per cell");
    expect(markup).toContain(">Values</button>");
    expect(markup).toContain(">Pages</button>");

    // The ramp is drawn from the same lookup table the cells take their fills
    // from; what the ramp MEANS is one gesture away (Phase 11).
    expect(markup).toContain("--quick-look-ink:");
    expect(markup).toContain("linear-gradient(to right, #2e9848 0.0%");

    // A picture that reports a reading names its origin.
    expect(markup).toContain('class="account-chip account-chip--provenance">account derived');
    expect(markup).toContain("complete · ");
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
    expect(markup).not.toContain("quick-look-legend__even");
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

    // And the sentence the ⓘ prints for that choice, in one line rather than
    // three fragments: what 1× is, and where both ends of the ramp are.
    expect(quickLookInfoParagraphs(target, "bytes", "4x", t, formats)).toContain(
      `1× is ${formats.bytes(even)} per Row Group × Column`
        + " · green at 1/4 of it or less · red at 4× or more",
    );
  });

  test("moves every hint behind one ⓘ and keeps the states in the flow", () => {
    const markup = render({ folded: state(target) });

    // The trigger is a control on the card's header, named by its words rather
    // than by the letter it draws.
    expect(markup).toContain(
      '<button type="button" class="quick-look-info__trigger"'
        + ' aria-label="About this picture" title="About this picture"',
    );
    // Radix's surface is a portal that a closed popover does not render, which
    // is exactly why the words are a pure function and not markup: the five
    // sentences are asserted in the model's own test.
    expect(markup).not.toContain('class="quick-look-info"');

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
    expect(markup).not.toContain("quick-look-selection");

    // What stays is what is true of THIS account and nothing else: the labels
    // it had to fold, and — on a metric no layer declares — why every cell is
    // empty. The fold strip and the column totals stay with them.
    expect(markup).toContain('class="quick-look-caption quick-look-notes"');
    expect(markup).toContain("Folded or omitted in this account");
    expect(markup).toContain('class="quick-look-fold"');
    expect(markup).toContain('class="quick-look-columns"');
    // The one caveat left in the flow is the `metricAbsent` one, and it is a
    // state of the metric on screen: a picture drawn by Bytes never shows it,
    // so a card in its opening state now carries no caveat rail at all.
    expect(markup).not.toContain("quick-look-caption is-caveat");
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
    // The ribbon is lineage rather than load: it crosses no axis, so it has no
    // even share to be measured against and states none.
    expect(pinned(target, "ribbon:footer", "bytes")).not.toContain("Against the even share");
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
    // columns' scale.
    expect(totals(markup)).toContain(
      "<span>Column total</span><span aria-hidden=\"true\"></span>"
        + "<span>Bytes</span><span>vs 1×</span>",
    );
    expect(totals(markup)).toContain(
      `<span>This target</span><span aria-hidden="true"></span>`
        + `<strong>${formats.bytes(target.rows.reduce((sum, row) => sum + row.load.bytes, 0))}`
        + "</strong>",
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
    const markup = columnTotals(foldedColumn, "bytes");
    const lines = totalLines(markup);

    expect(lines[0]).not.toContain("Stands for");
    expect(lines[1]).toContain('class="quick-look-columns__fold">Stands for 13 Columns</span>');
    expect(lines[1]).toContain('aria-label="Stands for 13 Columns"');
    expect(lines[1]).toContain("quick-look-columns__line is-range");
  });

  test("marks the pinned column's line, and the rested hover's, and neither otherwise", () => {
    const key = columnNodeKey(skewed.columns[1]);

    expect(totalLines(columnTotals(skewed, "bytes", { pinnedKey: key }))[1])
      .toContain('class="quick-look-columns__line is-pinned"');
    expect(totalLines(columnTotals(skewed, "bytes", { pinnedKey: key }))[0])
      .toContain('class="quick-look-columns__line"');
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

    expect(first.identity).toEqual({
      kind: "parquetColumn",
      column: 0,
      fieldId: first.label,
    });
    // The head is the grid's own `columnheader` and its own control since the
    // picture grew one roving tab stop (Phase 13): a focusable toggle button
    // inside a cell is exactly what a one-tab-stop grid cannot have, so the
    // action, the disclosure state and the name moved onto the head itself.
    expect(markup).toContain(
      `<div class="quick-look-head" role="columnheader" data-node="${columnNodeKey(first)}"`
        + ' data-matrix-row="-1" data-matrix-column="0" data-action="toggle-column"'
        + ' tabindex="-1" aria-expanded="false"'
        + ` aria-label="Expand ${first.label}" title="${first.label}">`
        + `<span class="quick-look-head__label">${first.short}</span></div>`,
    );
    // The head still carries the node key the ring, the tip and the pointer
    // delegation read, and nothing but the row heads carries a mark: the open
    // button belongs to an expanded head, and nothing is expanded on arrival.
    expect(markup).not.toContain("quick-look-head__open");
    expect(markup).not.toContain("quick-look-head__segment");
    for (const head of markup.match(/<div class="quick-look-head[^"]*".*?<\/div>/g) ?? []) {
      expect(head).not.toContain("workbench-icon");
    }
  });

  test("draws no column head as a drill, with a host or without one", () => {
    // The head's own drill is gone: a picture whose columns are page positions
    // opens nothing, one whose columns are leaf columns opens them from the
    // open button inside an expanded head, and neither states a drill on the
    // head. Only a folded head keeps a gesture — the strip's own ask.
    const positions = render({ folded: state(skewed), onDrill: noop });
    expect(skewed.columns.every((column) => column.identity === null)).toBe(true);
    expect(positions).not.toContain("quick-look-head is-drill");
    // The head itself carries the disclosure it controls (Phase 13).
    expect(positions).toContain('data-action="toggle-column"');
    expect(render({ folded: state(target) })).not.toContain("quick-look-head is-drill");
  });

  test("opens a column from its total line exactly as from its head", () => {
    // The line carries the column's node key, so the card's one delegated click
    // already drills it; the affordance and the wording have to agree with the
    // head or the two margins would say different things about one column.
    const opened = totalLines(columnTotals(openableColumn, "bytes", { drills: true }));
    expect(opened[0]).toContain('class="quick-look-columns__line is-drill"');
    expect(opened[0]).toContain('aria-label="Open vendor_id"');
    // The column with no page of its own keeps the plain reading.
    expect(opened[1]).toContain('class="quick-look-columns__line"');
    expect(opened[1]).toContain('aria-label="fare"');

    // And no host to open one means no affordance on either line.
    const closed = totalLines(columnTotals(openableColumn, "bytes"));
    expect(closed[0]).not.toContain("is-drill");
    expect(closed[0]).toContain('aria-label="vendor_id"');
  });

  test("draws no vertical column margin under the grid at all", () => {
    const markup = render({ folded: state(target) });

    // The bottom margin row is gone: its head cell, its vertical bars and the
    // grand total that sat beside them are the list above (Phase 9).
    expect(markup).not.toContain("quick-look-total");
    expect(markup).not.toContain("is-vertical");
    expect(markup).not.toContain("quick-look-margin is-column");
    expect(markup).not.toContain('class="quick-look-head is-margin">Column total</div>');
    // One margin head is left in the grid, and it is the rows'.
    expect((markup.match(/class="quick-look-head is-margin"/g) ?? []).length).toBe(1);
  });

  test("draws no strip at all on a layer that folded nothing", async () => {
    const chunk = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, {
      subject: { kind: "parquetColumnChunk", rowGroup: 0, column: 6 },
      detail: "folded",
    });

    expect(chunk.rows.every((row) => row.folded === null)).toBe(true);
    expect(render({ folded: state(chunk) })).not.toContain("quick-look-fold");
  });

  test("draws a folded head as the way to the whole layer, never to a page of its own", () => {
    const markup = render({ folded: state(target), onDrill: noop });
    const folded = target.rows[0];

    expect(folded.folded).not.toBeNull();
    expect(folded.identity).toBeNull();
    // A range stands for several heads, so it carries no chevron and no page
    // of its own; a click on it is the strip's own ask, and says so.
    expect(markup).toContain('class="quick-look-rowhead is-range is-drill"');
    expect(markup).toContain(
      `aria-label="Stands for ${folded.folded} Row Groups · loads all of them and goes to the first"`,
    );
    expect(markup).not.toContain("quick-look-rowhead is-range is-drill is-pinned");
    // Its cells ask the same way.
    expect(markup).toContain("quick-look-cell is-drill");
    expect(markup).not.toContain("quick-look-rowhead is-range\"");

    // Once the whole layer was refused by its bounds there is nothing to ask
    // for: the fold stands, the strip states the bound, and the heads pin.
    const refused = render({
      folded: state(target),
      all: state(
        absent({ coverage: { kind: "notRetained", axis: "rows", attempted: 3_000, limit: 2_048 } }),
        { request: ALL },
      ),
      expanded: true,
      onDrill: noop,
    });
    expect(refused).toContain('class="quick-look-rowhead is-range"');
    expect(refused).not.toContain("quick-look-rowhead is-range is-drill");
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
    const markup = render({
      folded: state(target),
      all: state(whole, { request: ALL }),
      expanded: true,
      onDrill: noop,
    });

    // One window of rows, not all 320 of them: the grid is virtualized on one
    // published pitch since Phase 13, and every row the window does not draw is
    // counted by the two spacers and printed whole in the table twin.
    expect(rowHeads(markup)).toBe(QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2);
    expect(markup).toContain(`aria-rowcount="${mockOverview.rowGroupCount + 1}"`);
    expect(markup).not.toContain("is-range");
    // Every head is a node now, so every one of them is a way down.
    expect(markup).toContain("quick-look-rowhead is-drill");
    expect(markup).toContain('aria-label="Open #0"');
    // The strip stays, stating that the whole layer is what is on screen.
    expect(strip(markup)).toContain(
      `All ${mockOverview.rowGroupCount} × ${mockOverview.leafColumnCount} drawn`,
    );
    expect(strip(markup)).not.toContain("Load all");
    // The lineage is not the picture; it belongs to the target in both states.
    expect(markup).toContain('data-node="ribbon:footer"');
    // A wide picture scrolls sideways inside the card rather than eliding, and
    // the un-elided one is the bounded box: two states, two geometries.
    expect(markup).toContain('class="quick-look-scroll" data-detail="all"');
  });

  test("the folded overview is whole and only the un-elided picture is a bounded box", () => {
    // The elided picture is an overview, and an overview the reader has to
    // scroll to see the end of is not one: its box declares the folded state
    // and the sheet bounds only the `all` box (Phase 13).
    const folded = render({ folded: state(target), onDrill: noop });
    expect(folded).toContain('class="quick-look-scroll" data-detail="folded"');
    expect(folded).not.toContain('data-detail="all"');
  });

  test("draws one window of a 2,048-row account and states the rest as spacers", () => {
    const markup = render({ folded: state(tall(2048)) });
    const drawn = QUICK_LOOK_VISIBLE_ROWS + QUICK_LOOK_ROW_OVERSCAN * 2;

    // The window plus its overscan, and never the account: 2,048 rows of even
    // one cell each is 4,096 elements the reader is not looking at.
    expect((markup.match(/class="quick-look-line"/g) ?? []).length).toBe(drawn);
    expect(rowHeads(markup)).toBe(drawn);
    // Every row the window does not draw is still counted, so the scroll box
    // measures the account rather than the part of it on screen.
    const spacers = [...markup.matchAll(/class="quick-look-spacer"[^>]*height:(\d+)px/g)];
    expect(spacers.length).toBeLessThanOrEqual(2);
    expect(Number(spacers.at(-1)![1])).toBe((2048 - drawn) * QUICK_LOOK_ROW);
    // ...and the reader is told how many there are, not how many are drawn.
    expect(markup).toContain('aria-rowcount="2049"');
    // One row pitch, published to the sheet out of the constant the window
    // above was measured with — never a second literal in the CSS.
    expect(markup).toContain(`--quick-look-row:${QUICK_LOOK_ROW}px`);

    // One tab stop into the whole grid, and it roves.
    expect([...markup.matchAll(/tabindex="0"/g)]).toHaveLength(1);
    expect(markup).toContain('data-roving="true" tabindex="0"');

    // The twin is never virtualized: it is the accessible whole table, and a
    // windowed twin would leave the reader the palette fails with a window
    // rather than with the account (Phase 13).
    const twin = markup.slice(markup.indexOf('class="quick-look-twin"'));
    expect((twin.match(/<tr>/g) ?? []).length).toBe(2049);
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
      '<div class="quick-look-corner" role="columnheader"'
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
    const markup = render({
      folded: state(target),
      all: state(null, { request: ALL, loading: true }),
      expanded: true,
    });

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
    const markup = render({ folded: state(target), all: refused, expanded: true });

    // The folded picture stands: a refusal draws nothing, and the elided form
    // is still the whole layer.
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);
    expect(strip(markup)).toContain(
      "All of it is more than one picture holds: partitions would be 5,120,"
        + " and 2,048 is the bound.",
    );
  });

  test("states a failed read and offers the ask again", () => {
    const markup = render({
      folded: state(target),
      all: state(null, { request: ALL, error: "the projection could not be made" }),
      expanded: true,
    });

    expect(strip(markup))
      .toContain("The whole layer could not be read: the projection could not be made");
    expect(strip(markup)).toContain(
      `Load all ${mockOverview.rowGroupCount} × ${mockOverview.leafColumnCount}`,
    );
    expect(rowHeads(markup)).toBe(QUICK_LOOK_LIMITS.foldedRows);
  });

  test("carries every row of the drawn account into the table twin", () => {
    const folded = render({ folded: state(target) });
    const twin = folded.slice(folded.indexOf('class="quick-look-twin"'));
    expect((twin.match(/<tr>/g) ?? []).length).toBe(target.rows.length + 1);
    expect(twin).toContain('<th scope="col" class="is-number">Σ</th>');

    const all = render({
      folded: state(target),
      all: state(whole, { request: ALL }),
      expanded: true,
    });
    const wholeTwin = all.slice(all.indexOf('class="quick-look-twin"'));
    expect((wholeTwin.match(/<tr>/g) ?? []).length).toBe(whole.rows.length + 1);
  });

  test("renders no body and the reason when a subject has no picture", () => {
    const markup = render({ folded: state(absent({})) });

    expect(markup).toContain("not applicable · a page has no members to cross");
    // A card that renders no body reports no reading, so it names no origin.
    expect(markup).not.toContain("account-card__body");
    expect(markup).not.toContain("account-chip--provenance");
    expect(markup).not.toContain("quick-look-grid");
    expect(markup).toContain("Why does this subject have no picture?");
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

  test("draws the lineage above a stated reason, where the account kept one", () => {
    // A `notRetained` target keeps its ribbon natively: the lineage is a
    // reading even where the crossing is not, and a card that gated its whole
    // body on a complete crossing drew neither (Phase 13, V7). The reason
    // itself is the coverage chip in the header.
    const markup = render({
      folded: state(absent({
        ribbon: target.ribbon,
        coverage: { kind: "notRetained", axis: "partitions", attempted: 5120, limit: 24 },
      })),
    });

    expect(markup).toContain("not retained · partitions stopped at 24 of 5,120");
    expect(markup).toContain("account-card__body");
    expect(markup).toContain('class="quick-look is-lineage-only"');
    expect(markup).toContain('class="quick-look-ribbon"');
    // Still no grid, no totals and no ⓘ: there is no picture to read.
    expect(markup).not.toContain("quick-look-grid");
    expect(markup).not.toContain("quick-look-columns");
    expect(markup).not.toContain("quick-look-info__trigger");
    expect(markup).toContain("Why does this subject have no picture?");
    // An account that kept no lineage still renders no body at all, which is
    // what keeps the body kind and the provenance chip honest.
    expect(render({ folded: state(absent({})) })).not.toContain("account-card__body");
  });

  test("reads a request in flight and a failed one as the card's own states", () => {
    expect(render({ folded: null })).toContain("reading…");
    expect(render({ folded: state(null, { loading: true }) })).toContain("reading…");
    expect(render({ folded: state(null, { error: "the projection could not be made" }) }))
      .toContain("unavailable · the projection could not be made");
  });

  test("draws the target's lineage ribbon as chips with their own readings", () => {
    const markup = render({ folded: state(target) });
    const ribbon = markup.slice(
      markup.indexOf('class="quick-look-ribbon"'),
      markup.indexOf('class="quick-look-scroll"'),
    );

    expect(ribbon).toContain('data-node="ribbon:footer"');
    expect(ribbon).toContain('data-node="ribbon:bloomFilters"');
    // Verbatim evidence and the head's own lead reading beside its bytes.
    expect(ribbon).toContain(">Footer</span>");
    expect(ribbon).toContain("12 columns · 0 B");
    // Consecutive memberless heads marked `chain` read as lineage rather than
    // as a row of tags.
    expect((ribbon.match(/class="quick-look-ribbon__arrow"/g) ?? []).length).toBe(3);
  });

  test("names a cell as one leaf only on the picture whose cells are leaves", async () => {
    const pages = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, {
      subject: { kind: "parquetRowGroup", rowGroup: 0 },
      detail: "folded",
    });
    expect(pages.cells.every((cell) => cell.load.leaves <= 1)).toBe(true);
    // The reading guide is behind the card's ⓘ since Phase 11, so the words
    // are read where they are composed rather than out of the markup.
    const guide = quickLookInfoParagraphs(pages, "bytes", "4x", t, formats)[0];
    expect(guide).toContain("Columns down · Page positions across · one cell is one page");
    expect(guide).not.toContain("each cell sums");
    expect(render({ folded: state(pages) })).toContain("quick-look-info__trigger");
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

  test("says when a column axis is a reading rather than a layer the source wrote", async () => {
    const picked = await inspectorApi.pickPaimonTable("open-request-quick-look-card");
    const overview = picked.file;
    if (!overview || overview.targetKind !== "paimonTable") {
      throw new Error("the browser preview should open a Paimon table");
    }
    const paimon = await inspectorApi.getQuickLookAccount(overview.sessionId, TARGET);

    const native = render({ folded: state(paimon) });
    // Paimon's buckets are a layer Paimon wrote, so nothing is claimed here.
    expect(paimon.columnsNative).toBe(true);
    expect(native).not.toContain("is-classified");
    expect(quickLookInfoParagraphs(paimon, "bytes", "4x", t, formats)
      .join(" ")).not.toContain("not a layer the source wrote");
    // A Bucket coordinate holds its data files, so the cell is named as their sum.
    expect(quickLookInfoParagraphs(paimon, "bytes", "4x", t, formats)[0])
      .toContain("each cell sums its data files");
    // A zero-load crossing is a gap in the matrix, never the ramp's first step.
    expect(native).toContain('class="quick-look-cell is-empty"');

    // The sentence moved behind the ⓘ (Phase 11), and the picture keeps its own
    // mark on the heads so a reader can still tell an address from a reading
    // without opening anything.
    const reading = { ...paimon, columnsNative: false };
    expect(render({ folded: state(reading) })).toContain("quick-look-head is-classified");
    expect(quickLookInfoParagraphs(reading, "bytes", "4x", t, formats)).toContain(
      "Buckets is a reading of the data files in this account, not a layer the source wrote.",
    );
  });
});
