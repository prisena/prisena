/**
 * Proving the Storage Browser's wire values (ADR-0235): every event and
 * receipt a port hands back is checked by its generated validator, then by
 * the bounds a JSON Schema cannot state — UTF-8 byte lengths and the receipt's
 * correlation with the request that produced it.
 *
 * The constants below mirror `workspace_browser/wire.rs`. They are structural
 * wire envelopes, not BrowserPolicy (D8) values;
 * `tests/workspace-browser-wire.test.ts` holds them to the generated schemas
 * and the Rust source, so drift fails a test rather than a reader.
 */
import type {
  BrowserCoverageScope,
  BrowserEntry,
  BrowserEvent,
  BrowserIssue,
  BrowserLayoutHint,
  BrowserName,
  BrowserReceiptOutcome,
  BrowserViewStatus,
} from "../generated/wire/types";
import { validateBrowserCommandReceipt, validateBrowserEvent } from "../generated/wire/validators";
import { freezeWire, parseWire, utf8ByteLength, validateWire, WireValidationError } from "../api/wire";

import {
  MAX_BROWSER_EVENT_BYTES, MAX_BROWSER_EVENT_ROWS, MAX_BROWSER_DISPLAY_NAME_BYTES,
  MAX_BROWSER_TEXT_BYTES, MAX_BROWSER_PIN_INTENTS, MAX_BROWSER_REFERENCE_BYTES, BROWSER_REFERENCE,
  MAX_BROWSER_FORMAT_ID_BYTES,
} from "../generated/wire/constants";
export {
  MAX_BROWSER_EVENT_BYTES, MAX_BROWSER_EVENT_ROWS, MAX_BROWSER_DISPLAY_NAME_BYTES,
  MAX_BROWSER_TEXT_BYTES, MAX_BROWSER_PIN_INTENTS, MAX_BROWSER_REFERENCE_BYTES, BROWSER_REFERENCE,
} from "../generated/wire/constants";

export interface DecodedBrowserEvent {
  readonly event: BrowserEvent;
  /** The UTF-8 length of the encoded envelope, as a segmented snapshot totals it. */
  readonly encodedBytes: number;
}

/**
 * One event from the port, proven by its generated validator and the byte
 * bounds that validator cannot state. A parsed value is measured as its
 * compact JSON encoding, which is the encoding native produced.
 */
export function decodeBrowserEvent(payload: unknown): DecodedBrowserEvent {
  const subject = "Storage Browser event";
  if (typeof payload === "string" || payload instanceof Uint8Array) {
    const encodedBytes = typeof payload === "string" ? utf8ByteLength(payload) : payload.byteLength;
    const event = parseWire(payload, validateBrowserEvent, subject, {
      maxBytes: MAX_BROWSER_EVENT_BYTES,
      check: checkBrowserEventText,
    });
    return { event: freezeWire(event), encodedBytes };
  }
  const encoded = JSON.stringify(payload);
  if (encoded === undefined) throw new WireValidationError(subject, "is not JSON");
  const encodedBytes = utf8ByteLength(encoded);
  if (encodedBytes > MAX_BROWSER_EVENT_BYTES) throw new WireValidationError(subject, "exceeds its encoded byte bound");
  const event = validateWire(payload, validateBrowserEvent, subject, { check: checkBrowserEventText });
  return { event: freezeWire(event), encodedBytes };
}

function checkBrowserEventText(event: BrowserEvent): void {
  const body = event.body;
  switch (body.kind) {
    case "snapshot": {
      const snapshot = body.snapshot;
      if (snapshot.kind === "complete") {
        snapshot.window.entries.forEach(checkEntryText);
        checkStatusText(snapshot.window.status);
      } else if (snapshot.kind === "begin") checkStatusText(snapshot.status);
      else if (snapshot.kind === "chunk") snapshot.entries.forEach(checkEntryText);
      return;
    }
    case "patch":
      body.patch.upserts.forEach(checkEntryText);
      checkStatusText(body.patch.status);
      return;
    case "status":
      checkStatusText(body.status.state);
      return;
    case "resetRequired":
      return;
  }
}

function checkEntryText(entry: BrowserEntry) {
  checkNameText(entry.name);
  if (entry.etag !== undefined) checkText(entry.etag, MAX_BROWSER_TEXT_BYTES, "ETag");
  if (entry.recognition.kind === "unavailable") checkIssueText(entry.recognition.issue);
}

function checkNameText(name: BrowserName) {
  checkText(name.display, MAX_BROWSER_DISPLAY_NAME_BYTES, "display name");
}

function checkIssueText(issue: BrowserIssue) {
  checkText(issue.message, MAX_BROWSER_TEXT_BYTES, "issue message");
}

function checkScopeText(scope: BrowserCoverageScope) {
  if (scope.kind !== "keyRange") return;
  if (scope.after) checkNameText(scope.after.name);
  if (scope.through) checkNameText(scope.through.name);
}

function checkStatusText(status: BrowserViewStatus) {
  if (status.layoutHint !== undefined) checkLayoutHint(status.layoutHint);
  if (status.root.kind === "paused") checkIssueText(status.root.issue);
  if (status.freshness.state.kind === "paused") checkIssueText(status.freshness.state.issue);
  if (status.freshness.lastCalibration) checkScopeText(status.freshness.lastCalibration.scope);
  checkScopeText(status.coverage.scope);
  const traversal = status.coverage.traversal;
  if (traversal.kind === "completedTraversal" && traversal.basis.kind === "qualified") {
    checkText(traversal.basis.profile, MAX_BROWSER_TEXT_BYTES, "qualification profile");
    checkScopeText(traversal.basis.scope);
  }
}

/** Schema owns shape/count; native and the renderer both refuse noncanonical
 * format-id order and UTF-8 byte overflow. This never changes callability. */
function checkLayoutHint(hint: BrowserLayoutHint) {
  const encoder = new TextEncoder();
  let previous: Uint8Array | undefined;
  for (const candidate of hint.formats) {
    checkText(candidate.formatId, MAX_BROWSER_FORMAT_ID_BYTES, "layout format id");
    const current = encoder.encode(candidate.formatId);
    if (previous !== undefined && !strictlyIncreasingBytes(previous, current)) {
      throw new WireValidationError("Storage Browser event", "has duplicate or unsorted layout format ids");
    }
    previous = current;
  }
}

function strictlyIncreasingBytes(left: Uint8Array, right: Uint8Array): boolean {
  for (let index = 0; index < Math.min(left.length, right.length); index += 1) {
    if (left[index] !== right[index]) return left[index] < right[index];
  }
  return left.length < right.length;
}

function checkText(value: string, maxBytes: number, what: string) {
  if (utf8ByteLength(value) > maxBytes) {
    throw new WireValidationError("Storage Browser event", `has a ${what} beyond ${maxBytes} UTF-8 bytes`);
  }
}

export type CommandKind = "observe" | "advance" | "release" | "acknowledge" | "reset";

/** The outcome each command's receipt must carry when it is not a refusal. */
const ANSWER: Record<CommandKind, BrowserReceiptOutcome["kind"]> = {
  observe: "observed",
  advance: "advanced",
  release: "released",
  acknowledge: "acknowledged",
  reset: "resetAccepted",
};

export type CommandResult =
  | { readonly kind: "receipt"; readonly outcome: BrowserReceiptOutcome }
  /** Native's unsequenced exhaustion refusal, resolved by local correlation. */
  | { readonly kind: "exhausted" }
  | { readonly kind: "failed"; readonly error: unknown };

/**
 * One receipt, correlated with the request that produced it: the echoed
 * sequence must be the one sent and the outcome must answer that command.
 * The unsequenced `sequenceExhausted` receipt carries no echo by design and
 * is matched to its invoking call instead.
 */
export function decodeBrowserReceipt(raw: unknown, requestSequence: number, kind: CommandKind): CommandResult {
  const subject = "Storage Browser receipt";
  const receipt = validateWire(raw, validateBrowserCommandReceipt, subject, {
    check: (value) => {
      if (value.kind === "sequenced" && value.outcome.kind === "refused" && value.outcome.refusal.kind === "unavailable") {
        if (utf8ByteLength(value.outcome.refusal.issue.message) > MAX_BROWSER_TEXT_BYTES) {
          throw new WireValidationError(subject, `has an issue message beyond ${MAX_BROWSER_TEXT_BYTES} UTF-8 bytes`);
        }
      }
    },
  });
  if (receipt.kind === "sequenceExhausted") return { kind: "exhausted" };
  if (receipt.requestSequence !== requestSequence) {
    throw new WireValidationError(subject, "echoes another request's sequence");
  }
  if (receipt.outcome.kind !== "refused" && receipt.outcome.kind !== ANSWER[kind]) {
    throw new WireValidationError(subject, `does not answer its ${kind} request`);
  }
  return { kind: "receipt", outcome: freezeWire(receipt.outcome) };
}
