import { measureUiAction } from "../../performance/uiActionPerformance";
import { useEffect, useRef, useState, type FormEvent, type ReactNode, type RefObject } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { GenerationSnapshot, WorkspaceRootBinding } from "../../types";
import { GENERATION_FORMATS, GENERATION_SCALES, GENERATION_TABLES, generationRequest, generationTargetKind, isValidGenerationDirectoryName, toggleGenerationSelection, transitionGenerationDraft } from "../../generator/generationModel";
import type { GeneratorController } from "../../generator/useGenerator";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Spinner } from "../primitives/Spinner";
import { GeneratorFormatOptions } from "./GeneratorFormatOptions";
import { createDefaultGenerationFormatOptions, resolveGenerationFormatOptions, sameGenerationFormatOptions } from "../../generator/formatOptions";
import { cx } from "../../shared/classNames";
import { GENERATION_SCALE_LABELS, generationFormatLabelKey, generationPhaseLabelKey } from "./generationPresentation";
import { useFormatCapabilities } from "../../formats/frontend";
import { formatCallabilityMessageKey } from "../workbench/workerAvailabilityCopy";

/**
 * The generation flow (ADR-0092): four steps in the Primary Sidebar, one
 * open at a time, each header stating what its step currently says, then one
 * Generate. The accepted batch leaves the sidebar for its own Tab; what stays
 * here is a pointer to it and, once it has ended, the way to start the next.
 */
const STEPS = ["dataset", "tables", "format", "destination"] as const;
type FlowStep = (typeof STEPS)[number];
const STEP_TITLES: Record<FlowStep, MessageKey> = {
  dataset: "generator.stepDataset", tables: "generator.stepTables", format: "generator.stepFormat", destination: "generator.stepDestination",
};

export function GeneratorSidebar({ controller, root, visible, browserPreview = false }: {
  controller: GeneratorController;
  root: WorkspaceRootBinding | null;
  visible: boolean;
  browserPreview?: boolean;
}) {
  const { t, formats } = useI18n();
  const { draft, snapshot, busy, active, failure, edit } = controller;
  const formatCapabilities = useFormatCapabilities();
  const format = draft.format;
  const targetKind = format === null ? undefined : generationTargetKind(format);
  const generation = targetKind === undefined ? null : formatCapabilities.projectGeneration(targetKind);
  const generationAvailable = generation?.kind === "function" && generation.callability.state === "requestable";
  const unavailableReason = generation?.kind === "function" && !generationAvailable
    ? t(formatCallabilityMessageKey(generation.callability))
    : generation === null || generation.kind === "notProvided" ? t("plugins.capabilityMissing") : undefined;
  const failureRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const jobHeadingRef = useRef<HTMLHeadingElement>(null);
  const shownJobRef = useRef<string | null>(null);
  const [openStep, setOpenStep] = useState<FlowStep>("dataset");
  useEffect(() => { if (visible && failure) failureRef.current?.focus(); }, [failure, visible]);
  useEffect(() => {
    if (!visible) return;
    if (!snapshot) {
      if (shownJobRef.current !== null) {
        shownJobRef.current = null;
        if (bodyRef.current) bodyRef.current.scrollTop = 0;
        setOpenStep("dataset");
      }
      return;
    }
    if (shownJobRef.current === snapshot.jobId) return;
    shownJobRef.current = snapshot.jobId;
    if (bodyRef.current) bodyRef.current.scrollTop = 0;
    jobHeadingRef.current?.focus({ preventScroll: true });
  }, [snapshot?.jobId, visible]);
  const disabled = busy !== null || active;
  const localRoot = root?.kind === "localDirectory" && !root.removing ? root : null;
  const request = generationRequest(draft, localRoot);
  const optionProblems = resolveGenerationFormatOptions(draft.formatOptions, draft.optionNumberInputs, format === null ? [] : [format]).problems;
  const nameValid = isValidGenerationDirectoryName(draft.directoryName);
  const selectedPath = draft.destinationKind === "workspace" ? localRoot?.displayPath : draft.selectedDirectory?.displayPath;
  const outputCount = draft.tables.length;
  const formatLabel = format === null ? t("plugins.capabilityMissing") : t(generationFormatLabelKey(format));
  // Whether the selected format's settings differ from its defaults; other
  // formats' retained drafts do not count, since this batch will not use them.
  const defaults = createDefaultGenerationFormatOptions();
  const customized = format !== null
    && (!sameGenerationFormatOptions({ ...defaults, [format]: draft.formatOptions[format] }, defaults)
      || Object.keys(draft.optionNumberInputs).some((key) => key.startsWith(`${format}.`)));
  const showForm = !snapshot || (!active && snapshot.phase !== "completed");
  const submit = (event: FormEvent) => { event.preventDefault(); if (generationAvailable) void controller.start(); };
  const stepState = (step: FlowStep): "ready" | "attention" => {
    switch (step) {
      case "dataset": return "ready";
      case "tables": return draft.tables.length > 0 ? "ready" : "attention";
      case "format": return optionProblems.length === 0 ? "ready" : "attention";
      case "destination": return selectedPath && nameValid ? "ready" : "attention";
    }
  };
  const stepSummary = (step: FlowStep): string => {
    switch (step) {
      case "dataset": return t("generator.stepSummaryDataset", { scale: draft.scaleFactor });
      case "tables": return draft.tables.length === 0
        ? t("generator.stepSummaryTablesNone")
        : t("generator.stepSummaryTables", { count: formats.number(draft.tables.length), total: formats.number(GENERATION_TABLES.length) });
      case "format": return t("generator.stepSummaryFormat", {
        format: formatLabel,
        settings: t(optionProblems.length > 0 ? "generator.settingsInvalid" : customized ? "generator.settingsCustom" : "generator.settingsDefault"),
      });
      case "destination": return selectedPath ? `${draft.directoryName} · ${selectedPath}` : t("generator.stepSummaryDestinationMissing");
    }
  };
  const next = (step: FlowStep) => STEPS[STEPS.indexOf(step) + 1];

  return (
    <div className="generator-sidebar">
      <header className="generator-sidebar__header">
        <WorkbenchIcon name="generator" />
        <h2>{t("generator.title")}</h2>
      </header>
      <form className="generator-flow" onSubmit={submit} aria-labelledby={showForm ? "generator-flow-title" : undefined}>
        <div className="generator-sidebar__body" ref={bodyRef} onFocusCapture={(event) => {
          if (event.target instanceof HTMLElement) event.target.scrollIntoView({ block: "nearest" });
        }}>
          {browserPreview ? <p className="generator-sidebar__mock">{t("generator.browserMock")}</p> : null}
          {failure ? (
            <div className="generator-sidebar__failure" role="alert" tabIndex={-1} ref={failureRef}>
              <span>{failure}</span>
              <button type="button" disabled={busy !== null} onClick={() => void controller.retryStatus()}>{t("generator.refreshStatus")}</button>
            </div>
          ) : null}
          {snapshot ? <CurrentGeneration snapshot={snapshot} controller={controller} headingRef={jobHeadingRef} /> : null}
          {showForm ? (
            <>
              <div className="generator-sidebar__intro">
                <strong id="generator-flow-title">{t("generator.flowTitle")}</strong>
                <p>{t("generator.flowDescription")}</p>
              </div>
              <fieldset disabled={disabled} className="generator-flow__fieldset">
                <legend className="visually-hidden">{t("generator.configuration")}</legend>
                <ol className="generator-flow__steps">
                  <FlowStepSection step="dataset" ordinal={1} state={stepState("dataset")} summary={stepSummary("dataset")} open={openStep === "dataset"} onOpen={setOpenStep} onNext={() => setOpenStep(next("dataset"))}>
                    <label className="generator-sidebar__field" htmlFor="generator-scale">
                      {t("generator.scale")}
                      <select id="generator-scale" value={draft.scaleFactor} onChange={(event) => {
                        const scaleFactor = GENERATION_SCALES.find((scale) => scale === event.target.value);
                        if (scaleFactor) edit((current) => transitionGenerationDraft(current, { type: "scale", scaleFactor }));
                      }}>{GENERATION_SCALES.map((scale) => <option key={scale} value={scale}>{t(GENERATION_SCALE_LABELS[scale])}</option>)}</select>
                    </label>
                    <p className="generator-sidebar__hint">{t("generator.description")}</p>
                  </FlowStepSection>
                  <FlowStepSection step="tables" ordinal={2} state={stepState("tables")} summary={stepSummary("tables")} open={openStep === "tables"} onOpen={setOpenStep} onNext={() => setOpenStep(next("tables"))}>
                    <div className="generator-sidebar__selection-actions">
                      <button type="button" onClick={() => edit((current) => ({ ...current, tables: [...GENERATION_TABLES] }))}>{t("generator.selectAll")}</button>
                      <button type="button" onClick={() => edit((current) => ({ ...current, tables: [] }))}>{t("generator.clear")}</button>
                    </div>
                    <div className="generator-sidebar__checks">{GENERATION_TABLES.map((table) => (
                      <label key={table}><input type="checkbox" checked={draft.tables.includes(table)} onChange={() => edit((current) => ({ ...current, tables: toggleGenerationSelection(current.tables, table, GENERATION_TABLES) }))} /><span>{table}</span></label>
                    ))}</div>
                    {draft.tables.length === 0 ? <p className="generator-sidebar__option-error">{t("generator.chooseSelection")}</p> : null}
                  </FlowStepSection>
                  <FlowStepSection step="format" ordinal={3} state={stepState("format")} summary={stepSummary("format")} open={openStep === "format"} onOpen={setOpenStep} onNext={() => setOpenStep(next("format"))}>
                    <fieldset className="generator-sidebar__format-picker">
                      <legend>{t("generator.format")}</legend>
                      <div className="generator-sidebar__formats">{GENERATION_FORMATS.map((choice) => (
                        <label key={choice} className={format === choice ? "is-selected" : undefined}>
                          <input type="radio" name="generator-format" value={choice} checked={format === choice} aria-controls="generator-format-options" onChange={() => edit((current) => ({ ...current, format: choice }))} />
                          <span>{t(generationFormatLabelKey(choice))}</span>
                        </label>
                      ))}</div>
                      <p className="generator-sidebar__hint">{t("generator.formatOptionsHint")}</p>
                    </fieldset>
                    <GeneratorFormatOptions draft={draft} problems={optionProblems} onEdit={edit} />
                    {optionProblems.length > 0 ? <p className="generator-sidebar__option-error" role="status">{t("generator.options.fixBeforeGenerating")}</p> : null}
                  </FlowStepSection>
                  <FlowStepSection step="destination" ordinal={4} state={stepState("destination")} summary={stepSummary("destination")} open={openStep === "destination"} onOpen={setOpenStep}>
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
                    {selectedPath ? <p className="generator-sidebar__path" title={selectedPath}>{selectedPath}</p> : <p className="generator-sidebar__option-error">{t(draft.destinationKind === "workspace" ? "generator.noLocalRoot" : "generator.chooseLocalDirectory")}</p>}
                    <label className="generator-sidebar__field" htmlFor="generator-directory-name">
                      {t("generator.directoryName")}
                      <input id="generator-directory-name" value={draft.directoryName} maxLength={80} spellCheck={false} autoComplete="off" aria-invalid={!nameValid} aria-describedby="generator-directory-help" onChange={(event) => {
                        const directoryName = event.target.value;
                        edit((current) => transitionGenerationDraft(current, { type: "directoryName", directoryName }));
                      }} />
                    </label>
                    <p id="generator-directory-help" className={nameValid ? "generator-sidebar__hint" : "generator-sidebar__option-error"}>{t(nameValid ? "generator.newDirectoryOnly" : "generator.invalidName")}</p>
                  </FlowStepSection>
                </ol>
              </fieldset>
            </>
          ) : null}
        </div>
        {showForm ? (
          <div className="generator-flow__launch">
            <p className="generator-flow__ready" aria-live="polite">
              {t("generator.readyLine", { tables: formats.number(draft.tables.length), format: formatLabel, outputs: formats.number(outputCount) })}
            </p>
            {unavailableReason && <p role="status" id="generator-capability-unavailable">{unavailableReason}</p>}
            <button className="generator-sidebar__primary" type="submit" disabled={disabled || !request || !generationAvailable}
              title={unavailableReason} aria-describedby={unavailableReason ? "generator-capability-unavailable" : undefined}>
              {busy === "starting" || busy === "loading" ? <Spinner /> : <WorkbenchIcon name="generator" />}
              {t(busy === "starting" ? "generator.starting" : "generator.generate", { count: formats.number(outputCount) })}
            </button>
          </div>
        ) : null}
      </form>
      <footer className="generator-sidebar__footer">{t("generator.localOutput")}</footer>
    </div>
  );
}

/**
 * One step of the flow: a header that is the step's summary and its way open,
 * a body that is the step's controls, and a Continue that hands off to the
 * next. Every step is reachable out of order — the defaults are all valid —
 * so the order is a reading order rather than a gate.
 */
function FlowStepSection({ step, ordinal, state, summary, open, onOpen, onNext, children }: {
  step: FlowStep;
  ordinal: number;
  state: "ready" | "attention";
  summary: string;
  open: boolean;
  onOpen(step: FlowStep): void;
  onNext?(): void;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const bodyId = `generator-step-${step}`;
  const header = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(open);
  useEffect(() => {
    if (open && !wasOpen.current) {
      header.current?.focus({ preventScroll: true });
      header.current?.scrollIntoView({ block: "nearest" });
    }
    wasOpen.current = open;
  }, [open]);
  return (
    <li className={cx("generator-step", open && "is-open", `is-${state}`)}>
      <h3 className="generator-step__heading">
        <button ref={header} type="button" className="generator-step__header" aria-expanded={open} aria-controls={bodyId} onClick={() => onOpen(step)}>
          <span className="generator-step__marker" aria-hidden="true">
            {state === "attention" && !open ? <WorkbenchIcon name="error" /> : ordinal}
          </span>
          <span className="generator-step__copy">
            <span className="visually-hidden">{t("generator.stepOrdinal", { ordinal })} · </span>
            <span className="generator-step__title">{t(STEP_TITLES[step])}</span>
            <span className="generator-step__summary" title={summary}>{summary}</span>
            <span className="visually-hidden"> · {t(state === "ready" ? "generator.stepComplete" : "generator.stepNeedsAttention")}</span>
          </span>
          <span className="generator-step__chevron" aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
        </button>
      </h3>
      <div id={bodyId} className="generator-step__body" hidden={!open}>
        {children}
        {onNext ? (
          <div className="generator-step__next">
            <button type="button" onClick={onNext}>{t("generator.continue")}<WorkbenchIcon name="chevron" /></button>
          </div>
        ) : null}
      </div>
    </li>
  );
}

/**
 * The batch this Window is running or last ran, as a pointer to its Tab. The
 * readings here are the few a reader glances at from another Activity; the
 * account of the batch is the Tab's.
 */
function CurrentGeneration({ snapshot, controller, headingRef }: {
  snapshot: GenerationSnapshot;
  controller: GeneratorController;
  headingRef: RefObject<HTMLHeadingElement | null>;
}) {
  const { t, formats } = useI18n();
  const { busy, active } = controller;
  const terminal = !active;
  return (
    <section className={cx("generator-job", `is-${snapshot.phase}`)} aria-label={t("generator.currentGeneration")}>
      <h3 className="generator-job__phase" aria-live="polite" ref={headingRef} tabIndex={-1}>
        {active ? <Spinner /> : <WorkbenchIcon name={snapshot.phase === "completed" ? "check" : snapshot.phase === "failed" ? "error" : "close"} />}
        {t(generationPhaseLabelKey(snapshot.phase))}
      </h3>
      <strong className="generator-job__name" title={snapshot.destinationDisplayPath}>{snapshot.directoryName}</strong>
      <p className="generator-sidebar__hint">{t("generator.taskScope", { scale: snapshot.scaleFactor, tables: formats.number(snapshot.tables.length), formats: formats.number(snapshot.formats.length) })}</p>
      <dl className="generator-sidebar__progress">
        {active && snapshot.currentTable && snapshot.currentFormat ? (
          <div><dt>{t("generator.currentOutput")}</dt><dd>{t("generator.currentOutputValue", { table: snapshot.currentTable, format: t(generationFormatLabelKey(snapshot.currentFormat)) })}</dd></div>
        ) : null}
        <div><dt>{t("generator.outputsFinished")}</dt><dd>{t("generator.finishedCount", { completed: formats.number(snapshot.completedOutputs), total: formats.number(snapshot.totalOutputs) })}</dd></div>
        {snapshot.phase === "completed" ? (
          <div><dt>{t("generator.columnBytes")}</dt><dd>{formats.bytes(snapshot.outputs.reduce((sum, output) => sum + output.bytes, 0))}</dd></div>
        ) : null}
      </dl>
      {snapshot.error ? <p className="generator-sidebar__failure" role="alert">{snapshot.error.message}</p> : null}
      <div className="generator-sidebar__actions">
        <button type="button" className="generator-job__show" title={t("generator.showTabHelp")} onClick={controller.show}>
          <WorkbenchIcon name="duplicate" />{t("generator.showTab")}
        </button>
        {active ? (
          <button type="button" disabled={busy !== null || snapshot.phase === "canceling"} onClick={(event) => measureUiAction("cancel",event.nativeEvent,() => void controller.cancel())}>{t("generator.cancel")}</button>
        ) : null}
        {terminal ? (
          <button type="button" disabled={busy !== null} onClick={controller.newBatch}>{t("generator.newBatch")}</button>
        ) : null}
      </div>
      <p className="generator-sidebar__hint">{t("generator.runningInTab")}</p>
    </section>
  );
}
