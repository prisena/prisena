import { createContext, useContext, type ReactNode } from "react";

/**
 * The Workbench's own reads beside a page's (ADR-0156): Query, where the Tab
 * can query its file, Physical entries for the page's physical blocks, and
 * Properties, which shows the Properties Tool
 * (ADR-0158). A plugin's document never states them — they are the
 * Workbench's, the same on every page — so the route that owns navigation and
 * the Dock hands them to the renderer here. Outside such a host (a test, a Tool, a detached renderer) a
 * page offers only its own reads.
 */
export interface DocumentWorkbenchReads {
  /** Opens the Tab's Query page; `null` where the Tab cannot query its file now. */
  readonly openQuery: (() => void) | null;
  /** Shows the Properties Tool wherever the reader docked it; `null` without a Dock. */
  readonly showProperties: (() => void) | null;
  /** Shows this page's retained physical blocks without reading the source. */
  readonly showPhysicalEntries?: (() => void) | null;
}

const DocumentWorkbenchReadsContext = createContext<DocumentWorkbenchReads | null>(null);

export function DocumentWorkbenchReadsScope({ reads, children }: {
  reads: DocumentWorkbenchReads;
  children: ReactNode;
}) {
  return (
    <DocumentWorkbenchReadsContext.Provider value={reads}>
      {children}
    </DocumentWorkbenchReadsContext.Provider>
  );
}

export function useDocumentWorkbenchReads(): DocumentWorkbenchReads | null {
  return useContext(DocumentWorkbenchReadsContext);
}
