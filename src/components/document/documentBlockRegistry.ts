import type { ReactNode } from "react";

/**
 * Renderers for Inspection Document `custom` blocks, by block kind.
 *
 * A `custom` block is the Document model's escape hatch: a plugin whose view
 * the other blocks cannot express publishes one, and a frontend module
 * registers the renderer for its kind. A kind is namespaced by its format
 * (`<formatId>.<name>`) so two plugins never draw each other's payloads, and
 * a kind is registered once; a Workbench without a renderer for a kind shows
 * an explained placeholder instead of the payload, never a failure.
 */
export interface DocumentBlockRenderInput {
  /** The block's own payload, bounded by the model and otherwise unchecked. */
  readonly payload: unknown;
  /** The block's key on its page, stable while the page is shown. */
  readonly blockKey: string;
}

export type DocumentBlockRenderer = (input: DocumentBlockRenderInput) => ReactNode;

const renderers = new Map<string, DocumentBlockRenderer>();
const CUSTOM_KIND = /^[a-z][a-z0-9]*\.[a-zA-Z0-9.-]{1,62}$/;

/**
 * Register the renderer of one custom block kind; returns its removal.
 * Registering a kind twice, or an unnamespaced kind, is a build defect.
 */
export function registerDocumentBlockRenderer(kind: string, renderer: DocumentBlockRenderer): () => void {
  if (!CUSTOM_KIND.test(kind)) {
    throw new Error(`Document block kind ${kind} must be namespaced as <formatId>.<name>`);
  }
  if (renderers.has(kind)) throw new Error(`Document block kind ${kind} already has a renderer`);
  renderers.set(kind, renderer);
  return () => {
    if (renderers.get(kind) === renderer) renderers.delete(kind);
  };
}

export function documentBlockRenderer(kind: string): DocumentBlockRenderer | null {
  return renderers.get(kind) ?? null;
}
