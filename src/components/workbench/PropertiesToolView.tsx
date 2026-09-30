import { useRef, type CSSProperties, type ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { TargetKind } from "../../types";
import { cx } from "../../shared/classNames";
import { useObservedSize } from "../../shared/useObservedSize";
import { ProvenanceChip } from "../primitives/AccountCard";
import { DrillLink } from "../primitives/DrillLink";
import { EvidenceValueView, evidenceShareWords } from "../primitives/StructureLedger";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import type { AccountProvenance } from "../primitives/accountEvidence";
import { evidenceMagnitude, type EvidenceRow } from "../primitives/structureEvidence";
import { inspectorBusyMessageKey } from "./inspectorBusyLabels";
import {
  useWorkbenchActions,
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { projectActiveTabTools, type ActivePageBlock } from "./activeTabTools";
import { lostSessionAllowsRoute } from "./SessionRoute";
import { balanceLattice, latticeColumnCount, type LatticeSegment } from "./propertiesLattice";
import { useFormatCapabilities } from "../../formats/frontend";
import { targetKindLabelKey } from "../../formats/frontend/targetPresentation";
import { documentDetailText, documentEvidenceValue, documentValueText } from "../document/documentValues";
import { blockProvenance, documentBlockTitle, documentBlockVisual } from "../document/DocumentRenderer";
import { boundIcon } from "../document/documentIcons";
import type { Formatters } from "../../format";

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * The narrowest a column of the list may be, and the gap between columns —
 * the sheet's `--properties-column-gap`, `--space-4`. A column is never wider
 * than 1.6 times the narrowest, so a term stays within reach of its reading.
 */
const COLUMN_MINIMUM = 280;
const COLUMN_GAP = 16;

/** One fact of a group: a ledger row, with its reading in words for its tooltip. */
interface PropertiesFact extends EvidenceRow {
  readonly text: string;
  /** The row's own detail line, where it states one. */
  readonly detail?: string;
}

/** One block's facts under its title, in the colour of the level it describes. */
interface PropertiesGroup {
  readonly key: string;
  readonly title: string;
  readonly icon: WorkbenchIconName;
  readonly tone: OverviewDetailTone;
  readonly provenance: AccountProvenance;
  readonly facts: readonly PropertiesFact[];
}

/** One block's caveats: prose under the list, never squeezed into a row. */
interface PropertiesNote {
  readonly key: string;
  readonly title: string;
  readonly items: readonly string[];
}

/**
 * The Properties Tool View (ADR-0158, formerly the File Tool of ADR-0156):
 * the open file's properties, read-only.
 *
 * The landing page's `file` blocks are stated here and nowhere else — for a
 * Parquet file its Source, Format, Storage, Encoding and indexes, Open account
 * and the Open Attempt's caveats — under one subject line: the file's name,
 * where it lives, the Revision the Session is bound to (the way into the
 * Revision page, ADR-0109), how it is reached and the Session's state. They
 * are the Session's facts rather than the routed page's, so the Tool states
 * them on every route of the Tab.
 *
 * The groups are one list balanced across the Tool's width (ADR-0158): each
 * group is drawn as a listing in its level's colour, the list is packed into
 * as many columns as fit, and every column ends within a row or two of the
 * others. Docked in a side bar it is one column, where the Tool reads like an
 * Inspector.
 */
export function PropertiesToolView() {
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const workspaceActions = useWorkbenchActions();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const tools = session ? projectActiveTabTools(session, formatCapabilities) : null;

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
  const icon = targetKindIcon(session.tab.targetKind);
  const tone = TARGET_IDENTITY_TONE;
  const remoteAccess = overview.sourceAccess?.kind === "remote" ? overview.sourceAccess : null;
  const stateLabel = sessionStateLabel(session.ui.busy, t);
  // The hash is the way to the Revision page (ADR-0109). It stays a span
  // where there is nowhere to go: on that page itself, which names the hash
  // rather than printing it as an address, and for a lost Session, which
  // admits no route.
  const lost = session.tab.presentation.state === "lost";
  const revision = { root: "revision" } as const;
  const openRevision = session.route.root === "revision" || (lost && !lostSessionAllowsRoute(session.tab.kind, revision))
    ? null
    : () => workspaceActions.navigate(session.tab.tabId, revision);
  const { groups, notes } = propertiesOf(tools.properties.blocks, tools.properties.landingPageId, icon, t, formats);
  // A provenance every group shares is said once, on the subject line
  // (ADR-0158); where they differ, each group's head says its own.
  const provenances = new Set(groups.map((group) => group.provenance));
  const shared = provenances.size === 1 ? groups[0]!.provenance : null;

  return (
    <div className="properties-tool-view" role="region" aria-label={t("propertiesTool.ariaLabel")}>
      <header className={cx("properties-tool__identity", `is-${tone}`)}>
        <span className="properties-tool__emblem" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="eyebrow">{fileKindLabel(session.tab.targetKind, t)}</span>
        <strong className="properties-tool__name">{overview.sourceName}</strong>
        <span className="properties-tool__path" title={overview.sourcePath}>{overview.sourcePath}</span>
        {openRevision ? (
          <DrillLink className="properties-tool__revision" aria-label={t("source.openRevision")} onClick={openRevision}>
            {overview.sourceRevision}
          </DrillLink>
        ) : (
          <span className="properties-tool__revision">{overview.sourceRevision}</span>
        )}
        <span className="properties-tool__status">
          {remoteAccess && (
            <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
              {remoteAccess.httpWarning ? t("source.httpCleartext") : t("source.remoteGuarded")}
            </Tag>
          )}
          {shared !== null && <ProvenanceChip provenance={shared} />}
          <Tag tone={session.ui.busy === null ? "positive" : "neutral"}>{stateLabel}</Tag>
        </span>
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

      {groups.length === 0 && notes.length === 0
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
 * The groups as one list, balanced over as many columns as the Tool's width
 * holds (`propertiesLattice.ts`).
 *
 * Every head and every fact is one row of one grid, and each column, each
 * group and each group's facts lay their rows on that grid (`subgrid`). So a
 * row is as tall in every column: a reading that must wrap — an identifier is
 * never clipped — makes its row taller across the list, and the columns
 * still end together. A row's band is keyed by the grid's row rather than the
 * group's, so the bands run straight across the list; only their colour
 * changes where a column holds another group.
 */
function PropertiesList({ groups, shared }: {
  groups: readonly PropertiesGroup[];
  shared: AccountProvenance | null;
}): ReactNode {
  const { t } = useI18n();
  const measured = useRef<HTMLDivElement>(null);
  const { width } = useObservedSize(measured);
  const columns = latticeColumnCount(width, COLUMN_MINIMUM, COLUMN_GAP);
  const packed = balanceLattice(groups, columns);
  const rows = packed.reduce((most, column) => Math.max(
    most,
    column.reduce((height, segment) => height + 1 + segment.facts.length, 0),
  ), 1);
  const lattice = {
    "--properties-columns": String(packed.length),
    "--properties-rows": String(rows),
  } as CSSProperties;
  return (
    <div ref={measured} className="properties-tool__list" style={lattice}>
      {packed.map((column, index) => (
        <div key={index} className="properties-tool__column">
          {column.map((segment) => (
            <PropertiesSegment
              key={`${segment.group.key}/${segment.continued ? "continued" : "head"}`}
              segment={segment}
              shared={shared}
              continuedLabel={t("propertiesTool.continued")}
            />
          ))}
        </div>
      ))}
    </div>
  );
}

/**
 * One group's stretch of a column: its head, then its facts there. A group
 * carried on from the column before draws its head again, marked continued;
 * that head is for the eye, so it is hidden from assistive technology, which
 * reads the list in order and has just read the group's first facts.
 */
function PropertiesSegment({ segment, shared, continuedLabel }: {
  segment: LatticeSegment<PropertiesGroup>;
  shared: AccountProvenance | null;
  continuedLabel: string;
}): ReactNode {
  const { group, continued, row } = segment;
  const span = { gridRow: `span ${1 + segment.facts.length}` };
  const head = (
    <div className="properties-tool__head" aria-hidden={continued ? true : undefined}>
      <span className="properties-tool__icon" aria-hidden="true">
        <WorkbenchIcon name={group.icon} />
      </span>
      <span className="properties-tool__title">{group.title}</span>
      {continued && <span className="properties-tool__continued">{continuedLabel}</span>}
      {/* A group is its block's rows, always whole, so its coverage draws no
        * chip (ADR-0157); its provenance is on its head only where the groups'
        * differ. */}
      {!continued && shared === null && <ProvenanceChip provenance={group.provenance} />}
    </div>
  );
  const facts = segment.facts.length === 0 ? null : (
    <dl
      className="properties-tool__facts"
      style={{ gridRow: `span ${segment.facts.length}` }}
      aria-label={continued ? group.title : undefined}
    >
      {segment.facts.map(({ fact, index }, at) => (
        // The head sits on `row`; its facts on the rows under it. The first
        // row of a column is a head, so the first fact under it is plain, as
        // the first row of a page's listing is.
        <PropertiesFactRow key={index} fact={fact} band={(row + 1 + at) % 2 === 0} />
      ))}
    </dl>
  );
  return continued ? (
    <div className={cx("properties-tool__group", `is-${group.tone}`, "is-continued")} style={span}>
      {head}
      {facts}
    </div>
  ) : (
    <section className={cx("properties-tool__group", `is-${group.tone}`)} style={span} aria-label={group.title}>
      {head}
      {facts}
    </section>
  );
}

/**
 * One fact: its term, then its reading at the column's end. A share of a
 * declared whole is a small gauge in the group's colour before the reading,
 * so readings stay flush with the column's edge; the share stays in words
 * for assistive technology. A whole is a full, faint gauge.
 */
function PropertiesFactRow({ fact, band }: { fact: PropertiesFact; band: boolean }): ReactNode {
  const { formats, t } = useI18n();
  const magnitude = evidenceMagnitude(fact.value);
  // A zero share draws nothing: zero is not tiny, it is absent, and a gauge
  // for absence reads as a very small presence.
  const gauged = magnitude !== null && (magnitude.isBasis || magnitude.fraction > 0);
  const share = magnitude !== null && !magnitude.isBasis && magnitude.fraction > 0
    ? evidenceShareWords(magnitude, formats, t)
    : null;
  const tooltip = fact.detail === undefined ? `${fact.term}: ${fact.text}` : `${fact.term}: ${fact.text} — ${fact.detail}`;
  return (
    <div className={cx("properties-tool__fact", `is-rank-${fact.rank ?? "support"}`, band && "is-band")} title={tooltip}>
      <dt className="properties-tool__term">
        {fact.icon && (
          <span className="properties-tool__term-icon" aria-hidden="true">
            <WorkbenchIcon name={fact.icon} />
          </span>
        )}
        <span className="properties-tool__term-text">{fact.term}</span>
      </dt>
      <dd className="properties-tool__value">
        {gauged && magnitude && (
          <span className={cx("properties-tool__gauge", magnitude.isBasis && "is-basis")} aria-hidden="true">
            <span style={{ "--properties-share": String(Math.max(0.04, magnitude.fraction)) } as CSSProperties} />
          </span>
        )}
        <EvidenceValueView value={fact.value} />
        {share !== null && <span className="visually-hidden">{share}</span>}
      </dd>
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
      provenance: blockProvenance(block, "decoderNative"),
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

/**
 * One sentence for the Session's state, said the same way on the subject
 * line wherever the Tool is docked.
 */
function sessionStateLabel(
  busy: Parameters<typeof inspectorBusyMessageKey>[0] | null,
  t: Translate,
): string {
  return busy === null ? t("propertiesTool.ready") : t(inspectorBusyMessageKey(busy));
}
