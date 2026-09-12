import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { browserPaimonAccountPage, browserPaimonAccountPageWire } from "../src/api/paimonBrowserFixtures";
import { normalizePaimonAccountPage } from "../src/api/paimonDecode";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import { PaimonQuickLookCard } from "../src/components/paimon/PaimonQuickLookCard";
import {
  paimonBucketFileWindow,
  paimonLsmFileIdentity,
  paimonLsmFileNodeKey,
  paimonLsmLevel,
  paimonLsmLevels,
} from "../src/components/paimon/paimonLsmModel";
import { paimonQuickLookDestination } from "../src/components/paimon/quickLookPaimon";
import { columnNodeKey } from "../src/components/quicklook/quickLookModel";
import { I18nProvider } from "../src/i18n";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPage, QuickLookAccount, QuickLookRequest } from "../src/types";
import { stylesheet as styles } from "./stylesheet";

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserPaimonQuickLookAccount(mockPaimonOverview, targetRequest);
const coordinate = target.cells.find((cell) => cell.load.leaves > 0)!.identity;
if (coordinate?.kind !== "paimonBucket") throw new Error("expected retained bucket");
const bucketRequest: QuickLookRequest = { subject: { kind: "paimonBucket", bucketCoordinateReference: coordinate.bucketCoordinateReference }, detail: "all" };
const bucket = browserPaimonQuickLookAccount(mockPaimonOverview, bucketRequest);
const page = browserPaimonAccountPage(mockPaimonOverview, { kind: "dataFileIdentities", parent: { kind: "bucketCoordinate", bucketCoordinateReference: coordinate.bucketCoordinateReference }, offset: 0, limit: 100 });
if (page.kind !== "dataFileIdentities") throw new Error("expected file window");

function render(
  account: QuickLookAccount,
  filePage: PaimonAccountPage | null = page,
  hoverKey: string | null = null,
) {
  const request = { subject: account.subject, detail: account.detail };
  return renderToStaticMarkup(<I18nProvider><PaimonQuickLookCard
    subject={account.subject}
    folded={{ requestId: "fixture", request, data: account, loading: false, error: null }} all={null} expanded={false}
    onExpand={() => undefined} hoverKey={hoverKey} onHover={() => undefined} onDrill={() => undefined}
    filePage={filePage} pendingFilePage={null} filesError={null} onFilePage={() => undefined}
  /></I18nProvider>);
}

describe("Paimon matrix and LSM retained evidence", () => {
  test("a bucket keeps its identity while its first account is pending", () => {
    const html = renderToStaticMarkup(<I18nProvider><PaimonQuickLookCard
      subject={bucketRequest.subject} folded={null} all={null} expanded={false}
      onExpand={() => undefined} hoverKey={null} onHover={() => undefined} onDrill={() => undefined}
      filePage={null} pendingFilePage={{ kind: "dataFileIdentities", parent: { kind: "bucketCoordinate", bucketCoordinateReference: coordinate.bucketCoordinateReference }, offset: 0, limit: 100 }} filesError={null} onFilePage={() => undefined}
    /></I18nProvider>);
    expect(html).toContain("LSM structure");
    expect(html).not.toContain("Partition × Bucket");
    expect(html).toContain("is-pending");
  });
  test("each coordinate reports occupied levels independently of inactive files", () => {
    const wire = normalizeQuickLookAccount(target);
    const live = wire.cells.find((cell) => cell.load.leaves > 0)!;
    const empty = wire.cells.find((cell) => cell.load.leaves === 0)!;
    expect(live.nestedCount).toEqual({ kind: "level", count: 2 });
    expect(empty.nestedCount).toEqual({ kind: "level", count: 0 });
    const html = render(target);
    expect(html).toContain("2 files");
    expect(html).toContain("2 levels");
    expect(html).toContain("paimon-matrix-cell");
    expect(html).toContain("No retained bucket coordinate");
  });

  test("strict decoding rejects invented level counts and counts on folds", () => {
    for (const nestedCount of [{ kind: "level", count: -1 }, { kind: "level", count: .5 }, { kind: "level", count: 3 }, { kind: "level", count: 0 }, { kind: "unknown", count: 2 }]) {
      const invalid = structuredClone(target);
      Object.assign(invalid.cells[0], { nestedCount });
      expect(() => normalizeQuickLookAccount(invalid)).toThrow();
    }
    const folded = structuredClone(target);
    folded.cells[0].identity = null;
    expect(() => normalizeQuickLookAccount(folded)).toThrow(/exact cell/);
    const misleadingFold = structuredClone(target);
    misleadingFold.detail = "folded";
    misleadingFold.rows[0].folded = 2;
    misleadingFold.rows[0].identity = null;
    expect(() => normalizeQuickLookAccount(misleadingFold)).toThrow(/folded/);
  });

  test("source kinds are bounded and are not derived from membership", () => {
    const request = { kind: "dataFileIdentities" as const, parent: page.parent, offset: 0, limit: 100 };
    for (const kinds of [[], ["add", "add"], ["insert"], ["add", "delete", "unknown", "add"]]) {
      const wire = browserPaimonAccountPageWire(mockPaimonOverview, request) as { items: Array<Record<string, unknown>> };
      wire.items[0].manifestEntryKinds = kinds;
      expect(() => normalizePaimonAccountPage(wire, request, "browserMock")).toThrow();
    }
    const wire = browserPaimonAccountPageWire(mockPaimonOverview, request) as { items: Array<Record<string, unknown>> };
    wire.items[0].manifestEntryKinds = ["add", "delete"];
    wire.items[0].manifestEntryReferences = ["paimon-manifest-entry-test-0", "paimon-manifest-entry-test-1"];
    const normalized = normalizePaimonAccountPage(wire, request, "browserMock");
    expect(normalized.items[0]).toMatchObject({ membership: "active", manifestEntryKinds: ["add", "delete"] });
  });

  test("a target-cell drill carries the retained partition label into the bucket route", () => {
    expect(paimonQuickLookDestination(coordinate, { root: "file", file: { kind: "paimonTable", page: { page: "overview" } } }, "region=east / optional_region=NULL"))
      .toMatchObject({ kind: "route", route: { file: { page: { partitionLabel: "region=east / optional_region=NULL", bucketReference: coordinate.bucketCoordinateReference } } } });
  });

  test("file windows from another bucket never populate this bucket's LSM", () => {
    const other = target.cells.find((cell) => cell.load.leaves === 0)!.identity;
    if (other?.kind !== "paimonBucket") throw new Error("expected other retained bucket");
    const stale = { ...page, parent: { kind: "bucketCoordinate" as const, bucketCoordinateReference: other.bucketCoordinateReference } };
    expect(paimonBucketFileWindow(bucket, stale)).toBeNull();
    expect(paimonLsmLevels(bucket, stale).flatMap((level) => level.files)).toEqual([]);
    expect(render(bucket, stale)).not.toContain('class="paimon-lsm-file"');
  });

  test("a partial window keeps the complete level population and exposes pagination", () => {
    const partial = { ...page, limit: 1, items: page.items.slice(0, 1) };
    const levels = paimonLsmLevels(bucket, partial);
    expect(levels.map((level) => level.cell?.load.leaves)).toEqual([1, 1]);
    expect(levels.map((level) => level.files.length)).toEqual([1, 0]);
    const html = render(bucket, partial);
    expect(html).toContain("0 of 1 active files in this window");
    expect(html).toContain("account-chip--coverage is-bounded");
    expect(html).toContain("Next window of Data files");
    // The bucket window walks the LSM in level order (ADR-0128, Phase 12), so a
    // level with no file on screen says which side of the window its files are
    // on rather than only that they are off it.
    expect(html).toContain("files are in a later window");
  });

  test("files retain source kinds, sequence numbers and format-native identity", () => {
    const html = render(bucket);
    expect(html).toContain("Manifest kind: ADD");
    expect(html).toContain("Sequence 1–1");
    expect(html).toContain("data-browser-orc-0.orc");
    expect(html).toContain('class="quick-look-info__trigger"');
    expect(html).not.toContain("horizontal position does not imply a key range");
    expect(paimonLsmLevels(bucket, page).flatMap((level) => level.files).map((file) => file.dataFileIdentityReference))
      .toEqual(page.items.map((file) => file.dataFileIdentityReference));
  });

  test("keeps every LSM level on the Data semantic and compacts the leading summary", () => {
    expect(styles).not.toMatch(
      /\.paimon-lsm-level\[data-level="0"\][^{]*\{[^}]*semantic-metadata/,
    );
    expect(styles).toContain(
      ".paimon-lsm-file:hover, .paimon-lsm-file.is-hover { outline: 1px solid var(--semantic-data);",
    );
    expect(styles).toContain(".paimon-lsm-totals { display: flex; flex-wrap: wrap; gap: 4px 20px; padding: 6px");
  });

  test("gives every file its own bidirectional node even when a level has several files", () => {
    const account = structuredClone(bucket);
    const multi = structuredClone(page);
    const original = multi.items[0];
    const second = {
      ...structuredClone(original),
      dataFileIdentityReference: `${original.dataFileIdentityReference}-second` as never,
      fileName: `${original.fileName}.second`,
    };
    multi.items.push(second);
    multi.total = multi.items.length;
    const column = account.columns.findIndex((head) => paimonLsmLevel(head) === original.level);
    const cell = account.cells.find((candidate) => candidate.column === column)!;
    cell.identity = null;
    cell.load.leaves = 2;

    const firstIdentity = paimonLsmFileIdentity(original);
    const secondIdentity = paimonLsmFileIdentity(second);
    const firstKey = paimonLsmFileNodeKey(firstIdentity);
    const secondKey = paimonLsmFileNodeKey(secondIdentity);
    const html = render(account, multi, secondKey);

    expect(firstKey).not.toBe(secondKey);
    expect(html).toContain(`data-node="${firstKey}"`);
    expect(html).toMatch(new RegExp(
      `class="paimon-lsm-file is-hover" data-node="${secondKey}"`,
    ));
    // The heading remains the Level classification; it never borrows either
    // file node just because the two happen to share one cell.
    expect(html).toContain(`data-node="${columnNodeKey(account.columns[column])}"`);
  });

  test("validates the format-neutral head's canonical retained Level boundary", () => {
    expect(paimonLsmLevel({ ...bucket.columns[0], key: "level:-7" })).toBe(-7);
    expect(() => paimonLsmLevel({ ...bucket.columns[0], key: "level:01" }))
      .toThrow(/invalid key/);
    expect(() => paimonLsmLevel({ ...bucket.columns[0], key: "writer-level:1" }))
      .toThrow(/invalid key/);
    expect(() => paimonLsmLevel({ ...bucket.columns[0], key: "level:2147483648" }))
      .toThrow(/i32 contract/);

    const repeated = structuredClone(bucket);
    repeated.columns[1].key = repeated.columns[0].key;
    expect(() => paimonLsmLevels(repeated, page)).toThrow(/repeats exact level/);

    const unaccounted = structuredClone(page);
    unaccounted.items[0].level = 2_000_000;
    expect(() => paimonLsmLevels(bucket, unaccounted)).toThrow(/unaccounted level/);
  });
});
