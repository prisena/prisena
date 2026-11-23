import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { decodeBrowserEvent } from "../src/workbench/storageBrowserWire";
import { validateBrowserIssue } from "../src/generated/wire/validators";
import { complete, entry, event, patch, status, statusEvent, withNavigation } from "./workspace-browser-fixtures";
import type { BrowserLayoutHint, BrowserViewStatus } from "../src/generated/wire/types";
import { MAX_BROWSER_CANDIDATES, MAX_BROWSER_FORMAT_ID_BYTES } from "../src/generated/wire/constants";
import {
  BROWSER_REFERENCE,
  MAX_BROWSER_DISPLAY_NAME_BYTES,
  MAX_BROWSER_EVENT_BYTES,
  MAX_BROWSER_EVENT_ROWS,
  MAX_BROWSER_PIN_INTENTS,
  MAX_BROWSER_REFERENCE_BYTES,
  MAX_BROWSER_TEXT_BYTES,
} from "../src/workbench/storageBrowserWire";

type Schema = { readonly definitions: Record<string, { readonly properties?: Record<string, Record<string, unknown>> } & Record<string, unknown>> }
  & Record<string, unknown>;

function schema(name: string): Schema {
  return JSON.parse(readFileSync(new URL(`../schemas/${name}.schema.json`, import.meta.url), "utf8")) as Schema;
}

const WIRE_RS = readFileSync(new URL("../crates/prisena-core/src/workspace_browser/wire.rs", import.meta.url), "utf8");

/** A `wire.rs` constant written as a product of integer literals, such as `8 * 1024 * 1024`. */
function rustConstant(name: string): number {
  const match = WIRE_RS.match(new RegExp(`pub const ${name}: usize = ([0-9_ *]+);`));
  if (!match) throw new Error(`wire.rs no longer defines ${name} as a literal product`);
  return match[1].split("*").reduce((product, factor) => product * Number(factor.trim().replaceAll("_", "")), 1);
}

describe("generated Storage Browser v2 wire bounds (CR-1)", () => {
  test("match the Rust constants they are generated from", () => {
    expect(MAX_BROWSER_EVENT_BYTES).toBe(rustConstant("MAX_BROWSER_EVENT_BYTES"));
    expect(MAX_BROWSER_EVENT_ROWS).toBe(rustConstant("MAX_BROWSER_EVENT_ROWS"));
    expect(MAX_BROWSER_DISPLAY_NAME_BYTES).toBe(rustConstant("MAX_BROWSER_DISPLAY_NAME_BYTES"));
    expect(MAX_BROWSER_TEXT_BYTES).toBe(rustConstant("MAX_BROWSER_TEXT_BYTES"));
    expect(MAX_BROWSER_PIN_INTENTS).toBe(rustConstant("MAX_BROWSER_PIN_INTENTS"));
    expect(MAX_BROWSER_REFERENCE_BYTES).toBe(rustConstant("MAX_BROWSER_REFERENCE_BYTES"));
  });

  test("match the generated schemas that state the same bounds", () => {
    const event = schema("browser-event");
    const definitions = event.definitions;
    expect(definitions.BrowserSnapshotWindow.properties!.entries.maxItems).toBe(MAX_BROWSER_EVENT_ROWS);
    expect(definitions.BrowserPatch.properties!.upserts.maxItems).toBe(MAX_BROWSER_EVENT_ROWS);
    expect(definitions.BrowserName.properties!.display.maxLength).toBe(MAX_BROWSER_DISPLAY_NAME_BYTES);
    expect(definitions.BrowserIssue.properties!.message.maxLength).toBe(MAX_BROWSER_TEXT_BYTES);
    expect(definitions.BrowserEntry.properties!.etag.maxLength).toBe(MAX_BROWSER_TEXT_BYTES);
    expect(definitions.BrowserLeaseId.maxLength).toBe(MAX_BROWSER_REFERENCE_BYTES);
    expect((event.properties as Record<string, { maximum: number }>).sequence.maximum).toBe(Number.MAX_SAFE_INTEGER);
    const observe = schema("browser-observe-request");
    expect(observe.definitions.BrowserPins.properties!.selected.maxItems).toBe(MAX_BROWSER_PIN_INTENTS);
    expect(observe.definitions.BrowserPins.properties!.expanded.maxItems).toBe(MAX_BROWSER_PIN_INTENTS);
    expect((observe.properties as Record<string, { maximum: number }>).windowRows.maximum).toBe(MAX_BROWSER_EVENT_ROWS);
  });

  test("accept exactly the references the schema's pattern and length accept", () => {
    expect(BROWSER_REFERENCE.test("a".repeat(MAX_BROWSER_REFERENCE_BYTES))).toBe(true);
    expect(BROWSER_REFERENCE.test("a".repeat(MAX_BROWSER_REFERENCE_BYTES + 1))).toBe(false);
    for (const bad of ["", "a/b", "中", "a\n"]) expect(BROWSER_REFERENCE.test(bad)).toBe(false);
  });
});

test("CR-1 constants are exported through Rust schema metadata", () => {
  const constants = schema("browser-event")["x-prisena-constants"] as Record<string, unknown>;
  expect(constants.BROWSER_WIRE_VERSION).toBe(2);
  expect(constants.MAX_BROWSER_EVENT_BYTES).toBe(MAX_BROWSER_EVENT_BYTES);
  expect(constants.MAX_BROWSER_DISPLAY_NAME_BYTES).toBe(MAX_BROWSER_DISPLAY_NAME_BYTES);
  expect(constants.REFERENCE_PATTERN).toBe(schema("browser-event").definitions.BrowserLeaseId.pattern);
  expect(JSON.stringify(schema("browser-event"))).not.toContain('"expectedIdentity"');
});

test("CR-7 decodes the two closed HDFS file layout kinds and matching issues", () => {
  for (const kind of ["file", "unsupported", "hdfsErasureCoded", "hdfsEncryptionZone"] as const) {
    const row = { ...entry("file-1", "oracle.parquet"), kind };
    const value = event("lease-1", 1, 1, complete([row], status()));
    expect(decodeBrowserEvent(value).event).toEqual(value);
  }
  for (const code of ["hdfsErasureCoded", "hdfsEncryptionZone"] as const) {
    expect(validateBrowserIssue({ code, recovery: "terminal", message: code })).toBe(true);
  }
  expect(validateBrowserIssue({ code: "hdfsOtherLayout", recovery: "terminal", message: "Unknown" })).toBe(false);
});


test("CR-3 Local polling causes stay a closed generated wire enum", () => {
  const causes = schema("browser-event").definitions.BrowserQualificationReason.enum;
  expect(causes).toEqual([
    "machineListingUnavailable", "directoryBucketNotQualified", "rsaHostKeyNotQualified",
    "compatibleEndpointConsistencyUnknown", "tlsListingNotQualified",
    "localNetworkVolumePolling", "localWatchUnavailablePolling",
  ]);
  for (const reason of ["localNetworkVolumePolling", "localWatchUnavailablePolling"] as const) {
    const base = status();
    const qualified = withNavigation(base, { qualification: { ...base.navigation.qualification, reason } });
    const valid = event("lease-1", 1, 1, complete([], qualified));
    expect(decodeBrowserEvent(valid).event).toEqual(valid);
    const invalid: unknown = { ...valid, body: { kind: "snapshot", snapshot: { kind: "complete", window: {
      entries: [], status: { ...qualified, navigation: { ...qualified.navigation, qualification: {
        ...qualified.navigation.qualification, reason: `${reason}/provider-handle`,
      } } },
    } } } };
    expect(() => decodeBrowserEvent(invalid)).toThrow();
  }
});

describe("CR-5 passive layout hint wire", () => {
  function layoutHint(ids: readonly string[]): BrowserLayoutHint {
    const [first, ...rest] = ids;
    if (first === undefined) throw new Error("positive layout fixture needs one format");
    return { formats: [
      { formatId: first, callability: "unsupported" },
      ...rest.map((formatId) => ({ formatId, callability: "unsupported" as const })),
    ] };
  }

  function carriers(state: BrowserViewStatus) {
    return [
      event("lease-1", 1, 1, complete([], state)),
      event("lease-1", 1, 2, patch(1, { order: [] }, state)),
      event("lease-1", 1, 3, statusEvent({ epoch: 1, sequence: 2 }, state)),
      event("lease-1", 2, 1, { kind: "snapshot", snapshot: {
        kind: "begin", snapshotId: "snapshot-1", totalRows: 1,
        totalEncodedBytes: 1, chunks: 1, status: state,
      } }),
    ];
  }

  test("generates optional shape and bounds from Rust", () => {
    const definitions = schema("browser-event").definitions;
    expect(definitions.BrowserViewStatus.required).not.toContain("layoutHint");
    expect(definitions.BrowserLayoutHint.properties!.formats.minItems).toBe(1);
    expect(definitions.BrowserLayoutHint.properties!.formats.maxItems).toBe(MAX_BROWSER_CANDIDATES);
    expect(MAX_BROWSER_FORMAT_ID_BYTES).toBe(rustConstant("MAX_BROWSER_FORMAT_ID_BYTES"));
    expect(definitions.BrowserFormatCandidate.properties!.formatId.maxLength).toBe(MAX_BROWSER_FORMAT_ID_BYTES);
  });

  test("keeps absence unchanged and carries native hints on every status envelope", () => {
    for (const value of carriers(status())) expect(decodeBrowserEvent(value).event).toEqual(value);
    const hint = layoutHint(["delta", "iceberg"]);
    for (const value of carriers(status({ layoutHint: hint }))) {
      expect(decodeBrowserEvent(value).event).toEqual(value);
    }
  });

  test("refuses duplicate ids even with different callability, and refuses unsorted ids", () => {
    const invalid: BrowserLayoutHint[] = [layoutHint(["delta", "delta"]), layoutHint(["iceberg", "delta"]), {
      formats: [{ formatId: "delta", callability: "supported" }, { formatId: "delta", callability: "unsupported" }],
    }];
    for (const hint of invalid) {
      for (const value of carriers(status({ layoutHint: hint }))) {
        expect(() => decodeBrowserEvent(value)).toThrow();
      }
    }
  });

  test("uses UTF-8 order and byte bounds, including supplementary characters", () => {
    for (const ids of [["\ue000", "\u{10000}"], ["中".repeat(42)], ["a".repeat(MAX_BROWSER_FORMAT_ID_BYTES)]]) {
      const value = event("lease-1", 1, 1, complete([], status({ layoutHint: layoutHint(ids) })));
      expect(decodeBrowserEvent(value).event).toEqual(value);
    }
    for (const ids of [["\u{10000}", "\ue000"], ["中".repeat(43)], [""]]) {
      const value = event("lease-1", 1, 1, complete([], status({ layoutHint: layoutHint(ids) })));
      expect(() => decodeBrowserEvent(value)).toThrow();
    }
  });

  test("requires a positive bounded list without added authority fields", () => {
    const full = Array.from({ length: MAX_BROWSER_CANDIDATES }, (_, i) => `format-${String(i).padStart(2, "0")}`);
    const value = event("lease-1", 1, 1, complete([], status({ layoutHint: layoutHint(full) })));
    expect(decodeBrowserEvent(value).event).toEqual(value);
    for (const hint of [{ formats: [] }, layoutHint([...full, "zzz"]), { ...layoutHint(["delta"]), open: true }]) {
      const invalid: unknown = { ...value, body: { kind: "snapshot", snapshot: { kind: "complete", window: {
        entries: [], status: { ...status(), layoutHint: hint },
      } } } };
      expect(() => decodeBrowserEvent(invalid)).toThrow();
    }
  });
});
