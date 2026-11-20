import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { isRemoteLiveSource } from "../../workbench/sourceAccessPresentation";
import { documentPageBytesBlock, type ResolvedDocumentPage } from "../../formats/frontend/documentModel";
import type { DocumentOperationClass } from "../../formats/frontend/types";
import {
  DETACHED_PRESENTATION_MEMORY,
  scopePresentationMemory,
} from "../../shared/presentationMemory";
import type { DocumentSessionView } from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { DocumentBytesBrowser } from "./DocumentBytes";
import {
  DetailReadCard,
  PAGE_VISUAL,
  UnprojectedPageCard,
  blockProvenance,
  documentBlockTitle,
  type DocumentPageActions,
} from "./DocumentRenderer";
import { cardVisual } from "./documentIcons";
import { DocumentValueView } from "./documentValues";
import { useDocumentWorkbenchReads } from "./documentWorkbenchReads";

const blockKeys = new WeakMap<object, number>();
let lastBlockKey = 0;

/** One key per delivered block: the windows a browser holds are its block's. */
function blockKey(block: object): string {
  let key = blockKeys.get(block);
  if (key === undefined) {
    lastBlockKey += 1;
    key = lastBlockKey;
    blockKeys.set(block, key);
  }
  return `bytes:${key}`;
}

/**
 * A page's Bytes page (ADR-0178): the page's `bytes` block browsed whole, an
 * instrument that fills the page as the Query editor does, its selection
 * read in the Selected bytes Tool. It follows its page: a page not projected
 * yet, or whose detail read has not brought its bytes, is an account page
 * that says so, with that read's card in the browser's place, as the page
 * itself does (ADR-0160).
 */
export function DocumentBytesPage({ view, page: resolved, landing, actions, readCost }: {
  view: DocumentSessionView;
  page: ResolvedDocumentPage;
  landing: boolean;
  actions: DocumentPageActions;
  /** What projecting the page costs, by the producer's directory; null when it states none. */
  readCost: DocumentOperationClass | null;
}) {
  const { t } = useI18n();
  const overview = view.overview;
  const workbench = useDocumentWorkbenchReads();
  const pageVisual = cardVisual(resolved.icon, PAGE_VISUAL);
  const page = resolved.page;
  const block = page === null ? undefined : documentPageBytesBlock(page);
  const subject = landing ? overview.sourceName : resolved.title;
  const tags = page?.tags ?? [];
  // The facts the page's own subject bar states after its name, such as a
  // Page's kind after its mark.
  const badges = tags.length === 0 ? undefined : (
    <span className="document-page-tags">
      {tags.map((tag, index) => <DocumentValueView key={index} value={tag} />)}
    </span>
  );
  if (block !== undefined) {
    return (
      <DocumentBytesBrowser
        key={blockKey(block)}
        id="document-bytes"
        title={documentBlockTitle(block, t)}
        subject={subject}
        tone={pageVisual.tone}
        badges={badges}
        block={block}
        provenance={blockProvenance(block, "sourceArtifact")}
        reads={{
          ...(actions.bytes === undefined ? {} : { read: actions.bytes }),
          ...(actions.canRead === undefined ? {} : { canRead: actions.canRead }),
          ...(actions.waitFor === undefined ? {} : { waitFor: actions.waitFor }),
        }}
        memory={scopePresentationMemory(actions.memory ?? DETACHED_PRESENTATION_MEMORY, "workbench")}
        places={actions.bytesPlace}
        selectionPort={actions.bytesSelection}
        showSelectedBytes={workbench?.showSelectedBytes ?? null}
      />
    );
  }
  const identity = (
    <AccountSubjectBar
      icon="bytes"
      tone={pageVisual.tone}
      kind={t("document.bytesPage")}
      name={subject}
      badges={badges}
    />
  );
  const accounts: ReactNode[] = [];
  if (page === null) {
    accounts.push(
      <UnprojectedPageCard key="unprojected" resolved={resolved} readCost={readCost} actions={actions}
        pageIcon={pageVisual.icon} />,
    );
  } else if (page.detail !== undefined) {
    accounts.push(
      <DetailReadCard key="detail" operation={page.detail} state={resolved.state} actions={actions}
        pageIcon={pageVisual.icon} remote={isRemoteLiveSource(overview.sourceAccess)} />,
    );
  } else {
    accounts.push(
      <AccountCard key="none" id="document-bytes-none" icon="pageData" tone="data"
        title={t("document.bytesPage")} bodyKind="none"
        coverage={{ kind: "notApplicable", reason: t("document.bytesNone") }} />,
    );
  }
  return (
    <AccountGridPage className="document-page document-bytes-page" identity={identity}>
      {accounts}
    </AccountGridPage>
  );
}
