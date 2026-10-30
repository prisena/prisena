import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { decodeBrowserEvent } from "../src/workbench/storageBrowserWire";
import { complete, event, status, withNavigation } from "./workspace-browser-fixtures";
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
