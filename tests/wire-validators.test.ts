import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { validateWire, WireValidationError } from "../src/api/wire";
import type { ConnectionRegistrySnapshot } from "../src/generated/wire/types";
import {
  validateBrowserMockDocumentIndexV1,
  validateConnectionRegistryRuntimeProjection,
  validateDocumentBytesWindowV1,
  validateDocumentOutlineResultV1,
  validateDocumentPageResultV1,
  validateDocumentRowsHeaderV1,
  validateFormatJobResultEnvelope,
  validateOpenDocumentResultV1,
  validateQueryRunResultHeaderV3,
  validateQuickLookAccount,
  validateQuickLookSeedV1,
  validateRegistryReplacementResponse,
  validateRunEvidenceRecordV1,
  type WireValidator,
} from "../src/generated/wire/validators";

/**
 * The generated validators (ADR-0155 decision 6) against what the real Worker
 * wrote: every recorded payload under `test-data/mock/documents/` is an
 * instance of its Rust type, and a payload one field or one item away from it
 * is not. The schemas come from `bun run wire:write`; nothing here restates
 * one.
 */

const ROOT = new URL("../test-data/mock/documents/", import.meta.url);
const SCHEMAS = new URL("../schemas/", import.meta.url);
const VALIDATORS = new URL("../src/generated/wire/validators.ts", import.meta.url);

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonObject = { [key: string]: Json };

function json(url: URL): JsonObject {
  return JSON.parse(readFileSync(url, "utf8")) as JsonObject;
}

/** The JSON header of one recorded frame: `[u32 length][header][Arrow IPC]`. */
function frameHeader(url: URL): JsonObject {
  const bytes = new Uint8Array(readFileSync(url));
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  return JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + length))) as JsonObject;
}

function accepts<T>(validator: WireValidator<T>, value: unknown, what: string): void {
  if (!validator(value)) throw new Error(`${what}: ${JSON.stringify(validator.errors?.[0])}`);
}

function refusal<T>(validator: WireValidator<T>, value: unknown) {
  expect(validator(value)).toBe(false);
  const issue = validator.errors?.[0];
  if (!issue) throw new Error("A refusal names its first issue");
  return issue;
}

/** Every Quick Look seed an Inspection Document value embeds. */
function quickLookSeeds(value: Json, found: Json[] = []): Json[] {
  if (Array.isArray(value)) value.forEach((item) => quickLookSeeds(item, found));
  else if (value !== null && typeof value === "object") {
    if (value.type === "custom" && value.kind === "parquet.quick-look") found.push(value.payload ?? null);
    Object.values(value).forEach((item) => quickLookSeeds(item, found));
  }
  return found;
}

const plugins = readdirSync(ROOT, { withFileTypes: true })
  .filter((entry) => entry.isDirectory()).map((entry) => entry.name).sort();
const recorded = (plugin: string, name: string) => new URL(`${plugin}/${name}`, ROOT);
const parquetOpen = () => json(recorded("parquet", "open.json"));

describe("the recorded Worker payloads are instances of their Rust types", () => {
  test("parquet: the supplemental captured-copy Open Document", () => {
    accepts(validateOpenDocumentResultV1, json(recorded("parquet", "captured-copy-open.json")),
      "parquet/captured-copy-open.json");
  });

  test("records the document plugins the Browser Mock replays", () => {
    expect(plugins).toEqual(["avro", "csv", "delta", "duckdb", "hudi", "iceberg", "orc", "paimon", "parquet"]);
  });

  for (const plugin of plugins) {
    test(`${plugin}: the index, the Open, every projection and every frame header`, () => {
      const index = json(recorded(plugin, "index.json"));
      accepts(validateBrowserMockDocumentIndexV1, index, `${plugin}/index.json`);
      if (!validateBrowserMockDocumentIndexV1(index)) return;
      const open = json(recorded(plugin, index.open));
      accepts(validateOpenDocumentResultV1, open, `${plugin}/${index.open}`);
      const seeds = quickLookSeeds(open);
      for (const projection of index.projections) {
        const value = json(recorded(plugin, projection.file));
        if (projection.functionId === "parquet.quick-look") {
          accepts(validateQuickLookAccount, value, `${plugin}/${projection.file}`);
        } else if (value.schemaVersion === "prisena-document-outline-v1") {
          accepts(validateDocumentOutlineResultV1, value, `${plugin}/${projection.file}`);
        } else if (value.schemaVersion === "prisena-document-bytes-v1") {
          accepts(validateDocumentBytesWindowV1, value, `${plugin}/${projection.file}`);
        } else {
          accepts(validateDocumentPageResultV1, value, `${plugin}/${projection.file}`);
          seeds.push(...quickLookSeeds(value));
        }
      }
      for (const rows of index.rows) {
        accepts(validateDocumentRowsHeaderV1, frameHeader(recorded(plugin, rows.file)), `${plugin}/${rows.file}`);
      }
      if (index.query !== null) {
        // Each recorded Run as a claim receives it: its Results frame's
        // header, its framed-result envelope and every line of its segment.
        for (const run of [index.query.collect, index.query.off]) {
          accepts(validateQueryRunResultHeaderV3, frameHeader(recorded(plugin, run.file)), `${plugin}/${run.file}`);
          accepts(validateFormatJobResultEnvelope, json(recorded(plugin, run.envelope)), `${plugin}/${run.envelope}`);
          const lines = readFileSync(recorded(plugin, run.evidence), "utf8").split("\n");
          expect(lines.at(-1)).toBe("");
          for (const [index, line] of lines.slice(0, -1).entries()) {
            accepts(validateRunEvidenceRecordV1, JSON.parse(line), `${plugin}/${run.evidence} line ${index}`);
          }
        }
      }
      for (const seed of seeds) accepts(validateQuickLookSeedV1, seed, `${plugin} Quick Look seed`);
      expect(seeds.length > 0).toBe(plugin === "parquet");
    });
  }
});

describe("a payload one field or one item away from its Rust type is refused", () => {
  test("registry replies preserve the nonempty S3 bucket bound inside protocol-qualified roots", () => {
    const registry = (bucket: string): ConnectionRegistrySnapshot => ({
      documentRevision: 1,
      connectionDeletionTombstoneCount: 0,
      credentialCleanupTombstoneCount: 0,
      connections: [{
        connectionId: "connection.s3", connectionRevision: "revision.s3", displayName: "S3",
        presentationOrder: 0, credentialBindingId: "binding.s3",
        credentialSource: { kind: "anonymous" }, availability: "unchecked",
        access: { protocol: "s3", config: {
          endpoint: { kind: "awsRegional", region: "us-east-1" },
          addressing: "pathStyle", transport: "httpsSystemTrust",
        } },
      }],
      mountedRoots: [{
        mountId: "mount.s3", connectionId: "connection.s3", displayName: "Warehouse",
        root: { protocol: "s3", config: {
          bucket, prefix: "", regionBinding: { kind: "connectionDefault" },
        } },
      }],
    });
    accepts(validateConnectionRegistryRuntimeProjection,
      { status: "ready", registry: registry("warehouse") }, "S3 registry runtime");
    accepts(validateRegistryReplacementResponse,
      { changed: true, registry: registry("warehouse") }, "S3 registry replacement");
    refusal(validateConnectionRegistryRuntimeProjection,
      { status: "ready", registry: registry("") });
    refusal(validateRegistryReplacementResponse,
      { changed: true, registry: registry("") });
  });

  test("an undeclared field, at the root or nested", () => {
    expect(refusal(validateOpenDocumentResultV1, { ...parquetOpen(), extra: 1 }))
      .toMatchObject({ instancePath: "", keyword: "additionalProperties", params: { additionalProperty: "extra" } });
    const open = parquetOpen();
    (open.overview as JsonObject).rowCount = 2;
    expect(refusal(validateOpenDocumentResultV1, open))
      .toMatchObject({ instancePath: "/overview", keyword: "additionalProperties", params: { additionalProperty: "rowCount" } });
    const header = frameHeader(recorded("parquet", "query-run.bin"));
    (header.coverage as JsonObject).sampled = true;
    expect(refusal(validateQueryRunResultHeaderV3, header))
      .toMatchObject({ instancePath: "/coverage", keyword: "additionalProperties" });
    const index = json(recorded("csv", "index.json"));
    (index.projections as JsonObject[])[0]!.checksum = "x";
    expect(refusal(validateBrowserMockDocumentIndexV1, index))
      .toMatchObject({ instancePath: "/projections/0", keyword: "additionalProperties" });
  });

  test("a missing field or a wrong schema version", () => {
    const open = parquetOpen();
    delete open.document;
    expect(refusal(validateOpenDocumentResultV1, open)).toMatchObject({ keyword: "required", params: { missingProperty: "document" } });
    expect(refusal(validateOpenDocumentResultV1, { ...parquetOpen(), schemaVersion: "prisena-open-document-v2" }))
      .toMatchObject({ instancePath: "/schemaVersion", keyword: "const" });
  });

  test("a string, a list or a count over its bound", () => {
    const title = parquetOpen();
    (title.document as JsonObject).title = "t".repeat(257);
    expect(refusal(validateOpenDocumentResultV1, title))
      .toMatchObject({ instancePath: "/document/title", keyword: "maxLength", params: { limit: 256 } });
    const warnings = parquetOpen();
    (warnings.overview as JsonObject).warnings = Array.from({ length: 65 }, () => "w");
    expect(refusal(validateOpenDocumentResultV1, warnings))
      .toMatchObject({ instancePath: "/overview/warnings", keyword: "maxItems", params: { limit: 64 } });
    const size = parquetOpen();
    (size.overview as JsonObject).fileSize = Number.MAX_SAFE_INTEGER + 1;
    expect(refusal(validateOpenDocumentResultV1, size))
      .toMatchObject({ instancePath: "/overview/fileSize", keyword: "maximum", params: { limit: Number.MAX_SAFE_INTEGER } });
    const rows = frameHeader(recorded("csv", "rows-001.bin"));
    rows.limit = 101;
    expect(refusal(validateDocumentRowsHeaderV1, rows)).toMatchObject({ instancePath: "/limit", keyword: "maximum" });
    const query = frameHeader(recorded("parquet", "query-run.bin"));
    (query.coverage as JsonObject).retainedRows = 100_001;
    expect(refusal(validateQueryRunResultHeaderV3, query))
      .toMatchObject({ instancePath: "/coverage/retainedRows", keyword: "maximum", params: { limit: 100_000 } });
  });

  test("a string length is counted in UTF-16 code units, as `String.length` counts it", () => {
    const astral = parquetOpen();
    // 129 astral characters: 129 code points, 258 code units.
    (astral.document as JsonObject).title = "😀".repeat(129);
    expect(refusal(validateOpenDocumentResultV1, astral)).toMatchObject({ keyword: "maxLength" });
  });
});

describe("the generated validators", () => {
  test("an observer reentering a validator cannot replace the original refusal", () => {
    const malformed = { ...parquetOpen(), extra: 1 };
    expect(validateOpenDocumentResultV1(malformed)).toBe(false);
    const originalIssue = structuredClone(validateOpenDocumentResultV1.errors?.[0] ?? null);
    let observed = 0;
    let tick = 0;
    try {
      validateWire(malformed, validateOpenDocumentResultV1, "Open", {}, {
        stage: "pluginValidate",
        context: {
          operation: "open", now: () => ++tick,
          log: {
            record() {
              observed += 1;
              expect(validateOpenDocumentResultV1(parquetOpen())).toBe(true);
              return true;
            },
          },
        },
      });
      throw new Error("Expected the original malformed payload to be refused");
    } catch (error) {
      expect(error).toBeInstanceOf(WireValidationError);
      expect((error as WireValidationError).issue).toEqual(originalIssue);
    }
    expect(observed).toBe(1);
  });

  test("cover every output root and compile nothing at runtime", () => {
    const outputs = readdirSync(SCHEMAS).filter((name) => name.endsWith(".schema.json"))
      .map((name) => json(new URL(name, SCHEMAS)))
      .filter((schema) => schema["x-prisena-direction"] === "output")
      .map((schema) => String(schema.title)).sort();
    const code = readFileSync(VALIDATORS, "utf8");
    const exported = [...code.matchAll(/^export const validate(\w+) = /gm)].map((match) => match[1]!).sort();
    expect(exported).toEqual(outputs);
    expect(code).not.toMatch(/\bnew Function\b|\beval\(|\brequire\(/);
    expect(code.startsWith("// @generated by scripts/generate-types.ts")).toBe(true);
  });
});
