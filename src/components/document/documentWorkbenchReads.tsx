import { createContext, useContext, type ReactNode } from "react";
import { measureUiAction } from "../../performance/uiActionPerformance";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";

/**
 * The Workbench's own reads beside a page's (ADR-0156): Query, where the Tab
 * can query its file, Physical entries for the page's physical blocks,
 * Properties, which shows the Properties Tool (ADR-0158), and on a page's
 * Bytes page the Selected bytes Tool (ADR-0178). A plugin's document never
 * states them — they are the Workbench's, the same on every page — so the
 * route that owns navigation and the Dock hands them to the renderer here.
 * Outside such a host (a test, a Tool, a detached renderer) a page offers
 * only its own reads.
 */
export interface DocumentWorkbenchReads {
  /** Opens the Tab's Query page; `null` where the Tab cannot query its file now. */
  readonly openQuery: (() => void) | null;
  /** Shows the Properties Tool wherever the reader docked it; `null` without a Dock. */
  readonly showProperties: (() => void) | null;
  /** Shows this page's retained physical blocks without reading the source. */
  readonly showPhysicalEntries?: (() => void) | null;
  /**
   * Opens this page's Bytes page, its `bytes` block whole (ADR-0178);
   * `null` on the view itself or where the Tab cannot move.
   */
  readonly openBytes?: (() => void) | null;
  /** Shows the Selected bytes Tool wherever the reader docked it; `null` without a Dock. */
  readonly showSelectedBytes?: (() => void) | null;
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

/**
 * One of the Workbench's reads beside a page's own (ADR-0156): drawn as the
 * page's reads are — a button in the bar's row, its icon in the tone of
 * what it reads — and named by the verb it shows, with where it leads as its
 * description.
 */
export function WorkbenchPageRead({ tone, icon, label, description, onActivate }: {
  tone: "data" | OverviewDetailTone;
  icon: WorkbenchIconName;
  label: string;
  description: string;
  onActivate: () => void;
}) {
  return (
    <button type="button" className={`document-page-action is-${tone}`} title={description}
      aria-description={description} onClick={(event) => measureUiAction("document",event.nativeEvent,onActivate)}>
      <WorkbenchIcon name={icon} />
      <span className="document-page-action__label">{label}</span>
    </button>
  );
}
