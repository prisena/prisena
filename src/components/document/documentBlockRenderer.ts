import type { ReactNode } from "react";
import type { DocumentLinkTarget, DocumentOperationRef, DocumentRowsWindow } from "../../types";

/**
 * What a renderer of one `custom` block kind receives (ADR-0155 decision 5).
 *
 * A `custom` block is the Document model's escape hatch: a plugin whose view
 * the other blocks cannot express publishes one, and its frontend module
 * declares the renderer for the kind (`<formatId>.<name>`), so a producer
 * draws only its own payloads. The renderer keeps its own UI state as React
 * state; it reads only through the Session's scoped runtime, whose Host
 * authority checks still apply, and it adds no Workbench state or action.
 */
export interface DocumentBlockRenderInput {
  /** The block's own payload, bounded by the model and otherwise unchecked. */
  readonly payload: unknown;
  /** Stable while its page is shown: the Session, page and block position. */
  readonly blockKey: string;
  /** Whether the Session can still read; a lost Session keeps what it delivered. */
  readonly live: boolean;
  /** One retained projection of one of the producer's own Functions, as private JSON. */
  project(operation: DocumentOperationRef): Promise<unknown>;
  /** One Arrow window of one of the producer's own live reads. */
  rows(operation: DocumentOperationRef, offset: number, limit: number): Promise<DocumentRowsWindow>;
  /** Follow a link as the page's own links do; performs the same reads they would. */
  openLink(target: DocumentLinkTarget, label: string): void;
}

export type DocumentBlockRenderer = (input: DocumentBlockRenderInput) => ReactNode;

const CUSTOM_KIND = /^[a-z][a-z0-9]*\.[a-zA-Z0-9.-]{1,62}$/;

/**
 * Check one plugin's renderers at registration: every kind is namespaced by
 * the plugin's own format, so two plugins never draw each other's payloads.
 */
export function validateBlockRenderers(
  formatId: string,
  renderers: Readonly<Record<string, DocumentBlockRenderer>>,
): void {
  for (const [kind, renderer] of Object.entries(renderers)) {
    if (!CUSTOM_KIND.test(kind) || !kind.startsWith(`${formatId}.`)) {
      throw new Error(`Document block kind ${kind} must be namespaced as ${formatId}.<name>`);
    }
    if (typeof renderer !== "function") throw new Error(`Document block kind ${kind} has no renderer`);
  }
}
