import { AccountAction } from "./AccountAction";
import { AccountCard } from "./AccountCard";
import type { AccountCoverage } from "./accountEvidence";
import { Spinner } from "./Spinner";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";

/**
 * One bounded window of a retained artifact's exact bytes.
 *
 * Extracted from Paimon once Iceberg needed the same account (ADR-0082 admits a
 * shared presentation mechanic after two formats prove the seam). What is shared
 * is the mechanic and nothing else: the decision whether bytes are text, the
 * coverage a byte window declares, and the choice between a JSON viewer and a
 * literal payload. Every word on the card arrives already translated in `copy`,
 * because "Manifest occurrence" and "Retained value" are domain nouns and a
 * shared module that named them would be naming one format's evidence for all.
 */

export interface RetainedValuePresentation {
  encoding: "utf8" | "base64";
  value: string;
  byteLength: number;
}

/**
 * Presents the exact retained bytes as readable text only when strict UTF-8
 * decoding succeeds and the value contains no binary control characters.
 * Everything else remains Base64, so presentation never guesses a format.
 */
export function projectRetainedValuePresentation(
  bytesBase64: string,
): RetainedValuePresentation {
  try {
    const binary = atob(bytesBase64);
    const bytes = Uint8Array.from(
      binary,
      (character) => character.charCodeAt(0),
    );
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    if (!/[\u0000-\u0008\u000B\u000C\u000E-\u001F]/u.test(text)) {
      return { encoding: "utf8", value: text, byteLength: bytes.length };
    }
    return { encoding: "base64", value: bytesBase64, byteLength: bytes.length };
  } catch {
    return { encoding: "base64", value: bytesBase64, byteLength: 0 };
  }
}

/** The retained bytes a caller holds, as the source declared them. */
export interface RetainedValueBytes {
  /** Media type or artifact kind, exactly as the account recorded it. */
  kind: string;
  bytesBase64: string;
  /** Where this window starts inside the stored extent. */
  offset: number;
  /** The stored extent's own length. */
  total: number;
}

/** Every word this card states, already translated by the format that owns it. */
export interface RetainedValueCopy {
  title: string;
  /** The subject line under the title — normally evidence plus window. */
  question: string;
  ariaLabel: string;
  loading: string;
  retry: string;
  /** Stated when nothing arrived and the read reported no reason of its own. */
  unavailable: string;
}

export function RetainedValueCard({
  id,
  copy,
  bytes,
  pending = false,
  error = null,
  onRetry,
}: {
  id: string;
  copy: RetainedValueCopy;
  bytes: RetainedValueBytes | null;
  pending?: boolean;
  error?: string | null;
  onRetry?(): void;
}) {
  const payload = bytes ? projectRetainedValuePresentation(bytes.bytesBase64) : null;
  // The coverage chip already carries the reason in words; the live region only
  // keeps the state announced for a reader who is not looking at the header
  // when it changes.
  const state = pending
    ? (
        <span className="loading-label" role="status" aria-busy="true">
          <Spinner /> {copy.loading}
        </span>
      )
    : error
      ? <span className="visually-hidden" role="alert">{error}</span>
      : null;
  const retry = !pending && onRetry
    ? <AccountAction kind="retry" label={copy.retry} onInvoke={onRetry} />
    : null;

  return (
    <AccountCard
      id={id}
      className="is-wide"
      icon="evidence"
      tone="file"
      title={copy.title}
      bodyKind="raw"
      question={copy.question}
      coverage={retainedValueCoverage(bytes, payload, pending, error, copy.unavailable)}
      provenance="sourceArtifact"
      actions={state || retry ? <>{state}{retry}</> : undefined}
    >
      {bytes && payload
        ? (
            payload.encoding === "utf8" && bytes.kind.toLowerCase().includes("json")
              ? (
                  <ReadonlyJsonCodeViewer
                    value={payload.value}
                    ariaLabel={copy.ariaLabel}
                    compact
                  />
                )
              : (
                  <pre className="retained-payload" aria-label={copy.ariaLabel}>
                    {payload.value}
                  </pre>
                )
          )
        : undefined}
    </AccountCard>
  );
}

/**
 * What a byte window declares. A window that reaches the stored extent's end is
 * a settled sample rather than a truncated one, and nothing at all is a read in
 * flight or a read that failed — never an empty sample, which would state that
 * the artifact holds no bytes.
 */
export function retainedValueCoverage(
  bytes: RetainedValueBytes | null,
  payload: RetainedValuePresentation | null,
  pending: boolean,
  error: string | null,
  unavailable: string,
): AccountCoverage {
  if (bytes) {
    const sampled = payload?.byteLength ?? 0;
    return {
      kind: "sample",
      sampledBytes: sampled,
      totalBytes: bytes.total,
      truncated: bytes.offset + sampled < bytes.total,
    };
  }
  if (pending) return { kind: "pending" };
  return { kind: "unavailable", reason: error ?? unavailable };
}
