import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { useI18n } from "../../i18n";
import type { PaimonAccountPage, QuickLookAccount, QuickLookCell, QuickLookIdentity, QuickLookSubject } from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Pager } from "../table/Pager";
import { QuickLookCard, cardCoverage, drawnQuickLookState, type QuickLookCardProps } from "../quicklook/QuickLookCard";
import { QuickLookRibbon } from "../quicklook/QuickLookRibbon";
import { cellKey, rowNodeKey } from "../quicklook/quickLookModel";
import { paimonBucketFileWindow, paimonFileBytes, paimonLsmLevels } from "./paimonLsmModel";

export interface PaimonQuickLookCardProps extends Omit<QuickLookCardProps, "onDrill"> {
  subject: QuickLookSubject;
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
  filePage: PaimonAccountPage | null;
  filesPending: boolean;
  filesError: string | null;
  onFilePage(offset: number): void;
}

/** Paimon's selected matrix → bucket LSM presentation, over retained accounts. */
export function PaimonQuickLookCard(props: PaimonQuickLookCardProps) {
  const { t, formats } = useI18n();
  const state = drawnQuickLookState(props);
  const account = state?.data ?? null;
  const bucket = props.subject.kind === "paimonBucket";
  const baseCoverage = cardCoverage(state, t, formats);
  const drawable = account?.coverage.kind === "complete";
  const window = account && bucket ? paimonBucketFileWindow(account, props.filePage) : null;
  // The more detailed reading owns coverage: complete level totals must not
  // make a partial or still-loading file window claim complete file detail.
  const coverage = bucket && drawable && account.columns.length > 0
    ? props.filesPending ? { kind: "pending" as const }
      : props.filesError ? { kind: "unavailable" as const, reason: props.filesError }
      : !window ? { kind: "pending" as const }
      : window.offset > 0 || window.items.length < window.total
        ? { kind: "window" as const, offset: window.offset, limit: window.limit, total: window.total }
        : baseCoverage
    : baseCoverage;
  const folded = account && [...account.rows, ...account.columns].some((head) => head.folded !== null);
  const expansionFailure = props.all?.error ?? (props.all?.data?.coverage.kind === "notRetained"
    ? t("quickLook.reasonNotRetained", { axis: props.all.data.coverage.axis, attempted: formats.number(props.all.data.coverage.attempted), limit: formats.number(props.all.data.coverage.limit) })
    : null);

  return <AccountCard id="quick-look" icon="evidence" tone="data" wide bodyKind="picture"
    title={t(bucket ? "paimon.picture.lsm" : "paimon.picture.matrix")}
    question={t(bucket ? "paimon.picture.lsmQuestion" : "paimon.picture.question")}
    coverage={coverage} provenance="accountDerived">
    {drawable && account && <div className="paimon-picture">
      {account.rows.length === 0 || account.columns.length === 0
        ? <p className="paimon-picture-empty">{t("paimon.picture.empty")}</p>
        : bucket
          ? <PaimonBucketLsm account={account} {...props} />
          : <PaimonBucketMatrix account={account} onDrill={props.onDrill} hoverKey={props.hoverKey} onHover={props.onHover} />}
      {folded && <div className="paimon-picture-expand"><span>{t("paimon.picture.folded")}</span>
        <button type="button" disabled={props.all?.loading} onClick={props.onExpand}>{props.all?.loading && <Spinner />}{t(bucket ? "paimon.picture.showAllLevels" : "paimon.picture.showAll")}</button></div>}
      {expansionFailure && <p className="paimon-picture-empty" role="status">{expansionFailure}</p>}
      {account.ribbon && account.ribbon.length > 0 && <details className="paimon-picture-lineage"><summary>{t("paimon.picture.lineage")}</summary><QuickLookRibbon ribbon={account.ribbon} hoverKey={props.hoverKey} /></details>}
      {account.notes.length > 0 && <p className="paimon-picture-notes">{account.notes.join(" ")}</p>}
    </div>}
  </AccountCard>;
}
PaimonQuickLookCard.accountBody = QuickLookCard.accountBody;

type MatrixMetric = "bytes" | "files" | "levels";
const ROW_HEIGHT = 66;
const VISIBLE_ROWS = 16; // 520px viewport plus overscan, independent of arena size.

function PaimonBucketMatrix({ account, onDrill, hoverKey, onHover }: {
  account: QuickLookAccount;
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
  hoverKey: string | null;
  onHover(key: string | null): void;
}) {
  const { t, formats } = useI18n();
  const [metric, setMetric] = useState<MatrixMetric>("bytes");
  const [filter, setFilter] = useState("");
  const [start, setStart] = useState(0);
  const scroll = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => account.rows.map((head, ordinal) => ({ head, ordinal }))
    .filter(({ head }) => head.label.toLocaleLowerCase().includes(filter.toLocaleLowerCase())), [account.rows, filter]);
  useEffect(() => { setStart(0); if (scroll.current) scroll.current.scrollTop = 0; }, [account, filter]);
  const read = (cell: QuickLookCell) => metric === "bytes" ? cell.load.bytes : metric === "files" ? cell.load.leaves : cell.nestedCount?.count ?? 0;
  const maximum = account.cells.reduce((maximum, cell) => Math.max(maximum, read(cell)), 0);
  const cells = useMemo(() => new Map(account.cells.map((cell) => [`${cell.row}:${cell.column}`, cell])), [account.cells]);
  const visible = rows.slice(start, start + VISIBLE_ROWS);
  const colspan = account.columns.length + 2;

  return <>
    <div className="paimon-picture-toolbar"><input type="search" aria-label={t("paimon.picture.filter")} placeholder={t("paimon.picture.filter")} value={filter} onChange={(event) => setFilter(event.target.value)} />
      <label>{t("paimon.picture.heat")}<select value={metric} onChange={(event) => setMetric(event.target.value as MatrixMetric)} aria-label={t("paimon.picture.heat")}>
        <option value="bytes">{t("paimon.picture.bytes")}</option><option value="files">{t("paimon.picture.files")}</option><option value="levels">{t("paimon.picture.levels")}</option>
      </select></label></div>
    <div className="paimon-matrix-scroll" ref={scroll} tabIndex={0} role="region" aria-label={t("paimon.picture.matrix")}
      onScroll={(event) => setStart(Math.max(0, Math.min(Math.max(0, rows.length - VISIBLE_ROWS), Math.floor(Math.max(0, event.currentTarget.scrollTop - 34) / ROW_HEIGHT) - 3)))}>
      <table className="paimon-matrix" style={{ minWidth: `${180 + account.columns.length * 116 + 74}px` }}><thead><tr>
        <th>{t("paimon.picture.partition")}</th>{account.columns.map((head) => <th key={head.key}>{head.folded === null ? t("paimon.picture.bucket", { id: head.label }) : head.label}</th>)}<th>{t("paimon.picture.total")}</th>
      </tr></thead><tbody>
        {start > 0 && <tr aria-hidden="true" className="paimon-matrix-spacer"><td colSpan={colspan} style={{ height: start * ROW_HEIGHT }} /></tr>}
        {visible.map(({ head, ordinal }) => <tr key={head.key}><th scope="row" title={head.label} data-node={rowNodeKey(head)} className={hoverKey === rowNodeKey(head) ? "is-hover" : undefined} onMouseEnter={() => onHover(rowNodeKey(head))} onMouseLeave={() => onHover(null)}>
          {head.identity ? <button type="button" onClick={() => onDrill(head.identity!)} onFocus={() => onHover(rowNodeKey(head))} onBlur={() => onHover(null)}>{head.label}</button> : <span>{head.label}</span>}
          <small>{formats.bytes(head.load.bytes)}</small></th>
          {account.columns.map((column, columnIndex) => {
            const cell = cells.get(`${ordinal}:${columnIndex}`);
            const key = cellKey(head, column);
            if (!cell) return <td key={column.key}><span className="paimon-matrix-absent" title={t("paimon.picture.unobserved")}>—</span></td>;
            const levelCount = cell.nestedCount ? formats.number(cell.nestedCount.count) : "—";
            const accessible = t("paimon.picture.openBucket", { partition: head.label, bucket: column.label, bytes: formats.bytes(cell.load.bytes), files: formats.number(cell.load.leaves), levels: levelCount });
            const identity = cell.identity;
            const content = <><strong>{formats.bytes(cell.load.bytes)}</strong><span>{t("paimon.picture.fileCount", { count: formats.number(cell.load.leaves) })}<i>·</i>{t("paimon.picture.levelCount", { count: levelCount })}</span></>;
            const style = { "--paimon-cell-fill": `${cell.load.leaves === 0 ? 0 : 8 + (maximum === 0 ? 0 : 45 * read(cell) / maximum)}%` } as CSSProperties;
            const className = `paimon-matrix-cell${cell.load.leaves === 0 ? " is-empty" : ""}${hoverKey === key ? " is-hover" : ""}`;
            return <td key={column.key}>{identity && head.folded === null && column.folded === null
              ? <button type="button" style={style} className={className} data-node={key} aria-label={accessible} title={accessible}
                onMouseEnter={() => onHover(key)} onMouseLeave={() => onHover(null)} onFocus={() => onHover(key)} onBlur={() => onHover(null)}
                onClick={() => onDrill(identity, head.identity?.kind === "paimonPartition" ? head.identity.label : undefined)}>{content}</button>
              : <span style={style} className={className} data-node={key} title={accessible}>{content}</span>}</td>;
          })}<td className="paimon-matrix-total">{t("paimon.picture.fileCount", { count: formats.number(head.load.leaves) })}</td>
        </tr>)}
        {start + visible.length < rows.length && <tr aria-hidden="true" className="paimon-matrix-spacer"><td colSpan={colspan} style={{ height: (rows.length - start - visible.length) * ROW_HEIGHT }} /></tr>}
      </tbody></table>
    </div>
    {rows.length === 0 && <p className="paimon-picture-empty">{t("paimon.picture.noMatches")}</p>}
    <p className="paimon-picture-caption">{t("paimon.picture.scale")}</p>
  </>;
}

function PaimonBucketLsm({ account, filePage, filesPending, filesError, onFilePage, onDrill, onHover }: PaimonQuickLookCardProps & { account: QuickLookAccount }) {
  const { t, formats } = useI18n();
  const page = paimonBucketFileWindow(account, filePage);
  const levels = paimonLsmLevels(account, page);
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  useEffect(() => setCollapsed(new Set()), [account.subject]);
  const fileMaximum = page?.items.reduce((maximum, file) => Math.max(maximum, paimonFileBytes(file) ?? 0), 0) ?? 0;
  const total = account.rows[0]?.load;
  return <>
    <div className="paimon-lsm-totals"><span>{t("paimon.picture.bytes")}<strong>{formats.bytes(total?.bytes ?? 0)}</strong></span><span>{t("paimon.picture.files")}<strong>{formats.number(total?.leaves ?? 0)}</strong></span><span>{t("paimon.picture.levels")}<strong>{formats.number(account.columns.reduce((sum, head) => sum + (head.folded ?? 1), 0))}</strong></span></div>
    <p className="paimon-picture-caption">{t("paimon.picture.lsmBasis")}</p>
    {filesPending && <p className="paimon-picture-caption" role="status"><Spinner /> {t("paimon.picture.pendingFiles")}</p>}
    {filesError && <p className="paimon-picture-caption" role="alert">{t("paimon.picture.fileFailure", { reason: filesError })}</p>}
    <div className="paimon-lsm-scroll">
      {levels.map(({ head, level, cell, files }) => {
        const isCollapsed = collapsed.has(head.key);
        const key = account.rows[0] ? cellKey(account.rows[0], head) : head.key;
        return <section key={head.key} className="paimon-lsm-level" data-level={level ?? "folded"}>
          <button type="button" className="paimon-lsm-heading" aria-expanded={!isCollapsed}
            onClick={() => setCollapsed((previous) => { const next = new Set(previous); if (next.has(head.key)) next.delete(head.key); else next.add(head.key); return next; })}
            onMouseEnter={() => onHover(key)} onMouseLeave={() => onHover(null)}>
            <strong><WorkbenchIcon name={isCollapsed ? "chevron" : "chevronDown"} />{level === null ? head.label : t("paimon.picture.level", { level })}</strong>
            <span>{t("paimon.picture.fileCount", { count: formats.number(cell?.load.leaves ?? 0) })}</span><small>{formats.bytes(cell?.load.bytes ?? 0)}</small>
          </button>
          {!isCollapsed && <div className="paimon-lsm-files"><p className="paimon-lsm-window-count">{t("paimon.picture.levelWindow", { shown: formats.number(files.length), total: formats.number(cell?.load.leaves ?? 0) })}</p>
            {files.map((file) => {
              const bytes = paimonFileBytes(file);
              const kinds = file.manifestEntryKinds.map((kind) => kind.toUpperCase()).join(" / ");
              return <button type="button" key={file.dataFileIdentityReference} className="paimon-lsm-file" title={file.fileName}
                aria-label={t("paimon.picture.openFile", { file: file.fileName })}
                onClick={() => onDrill({ kind: "paimonDataFile", dataFileIdentityReference: file.dataFileIdentityReference, fileName: file.fileName })}>
                <span className="paimon-lsm-file-name"><WorkbenchIcon name={file.fileFormat === "parquet" || file.fileFormat === "orc" || file.fileFormat === "avro" ? file.fileFormat : "dataFile"} /><span>{file.fileName.split("/").at(-1)}</span><WorkbenchIcon name="chevron" /></span>
                <span className="paimon-lsm-file-facts"><strong>{bytes === null ? t("inspector.notReported") : formats.bytes(bytes)}</strong><span title={t("paimon.picture.kindHint")}>{t("paimon.picture.kind")}: {kinds}</span><span>{t("paimon.picture.level", { level: file.level })}</span></span>
                <span className="paimon-lsm-sequence">{file.minSequenceNumber === null || file.maxSequenceNumber === null ? t("inspector.notReported") : t("paimon.picture.sequence", { min: file.minSequenceNumber, max: file.maxSequenceNumber })}</span>
                {bytes !== null && <span className="paimon-lsm-byte-bar" aria-hidden="true"><i style={{ width: `${fileMaximum > 0 ? Math.max(1, bytes / fileMaximum * 100) : 0}%` }} /></span>}
              </button>;
            })}
            {files.length === 0 && <p className="paimon-picture-caption">{t(level === null ? "paimon.picture.foldedLevels" : "paimon.picture.noLevelFiles")}</p>}
          </div>}
        </section>;
      })}
    </div>
    {page && <Pager offset={page.offset} limit={page.limit} total={page.total} itemCount={page.items.length} disabled={filesPending} compact subject={t("paimon.picture.fileWindow")} onPageChange={onFilePage} />}
  </>;
}
