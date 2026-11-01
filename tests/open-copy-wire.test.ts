import { describe, expect, test } from "bun:test";
import Ajv, { type AnySchemaObject } from "ajv";
import { readFileSync } from "node:fs";
import type { BrowserSourceRequest, RemoteRootFileOpen } from "../src/generated/wire/types";
import {
  validateFormatJobEvent,
  validateOpenCopyFailureCode,
  validateWorkspaceRootSummary,
  validateSourceAcceptance,
  validateFormatJobReceipt,
  validateSessionPresentationResponse,
} from "../src/generated/wire/validators";
import { queryJobReading } from "../src/api/queryOperation";

const schema = (name: string): AnySchemaObject => JSON.parse(readFileSync(
  new URL(`../schemas/${name}.schema.json`, import.meta.url), "utf8",
)) as AnySchemaObject;
const rootSchema = schema("workspace-root-summary");
const requestSchema = schema("browser-source-request");
const failureSchema = schema("open-copy-failure-code");
const limitSchema = requestSchema.definitions.BrowserSourceCopy.properties.limitBytes as {
  type: string; format: string; minimum: number; maximum: number;
};
const limit = limitSchema.maximum;
// Input roots have generated TS types but no standalone output validator.
// Exercise the exported input schema here; native validates requests itself.
const ajv = new Ajv({ strict: true });
ajv.addFormat("uint64", true);
ajv.addKeyword("x-prisena-direction");
const validateRequest = ajv.compile(requestSchema);

const root = (fileOpen: RemoteRootFileOpen) => ({
  kind: "remoteDirectory",
  rootId: "root-1",
  displayName: "Exports",
  displayPath: "sftp://server.test:22/exports",
  remote: {
    mountId: "mount-1", connectionId: "connection-1", connectionName: "Server",
    connectionRevision: "revision-1", transport: "sshPinnedHostKey", fileOpen,
  },
});
const request = {
  operationKey: "parquet.open.v1", openRequestId: "open-copy-1",
  selection: {
    kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId: "file-1",
  },
} as const satisfies BrowserSourceRequest;

describe("Open Copy WebView wire (WP12f0, ADR-0242 item 9)", () => {
  test("the generated Root validator admits all fileOpen shapes and bounds the copy cap", () => {
    for (const fileOpen of [
      { kind: "direct" }, { kind: "copy", limitBytes: 1 },
      { kind: "copy", limitBytes: limit }, { kind: "none" },
    ] as const) expect(validateWorkspaceRootSummary(root(fileOpen))).toBe(true);
    for (const invalid of [0, -1, 1.5, limit + 1, Number.MAX_SAFE_INTEGER + 1, "512", null]) {
      expect(validateWorkspaceRootSummary({ ...root({ kind: "none" }), remote: {
        ...root({ kind: "none" }).remote, fileOpen: { kind: "copy", limitBytes: invalid },
      } })).toBe(false);
    }
    const base = root({ kind: "none" });
    for (const fileOpen of [
      undefined, { kind: "copy" }, { kind: "unknown" },
      { kind: "direct", limitBytes: limit },
      { kind: "copy", limitBytes: limit, descriptor: 7 },
    ]) expect(validateWorkspaceRootSummary({ ...base, remote: { ...base.remote, fileOpen } })).toBe(false);
    const copy = rootSchema.definitions.RemoteRootFileOpen.oneOf.find(
      (variant: AnySchemaObject) => variant.properties.kind.enum[0] === "copy",
    ) as AnySchemaObject;
    for (const keyword of ["type", "format", "minimum", "maximum"] as const) {
      expect(copy.properties.limitBytes[keyword]).toEqual(limitSchema[keyword]);
    }
  });

  test("copy consent is optional, closed and bounded in the Rust input schema", () => {
    expect(validateRequest(request)).toBe(true);
    const consent = { ...request, copy: { limitBytes: limit } } satisfies BrowserSourceRequest;
    expect(validateRequest(consent)).toBe(true);
    for (const copy of [
      null, {}, { limitBytes: 0 }, { limitBytes: -1 }, { limitBytes: 1.5 },
      { limitBytes: limit + 1 }, { limitBytes: Number.MAX_SAFE_INTEGER + 1 },
      { limitBytes: limit, path: "/private/copy" },
    ]) expect(validateRequest({ ...request, copy })).toBe(false);
  });

  test("copyingSource is nonterminal progress with exact decimal byte counters", () => {
    const progress = {
      kind: "progress", jobId: "job-1", state: "copyingSource", completed: "0", total: String(limit),
    };
    expect(validateFormatJobEvent(progress)).toBe(true);
    for (const invalid of [
      { ...progress, state: "copyingUnknown" }, { ...progress, completed: 1 },
      { ...progress, completed: "-1" }, { ...progress, total: "1.5" },
    ]) expect(validateFormatJobEvent(invalid)).toBe(false);
    expect(queryJobReading({ state: "copyingSource" })).toBeNull();
    expect(queryJobReading({ state: "running" })?.state).toBe("running");
  });

  test("all exported Open Copy failure codes are accepted as bounded Job failures", () => {
    // Rust's test compares this exact enum with CaptureFailureCode::ALL.
    for (const code of failureSchema.enum as string[]) {
      expect(code.length).toBeLessThanOrEqual(96);
      expect(/^[\x20-\x7e]+$/.test(code)).toBe(true);
      expect(validateOpenCopyFailureCode(code)).toBe(true);
      expect(validateFormatJobEvent({ kind: "failed", jobId: "job-1", code, subject: "capturedCopy" })).toBe(true);
    }
    expect(validateOpenCopyFailureCode("connectionChanged")).toBe(true);
    expect(validateOpenCopyFailureCode("vaultCanceled")).toBe(true);
    for (const code of ["unknown", "copy\nfailed", "凭证", "x".repeat(97)]) {
      expect(validateOpenCopyFailureCode(code)).toBe(false);
    }
    // Plugin Job codes keep their open vocabulary and existing 96-byte ASCII bound.
    expect(validateFormatJobEvent({ kind: "failed", jobId: "job-1", code: "pluginSpecificFailure" })).toBe(true);
    expect(validateFormatJobEvent({ kind: "failed", jobId: "job-1", code: "x".repeat(96) })).toBe(true);
    for (const code of ["", "x".repeat(97), "失败", "bad\ncode"]) {
      expect(validateFormatJobEvent({ kind: "failed", jobId: "job-1", code })).toBe(false);
    }
  });
  test("typed acceptance distinguishes a fresh Opening from a focused Session, with closed copy facts", () => {
    const access = { kind: "capturedCopy", protocol: "sftp", sizeBytes: 7, contentRevision: `sha256:${"a".repeat(64)}`, lengthBasis: "exact" };
    const attachment = { sessionHandle: "session-1", sourceReference: "source-1", worker: { workerGroupId: "g", entryReference: "entry-1", epochReference: "epoch-1" }, sourceAccess: access };
    const opening = { kind: "opening", sourceReference: "source-2", openRequestId: "copy-again", sourceAccess: { kind: "capturedCopy", protocol: "ftps", limitBytes: limit } };
    expect(validateSourceAcceptance(opening)).toBe(true);
    expect(validateSourceAcceptance({ ...opening, sourceAccess: { kind: "direct" } })).toBe(true);
    expect(validateSourceAcceptance({ kind: "focusSession", attachment })).toBe(true);
    expect(validateFormatJobReceipt({ disposition: "claimed", attachment })).toBe(true);
    expect(validateSessionPresentationResponse({ state: "live", sourceReference: "source-1", worker: attachment.worker, sourceAccess: access, fileReferences: 1, runReferences: 0 })).toBe(true);
    for (const sourceAccess of [
      { ...access, protocol: "ftp" }, { ...access, sizeBytes: -1 }, { ...access, sizeBytes: limit + 1 },
      { ...access, sizeBytes: 1.5 }, { ...access, contentRevision: "etag-0123456789ab" },
      { ...access, lengthBasis: "unknown" }, { ...access, descriptor: 3 }, { ...access, path: "/private/copy" },
    ]) expect(validateSourceAcceptance({ kind: "focusSession", attachment: { ...attachment, sourceAccess } })).toBe(false);
    for (const value of ["source-1", { kind: "opening", sourceReference: "source-1" }, { ...opening, sourceAccess: { kind: "capturedCopy", protocol: "sftp", limitBytes: limit + 1 } }]) {
      expect(validateSourceAcceptance(value)).toBe(false);
    }
  });

});
