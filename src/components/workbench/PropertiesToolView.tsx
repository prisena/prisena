import { capturedCopyAccessKey } from "../../workbench/sourceAccessPresentation";
import type { ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { InspectionSessionBinding, TargetKind } from "../../types";
import { cx } from "../../shared/classNames";
import { ProvenanceChip } from "../primitives/AccountCard";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { runPropertiesOf } from "../run/runProperties";
import { runOrdinalName } from "../../workbench/runDisplayName";
import { inspectorBusyMessageKey } from "./inspectorBusyLabels";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import {
  projectActiveTabTools,
  type ActivePageBlock,
  type ActiveRunPropertiesContext,
} from "./activeTabTools";
import {
  DEFAULT_PROVENANCE,
  PropertiesList,
  type PropertiesFact,
  type PropertiesGroup,
} from "./PropertiesList";
import { useFormatCapabilities } from "../../formats/frontend";
import { targetKindLabelKey } from "../../formats/frontend/targetPresentation";
import { documentDetailText, documentEvidenceValue, documentValueText } from "../document/documentValues";
import { blockProvenance, documentBlockTitle, documentBlockVisual, kindRepeatsTitle } from "../document/DocumentRenderer";
import { boundIcon, cardVisual } from "../document/documentIcons";
import type { Formatters } from "../../format";

type Translate = ReturnType<typeof useI18n>["t"];

/** A page below the file that names no icon of its own is drawn as a page. */
const SUBJECT_VISUAL = { icon: "page", tone: "page" } as const;


/** One block's caveats: prose under the list, never squeezed into a row. */
interface PropertiesNote {
  readonly key: string;
  readonly title: string;
  readonly items: readonly string[];
}

/**
 * The Properties Tool View (ADR-0158, formerly the File Tool of ADR-0156):
 * the properties of what the Tab's page shows, read-only.
 *
 * Every page leaves its own facts about its subject to this Tool rather than
 * drawing them (`properties` blocks): the landing page the file's — for a
 * Parquet file its Source, Format, Storage, Encoding and indexes, Open account
 * and the Open Attempt's caveats — and a Row Group, Column Chunk, Page or
 * schema field page its own. The Tool states the routed page's under one
 * subject line: the subject's emblem, kind and name, and only what nothing
 * else on screen says — how it is reached when that is remote, a provenance
 * other than the decoder's own, and a read in flight (ADR-0175). Where it
 * sits is the breadcrumb's, and the file's path and Revision are its Source
 * facts. Where a page states none of its own — a listing, a picture, the
 * Query or Revision root — it states the file's, under the file's name.
 *
 * The groups are one list balanced across the Tool's width (ADR-0158): each
 * group is its own listing in its level's colour, a gap apart from the one
 * above it, the list is packed into as many columns as fit, and every column
 * ends within a row or two of the others. Docked in a side bar it is one
 * column, where the Tool reads like an Inspector.
 */
export function PropertiesToolView() {
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const tools = session ? projectActiveTabTools(session, formatCapabilities) : null;

  // On a Run Tab the subject is the Run (ADR-0182 decision 3).
  if (session && tools?.activeTabKind === "run") {
    return <RunPropertiesView session={session} context={tools.properties} />;
  }

  if (!session || tools?.activeTabKind !== "file") {
    return (
      <div
        className="properties-tool-view is-empty"
        role="status"
        aria-label={t("propertiesTool.ariaLabel")}
      >
        <strong>{t("propertiesTool.emptyTitle")}</strong>
        <p>{t("propertiesTool.emptyMessage")}</p>
      </div>
    );
  }

  const overview = session.document.overview;
  const properties = tools.properties;
  const targetIcon = targetKindIcon(session.tab.targetKind);
  // The subject: the file on its landing page and wherever a page states no
  // properties of its own, else the routed page's own subject, drawn as its
  // page names itself.
  const subjectVisual = properties.isFile
    ? { icon: targetIcon, tone: TARGET_IDENTITY_TONE }
    : cardVisual(properties.icon, SUBJECT_VISUAL);
  const subjectKind = properties.isFile
    ? fileKindLabel(session.tab.targetKind, t)
    : properties.pageKind ?? t("document.pageKind");
  const subjectName = properties.isFile ? overview.sourceName : properties.title;
  const remoteAccess = overview.sourceAccess?.kind === "remote" ? overview.sourceAccess : null;
  const copyAccess = capturedCopyAccessKey(overview.sourceAccess);
  const { groups, notes } = propertiesOf(properties.blocks, properties.pageId, targetIcon, t, formats);
  // A provenance every group shares is said once, on the subject line
  // (ADR-0158); where they differ, each group's head says its own. The
  // decoder's own reading is the default and, as on the page, goes unsaid
  // (ADR-0175).
  const provenances = new Set(groups.map((group) => group.provenance));
  const shared = provenances.size === 1 ? groups[0]!.provenance : null;
  const statedShared = shared !== null && shared !== DEFAULT_PROVENANCE ? shared : null;
  const status = copyAccess !== null || remoteAccess !== null || statedShared !== null || session.ui.busy !== null;

  return (
    <div className="properties-tool-view" role="region" aria-label={t("propertiesTool.ariaLabel")}>
      <header className={cx("properties-tool__identity", `is-${subjectVisual.tone}`)}>
        <span className="properties-tool__emblem" aria-hidden="true">
          <WorkbenchIcon name={subjectVisual.icon} />
        </span>
        {!kindRepeatsTitle(subjectKind, subjectName) && <span className="eyebrow">{subjectKind}</span>}
        <h2 className="properties-tool__name" title={subjectName}>{subjectName}</h2>
        {status && (
          <span className="properties-tool__status">
            {copyAccess && <Tag tone="neutral">{t(copyAccess)}</Tag>}
            {remoteAccess && (
              <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
                {remoteAccess.httpWarning ? t("source.httpCleartext") : t("source.remoteGuarded")}
              </Tag>
            )}
            {statedShared !== null && <ProvenanceChip provenance={statedShared} />}
            {/* A read in flight; a ready Session is the rest state and says nothing. */}
            {session.ui.busy !== null && <Tag tone="neutral">{t(inspectorBusyMessageKey(session.ui.busy))}</Tag>}
          </span>
        )}
      </header>

      {/* A Session error is a read state, and the grammar already has a surface
        * for one — the same live region a card's failed reading announces
        * itself in. It is an announcement rather than a group because nothing
        * about it is a declared evidence scope. */}
      {session.ui.error && (
        <div className="evidence-warnings is-standalone" role="alert">
          {session.ui.error}
        </div>
      )}

      {properties.pending
        // The page's own state announces its read; this only says why the
        // list is not here yet.
        ? <p className="properties-tool__none">{t("propertiesTool.pending")}</p>
        : groups.length === 0 && notes.length === 0
        ? <p className="properties-tool__none">{t("propertiesTool.noFacts")}</p>
        : (
          <>
            {groups.length > 0 && <PropertiesList groups={groups} shared={shared} />}
            <PropertiesNotes notes={notes} />
          </>
        )}
    </div>
  );
}


/**
 * The Properties of a Run Tab (ADR-0182 decision 3): its subject is the Run,
 * named as its Tab names it, and its groups the Run's own facts its page does
 * not state (`runPropertiesOf`). A remote source's access tag stays on the
 * subject line, as it does for a file, so a cleartext read is said where the
 * subject is. The list is the same on every view of the page and never
 * follows a selection.
 */
function RunPropertiesView({ session, context }: {
  session: InspectionSessionBinding;
  context: ActiveRunPropertiesContext;
}) {
  const { t, formats } = useI18n();
  const { groups, notes, access } = runPropertiesOf(context, session, t, formats);
  const provenances = new Set(groups.map((group) => group.provenance));
  const shared = provenances.size === 1 ? groups[0]!.provenance : null;
  const statedShared = shared !== null && shared !== DEFAULT_PROVENANCE ? shared : null;
  const name = runOrdinalName(context.execution.displayOrdinal, t);
  const remote = access?.kind === "remote" ? access : null;
  const copyAccess = capturedCopyAccessKey(access ?? undefined);
  return (
    <div className="properties-tool-view" role="region" aria-label={t("propertiesTool.runAriaLabel", { name })}>
      <header className="properties-tool__identity is-run">
        <span className="properties-tool__emblem" aria-hidden="true">
          <WorkbenchIcon name="run" />
        </span>
        <h2 className="properties-tool__name" title={context.execution.runId}>{name}</h2>
        {(copyAccess !== null || remote !== null || statedShared !== null) && (
          <span className="properties-tool__status">
            {copyAccess && <Tag tone="neutral">{t(copyAccess)}</Tag>}
            {remote && (
              <Tag tone={remote.httpWarning ? "warning" : "accent"}>
                {remote.httpWarning ? t("source.httpCleartext") : t("source.remoteGuarded")}
              </Tag>
            )}
            {statedShared !== null && <ProvenanceChip provenance={statedShared} />}
          </span>
        )}
      </header>
      <PropertiesList groups={groups} shared={shared} />
      <PropertiesNotes notes={notes} />
    </div>
  );
}

/** Caveats are prose: under the list, across its width, wrapping. */
function PropertiesNotes({ notes }: { notes: readonly PropertiesNote[] }): ReactNode {
  const { t } = useI18n();
  if (notes.length === 0) return null;
  return (
    <ul className="properties-tool__notes" aria-label={t("propertiesTool.caveats")}>
      {notes.map((note) => (
        <li key={note.key} className="properties-tool__note">
          <span className="properties-tool__note-title">{note.title}</span>
          <ul className="properties-tool__note-items">
            {note.items.map((item, index) => <li key={index}>{item}</li>)}
          </ul>
        </li>
      ))}
    </ul>
  );
}

/**
 * The Tool's blocks as groups and notes: facts as themselves, labels as one
 * fact of chips, caveats as notes. The decoder admits only these three kinds
 * to the Properties Tool, so there is no other.
 */
function propertiesOf(
  blocks: readonly ActivePageBlock[],
  pageId: string,
  targetIcon: WorkbenchIconName,
  t: Translate,
  formats: Formatters,
): { readonly groups: readonly PropertiesGroup[]; readonly notes: readonly PropertiesNote[] } {
  const groups: PropertiesGroup[] = [];
  const notes: PropertiesNote[] = [];
  for (const { index, block } of blocks) {
    const key = `${pageId}/${index}`;
    const visual = documentBlockVisual(block, targetIcon);
    const group = {
      key,
      title: documentBlockTitle(block, t),
      icon: visual.icon,
      tone: visual.tone,
      provenance: blockProvenance(block, DEFAULT_PROVENANCE),
    };
    switch (block.type) {
      case "keyValues":
        groups.push({
          ...group,
          facts: block.rows.map((row): PropertiesFact => {
            const icon = boundIcon(row.icon);
            const detail = documentDetailText(row, formats);
            return {
              term: row.label,
              value: documentEvidenceValue(row.value, t, formats),
              text: documentValueText(row.value, t, formats),
              ...(icon === null ? {} : { icon }),
              ...(row.rank === undefined ? {} : { rank: row.rank }),
              ...(detail === undefined ? {} : { detail }),
            };
          }),
        });
        break;
      case "badges": {
        const labels = block.items.map((item) => item.label);
        groups.push({
          ...group,
          facts: [{ term: t("document.blockBadges"), value: { kind: "chips", values: labels }, text: labels.join(", ") }],
        });
        break;
      }
      case "warnings":
        notes.push({
          key,
          title: block.scope === undefined ? t("document.blockWarnings") : t("propertiesTool.caveatsOf", { scope: block.scope }),
          items: block.items,
        });
        break;
      default:
        break;
    }
  }
  return { groups, notes };
}

/** What a target is called: its plugin manifest's `open.label`, else its bare kind. */
function fileKindLabel(targetKind: TargetKind, t: (key: MessageKey) => string): string {
  const label = targetKindLabelKey(targetKind);
  return label === null ? t("propertiesTool.kind") : t(label);
}

/**
 * The tone a target's own identity carries — the same split the source heading
 * already draws. A Session's identity is its source, whatever its format.
 *
 * Exported for the Revision page, which names the same subject on the same
 * split (ADR-0109).
 */
export const TARGET_IDENTITY_TONE: OverviewDetailTone = "file";
