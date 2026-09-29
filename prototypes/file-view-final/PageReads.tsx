// PROTOTYPE / THROWAWAY. The Workbench's reads beside a page's own (round
// six): Query under Preview data, then File details. The Worker declares a
// page's reads (Preview data, and Introspect on a physical Page); these two
// are the Workbench's. Every file Tab has a Query page (the `{ root: "query" }`
// route, a single-file read-only SQL query), which the prototype does not
// have, so its Query is inert. File details shows the File tool, wherever the
// reader docked it (the Tool Dock's `view.reveal`).
//
// The prototype portals both into the page's reads group, or into a group of
// its own on a page whose Worker declares no reads; the stylesheet orders
// them as Preview data, Query, File details, Introspect, in at most two rows.
// Production would draw them with the page's reads, not by DOM lookup.
import { useLayoutEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import type { WorkbenchViewId } from "../../src/workbenchLayout";

type Host =
  | { readonly kind: "group"; readonly element: HTMLElement }
  | { readonly kind: "bar"; readonly element: HTMLElement };

/** Where the reads go on the page on screen, as pages come and go. */
function useReadsHost(): Host | null {
  const [host, setHost] = useState<Host | null>(null);
  useLayoutEffect(() => {
    const find = () => {
      const bar = document.querySelector<HTMLElement>(".fvf-page .account-page__identity");
      const group = bar?.querySelector<HTMLElement>(".document-page-actions:not(.fvf-reads-own)") ?? null;
      const next: Host | null = group !== null ? { kind: "group", element: group }
        : bar !== null && bar !== undefined ? { kind: "bar", element: bar } : null;
      setHost((current) => (current?.element === next?.element && current?.kind === next?.kind ? current : next));
    };
    find();
    const observer = new MutationObserver(find);
    observer.observe(document.querySelector(".fvd-root") ?? document.body, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, []);
  return host;
}

export function PageReads({ reveal }: { reveal(view: WorkbenchViewId): void }) {
  const host = useReadsHost();
  if (host === null) return null;
  const reads: ReactNode = (
    <>
      <button type="button" className="document-page-action is-data fvf-read fvf-read-query"
        title="Open this file's Query page: a read-only SQL query over the file. The prototype has no Query page."
        aria-description="Open this file's Query page">
        <WorkbenchIcon name="query" />
        <span>Query</span>
      </button>
      <button type="button" className="document-page-action is-file fvf-read fvf-read-file"
        title="Show the File tool: the file's source, format, storage, encodings and Open account"
        aria-description="Show the File tool"
        onClick={() => reveal("evidence")}>
        <WorkbenchIcon name="evidence" />
        <span>File details</span>
      </button>
    </>
  );
  return host.kind === "group"
    ? createPortal(reads, host.element)
    : createPortal(
      <div className="account-page__actions">
        <span className="document-page-actions fvf-reads-own" role="group" aria-label="Reads of this page">{reads}</span>
      </div>,
      host.element,
    );
}
