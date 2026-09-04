import { useEffect, useRef, type FormEvent } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { GenerationFormat, GenerationPhase, GenerationScaleFactor, WorkspaceRootBinding } from "../../types";
import { GENERATION_FORMATS, GENERATION_SCALES, GENERATION_TABLES, generationRequest, isValidGenerationDirectoryName, toggleGenerationSelection } from "../../generator/generationModel";
import type { GeneratorController } from "../../generator/useGenerator";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Spinner } from "../primitives/Spinner";
import { GeneratorFormatOptions, GeneratorFrozenOptions } from "./GeneratorFormatOptions";
import { resolveGenerationFormatOptions } from "../../generator/formatOptions";

const formatLabels: Record<GenerationFormat, MessageKey> = {
  parquet: "generator.formatParquet", orc: "generator.formatOrc", avro: "generator.formatAvro", csv: "generator.formatCsv",
  paimon: "generator.formatPaimon", iceberg: "generator.formatIceberg", delta: "generator.formatDelta", hudi: "generator.formatHudi",
};
const scaleLabels: Record<GenerationScaleFactor, MessageKey> = {
  "0.001": "generator.scaleTiny", "0.01": "generator.scaleSmall", "0.1": "generator.scaleMedium", "1": "generator.scaleLarge",
};
const phaseLabels: Record<GenerationPhase, MessageKey> = {
  preparing: "generator.preparing", generating: "generator.generating", finalizing: "generator.finalizing", completed: "generator.completed",
  canceling: "generator.canceling", canceled: "generator.canceled", failed: "generator.failed",
};

export function GeneratorSidebar({ controller, root, visible, opening, browserPreview = false }: {
  controller: GeneratorController;
  root: WorkspaceRootBinding | null;
  visible: boolean;
  opening: boolean;
  browserPreview?: boolean;
}) {
  const { t, formats } = useI18n();
  const { draft, snapshot, busy, active, failure, edit } = controller;
  const failureRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const scaleRef = useRef<HTMLSelectElement>(null);
  const taskHeadingRef = useRef<HTMLHeadingElement>(null);
  const shownJobRef = useRef<string | null>(null);
  useEffect(() => { if (visible && failure) failureRef.current?.focus(); }, [failure, visible]);
  useEffect(() => {
    if (!visible) return;
    if (!snapshot) {
      if (shownJobRef.current !== null) {
        shownJobRef.current = null;
        if (bodyRef.current) bodyRef.current.scrollTop = 0;
        scaleRef.current?.focus({ preventScroll: true });
      }
      return;
    }
    if (shownJobRef.current === snapshot.jobId) return;
    shownJobRef.current = snapshot.jobId;
    if (bodyRef.current) bodyRef.current.scrollTop = 0;
    taskHeadingRef.current?.focus({ preventScroll: true });
  }, [snapshot?.jobId, visible]);
  const disabled = busy !== null || active;
  const localRoot = root?.kind === "localDirectory" && !root.removing ? root : null;
  const request = generationRequest(draft, localRoot);
  const optionProblems = resolveGenerationFormatOptions(draft.formatOptions, draft.optionNumberInputs, [draft.format]).problems;
  const nameValid = isValidGenerationDirectoryName(draft.directoryName);
  const selectedPath = draft.destinationKind === "workspace" ? localRoot?.displayPath : draft.selectedDirectory?.displayPath;
  const outputCount = draft.tables.length;
  const submit = (event: FormEvent) => { event.preventDefault(); void controller.start(); };

  return (
    <div className="generator-sidebar">
      <header className="generator-sidebar__header">
        <WorkbenchIcon name="generator" />
        <h2>{t("generator.title")}</h2>
      </header>
      <div className="generator-sidebar__body" ref={bodyRef}>
        {browserPreview ? <p className="generator-sidebar__mock">{t("generator.browserMock")}</p> : null}
        {failure ? (
          <div className="generator-sidebar__failure" role="alert" tabIndex={-1} ref={failureRef}>
            <span>{failure}</span>
            <button type="button" disabled={busy !== null} onClick={() => void controller.retryStatus()}>{t("generator.refreshStatus")}</button>
          </div>
        ) : null}
        {snapshot ? (
          <section className="generator-sidebar__task" aria-label={t("generator.task")}>
            <h3 className={`generator-sidebar__phase is-${snapshot.phase}`} aria-live="polite" ref={taskHeadingRef} tabIndex={-1}>
              {active ? <Spinner /> : <WorkbenchIcon name={snapshot.phase === "completed" ? "check" : snapshot.phase === "failed" ? "error" : "close"} />}
              {t(phaseLabels[snapshot.phase])}
            </h3>
            <p>{t("generator.taskScope", { scale: snapshot.scaleFactor, tables: formats.number(snapshot.tables.length), formats: formats.number(snapshot.formats.length) })}</p>
            <p className="generator-sidebar__path" title={snapshot.destinationDisplayPath}>{snapshot.destinationDisplayPath}</p>
            <GeneratorFrozenOptions options={snapshot.formatOptions} formats={snapshot.formats} />
            {active ? <>
              {snapshot.currentTable && snapshot.currentFormat ? <p className="generator-sidebar__current"><strong>{snapshot.currentTable}</strong><span>{t(formatLabels[snapshot.currentFormat])}</span></p> : null}
              <dl className="generator-sidebar__progress">
                <div><dt>{t("generator.rowsWritten")}</dt><dd>{formats.number(snapshot.rowsWritten)}</dd></div>
                <div><dt>{t("generator.outputsFinished")}</dt><dd>{t("generator.finishedCount", { completed: formats.number(snapshot.completedOutputs), total: formats.number(snapshot.totalOutputs) })}</dd></div>
              </dl>
              <p className="generator-sidebar__hint">{t(snapshot.phase === "canceling" ? "generator.cancelingDetail" : snapshot.phase === "preparing" ? "generator.preparingDetail" : snapshot.phase === "finalizing" ? "generator.finalizingDetail" : "generator.runningDetail")}</p>
              <button type="button" disabled={busy !== null || snapshot.phase === "canceling"} onClick={() => void controller.cancel()}>{t("generator.cancel")}</button>
            </> : null}
            {snapshot.error ? <p className="generator-sidebar__failure" role="alert">{snapshot.error.message}</p> : null}
            {snapshot.phase === "canceled" || snapshot.phase === "failed" ? <p className="generator-sidebar__hint">{t("generator.nothingPublished")}</p> : null}
            {snapshot.phase === "completed" ? <>
              <p>{t("generator.completedCount", { count: formats.number(snapshot.outputs.length), bytes: formats.bytes(snapshot.outputs.reduce((sum, output) => sum + output.bytes, 0)) })}</p>
              <div className="generator-sidebar__actions">
                <button type="button" disabled={busy !== null} onClick={() => void controller.useOutput(null)}>{t("generator.reveal")}</button>
                <button type="button" disabled={busy !== null} onClick={controller.newBatch}>{t("generator.newBatch")}</button>
              </div>
              <ul className="generator-sidebar__outputs">{snapshot.outputs.map((output) => (
                <li key={output.outputId}>
                  <div title={output.displayPath}><strong>{output.table}</strong><span>{t(formatLabels[output.format])}</span><small>{t("generator.outputStats", { rows: formats.number(output.rowCount), bytes: formats.bytes(output.bytes) })}</small></div>
                  <button type="button" disabled={busy !== null || opening} aria-label={t("generator.openTarget", { table: output.table, format: t(formatLabels[output.format]) })} onClick={() => void controller.useOutput(output.outputId)}>{t("generator.open")}</button>
                </li>
              ))}</ul>
            </> : null}
          </section>
        ) : null}
        {!snapshot || !active && snapshot.phase !== "completed" ? (
          <form className="generator-sidebar__form" onSubmit={submit}>
            <div className="generator-sidebar__intro"><strong>{t("generator.dataset")}</strong><p>{t("generator.description")}</p></div>
            <fieldset disabled={disabled}>
              <legend className="visually-hidden">{t("generator.configuration")}</legend>
              <label className="generator-sidebar__field" htmlFor="generator-scale">
                {t("generator.scale")}
                <select id="generator-scale" ref={scaleRef} value={draft.scaleFactor} onChange={(event) => {
                  const scaleFactor = GENERATION_SCALES.find((scale) => scale === event.target.value);
                  if (scaleFactor) edit((current) => ({ ...current, scaleFactor }));
                }}>{GENERATION_SCALES.map((scale) => <option key={scale} value={scale}>{t(scaleLabels[scale])}</option>)}</select>
              </label>
              <details className="generator-sidebar__selection">
                <summary><span>{t("generator.tables")}</span><span>{t("generator.selectedCount", { count: formats.number(draft.tables.length) })}</span></summary>
                <div className="generator-sidebar__selection-actions">
                  <button type="button" onClick={() => edit((current) => ({ ...current, tables: [...GENERATION_TABLES] }))}>{t("generator.selectAll")}</button>
                  <button type="button" onClick={() => edit((current) => ({ ...current, tables: [] }))}>{t("generator.clear")}</button>
                </div>
                <div className="generator-sidebar__checks">{GENERATION_TABLES.map((table) => (
                  <label key={table}><input type="checkbox" checked={draft.tables.includes(table)} onChange={() => edit((current) => ({ ...current, tables: toggleGenerationSelection(current.tables, table, GENERATION_TABLES) }))} /><span>{table}</span></label>
                ))}</div>
              </details>
              <fieldset className="generator-sidebar__format-picker">
                <legend>{t("generator.format")}</legend>
                <div className="generator-sidebar__formats">{GENERATION_FORMATS.map((format) => (
                  <label key={format} className={draft.format === format ? "is-selected" : undefined}>
                    <input type="radio" name="generator-format" value={format} checked={draft.format === format} aria-controls="generator-format-options" onChange={() => edit((current) => ({ ...current, format }))} />
                    <span>{t(formatLabels[format])}</span>
                  </label>
                ))}</div>
                <p className="generator-sidebar__hint">{t("generator.formatOptionsHint")}</p>
              </fieldset>
              <GeneratorFormatOptions draft={draft} problems={optionProblems} onEdit={edit} />
              <div className="generator-sidebar__destination">
                <label className="generator-sidebar__field" htmlFor="generator-location">
                  {t("generator.outputLocation")}
                  <select id="generator-location" value={draft.destinationKind} onChange={(event) => {
                    const destinationKind = event.target.value === "selected" ? "selected" : "workspace";
                    edit((current) => ({ ...current, destinationKind }));
                  }}>
                    <option value="workspace">{t("generator.currentWorkspace")}</option>
                    <option value="selected">{t("generator.anotherDirectory")}</option>
                  </select>
                </label>
                {draft.destinationKind === "selected" ? (
                  <button type="button" className="generator-sidebar__choose" onClick={() => void controller.pickDirectory()}><WorkbenchIcon name="folderOpen" />{t(draft.selectedDirectory ? "generator.changeDirectory" : "generator.chooseDirectory")}</button>
                ) : null}
                {selectedPath ? <p className="generator-sidebar__path" title={selectedPath}>{selectedPath}</p> : <p className="generator-sidebar__hint">{t(draft.destinationKind === "workspace" ? "generator.noLocalRoot" : "generator.chooseLocalDirectory")}</p>}
                <label className="generator-sidebar__field" htmlFor="generator-directory-name">
                  {t("generator.directoryName")}
                  <input id="generator-directory-name" value={draft.directoryName} maxLength={80} spellCheck={false} autoComplete="off" aria-invalid={!nameValid} aria-describedby="generator-directory-help" onChange={(event) => edit((current) => ({ ...current, directoryName: event.target.value }))} />
                </label>
                <p id="generator-directory-help" className="generator-sidebar__hint">{t(nameValid ? "generator.newDirectoryOnly" : "generator.invalidName")}</p>
              </div>
            </fieldset>
            <p className="generator-sidebar__hint">{t("generator.outputSummary", { tables: formats.number(draft.tables.length), format: t(formatLabels[draft.format]), outputs: formats.number(outputCount) })}</p>
            {draft.tables.length === 0 ? <p className="generator-sidebar__hint">{t("generator.chooseSelection")}</p> : null}
            {optionProblems.length > 0 ? <p className="generator-sidebar__option-error" role="status">{t("generator.options.fixBeforeGenerating")}</p> : null}
            <button className="generator-sidebar__primary" type="submit" disabled={disabled || !request}>
              {busy === "starting" || busy === "loading" ? <Spinner /> : <WorkbenchIcon name="generator" />}
              {t(busy === "starting" ? "generator.starting" : "generator.generate", { count: formats.number(outputCount) })}
            </button>
          </form>
        ) : null}

      </div>
      <footer className="generator-sidebar__footer">{t("generator.localOutput")}</footer>
    </div>
  );
}
