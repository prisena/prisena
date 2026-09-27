import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { recordingsUnder, recordingViolations, type BuiltFile } from "../scripts/check-dist-assets";

/**
 * The production-bundle rule of ADR-0155 P6: the Browser Mock's recordings
 * are served by the development server only. `bun run build:bundle` and the
 * selected-frontend audit run this check on real build outputs; these tests
 * pin what it refuses without building.
 */

const text = (value: string) => new TextEncoder().encode(value);
const recordings = recordingsUnder();

function built(path: string, bytes: Uint8Array = text("export {};")): BuiltFile {
  return { path, bytes };
}

describe("the build-output recording check", () => {
  test("reads the checked-in recordings", () => {
    const names = recordings.map((recording) => recording.name);
    expect(names).toContain("open.json");
    expect(names).toContain("index.json");
    expect(names).toContain("query-run.bin");
    expect(names.some((name) => /^projection-\d{3}\.json$/.test(name))).toBe(true);
    expect(names.some((name) => /^rows-\d{3}\.bin$/.test(name))).toBe(true);
  });

  test("admits an application bundle", () => {
    expect(recordingViolations([
      built("index.html", text("<script type=module src=/assets/index-Ab12.js></script>")),
      built("assets/index-BubobIsT.js"),
      built("assets/index-Cc_a9cLS.css", text("body{}")),
      built("assets/codicon-BUuQoTP9.ttf", new Uint8Array([0, 1, 0, 0])),
    ], recordings)).toEqual([]);
  });

  test("refuses a recording by its hashed name, its bytes, a binary asset or the dev path", () => {
    expect(recordingViolations([built("assets/open-D3adB33f.json")], recordings))
      .toEqual(["assets/open-D3adB33f.json is named like the recording open.json"]);
    expect(recordingViolations([built("assets/projection-001-x_Y-9.json")], recordings))
      .toEqual(["assets/projection-001-x_Y-9.json is named like the recording projection-001.json"]);
    expect(recordingViolations([built("assets/rows-000-abc.bin")], recordings)).toEqual([
      "assets/rows-000-abc.bin is a binary recording file",
      "assets/rows-000-abc.bin is named like the recording rows-000.bin",
    ]);
    expect(recordingViolations([built("assets/anything.bin")], recordings))
      .toEqual(["assets/anything.bin is a binary recording file"]);
    const copied = new Uint8Array(readFileSync(new URL("../test-data/mock/documents/csv/open.json", import.meta.url)));
    expect(recordingViolations([built("assets/data.txt", copied)], recordings))
      .toEqual(["assets/data.txt holds the bytes of the recording open.json"]);
    expect(recordingViolations([built("assets/index-a.js", text('fetch("/__prisena-mock/documents/csv/open.json")'))], recordings))
      .toEqual(["assets/index-a.js names the recordings' path __prisena-mock"]);
    expect(recordingViolations([built("assets/index-a.js", text('new URL("../../test-data/mock/x", import.meta.url)'))], recordings))
      .toEqual(["assets/index-a.js names the recordings' path test-data/mock"]);
  });
});
