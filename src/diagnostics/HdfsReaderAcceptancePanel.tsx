import { useState, useSyncExternalStore } from "react";
import { useI18n } from "../i18n";
import type { HdfsReaderTestPhase } from "../generated/wire/types";
import { hdfsReaderAcceptance } from "./hdfsReaderAcceptance";
import { hdfsReaderSettlement } from "./hdfsReaderSettlement";
import "./hdfsReaderAcceptance.css";

export default function HdfsReaderAcceptancePanel() {
  const { t } = useI18n();
  const [phase, setPhase] = useState<HdfsReaderTestPhase>("afterInitial");
  const state = useSyncExternalStore(hdfsReaderAcceptance.subscribe, hdfsReaderAcceptance.getSnapshot, hdfsReaderAcceptance.getSnapshot);
  const settlement = useSyncExternalStore(hdfsReaderSettlement.subscribe, hdfsReaderSettlement.getSnapshot, hdfsReaderSettlement.getSnapshot);
  const manual = settlement.run;
  const manualActive = settlement.armed || (manual !== null && (manual.presentationStatus === "sending" || manual.openTerminal === null));
  const run = state.run;
  const active = run !== null && run.terminal === null;
  const canRelease = active && run.reached !== null && run.release === "none";
  const phaseName = (value: HdfsReaderTestPhase | null) => value === null ? t("hdfsReaderAcceptance.withheldAck") : t(`hdfsReaderAcceptance.${value}`);
  return (
    <details className="hdfs-reader-acceptance" data-hdfs-reader-acceptance="true" open>
      <summary>{t("hdfsReaderAcceptance.title")}</summary>
      <p>{t("hdfsReaderAcceptance.scope")}</p>
      <label>
        {t("hdfsReaderAcceptance.phase")}
        <select value={phase} disabled={active || manualActive || state.armedPhase !== null || state.armedWithheldAck} onChange={(event) => {
          const value = event.target.value;
          if (value === "afterInitial" || value === "afterData" || value === "beforeFinal" || value === "c2Isolation") setPhase(value);
        }}>
          <option value="afterInitial">{t("hdfsReaderAcceptance.afterInitial")}</option>
          <option value="afterData">{t("hdfsReaderAcceptance.afterData")}</option>
          <option value="beforeFinal">{t("hdfsReaderAcceptance.beforeFinal")}</option>
          <option value="c2Isolation">{t("hdfsReaderAcceptance.c2Isolation")}</option>
        </select>
      </label>
      <div className="control-row">
        <button type="button" disabled={active || manualActive || state.armedPhase !== null || state.armedWithheldAck} onClick={() => hdfsReaderAcceptance.arm(phase)}>{t("hdfsReaderAcceptance.arm")}</button>
        <button type="button" disabled={state.armedPhase === null && !state.armedWithheldAck} onClick={() => hdfsReaderAcceptance.disarm()}>{t("hdfsReaderAcceptance.disarm")}</button>
      </div>
      <button type="button" disabled={active || manualActive || state.armedPhase !== null || state.armedWithheldAck}
        onClick={() => hdfsReaderAcceptance.armWithheldAck()}>{t("hdfsReaderAcceptance.armWithheldAck")}</button>
      <p role="status">
        {state.armedWithheldAck ? t("hdfsReaderAcceptance.withheldAckArmed") : state.armedPhase !== null ? t("hdfsReaderAcceptance.armed", { phase: phaseName(state.armedPhase) })
          : run === null ? t("hdfsReaderAcceptance.idle")
          : run.terminal !== null ? t("hdfsReaderAcceptance.terminal", { terminal: run.terminal })
          : run.withholdDispatchAck ? t("hdfsReaderAcceptance.withheldAckRunning")
          : run.reached === null ? t("hdfsReaderAcceptance.waiting")
          : t("hdfsReaderAcceptance.reached", { phase: phaseName(run.phase) })}
      </p>
      <div className="control-row">
        <button type="button" disabled={!canRelease} onClick={() => { void hdfsReaderAcceptance.release(false).catch(() => undefined); }}>{t("hdfsReaderAcceptance.release")}</button>
        <button type="button" disabled={!canRelease} onClick={() => { void hdfsReaderAcceptance.release(true).catch(() => undefined); }}>{t("hdfsReaderAcceptance.abort")}</button>
      </div>
      {run !== null && run.release !== "none" && <p role="status">{t(`hdfsReaderAcceptance.${run.release}`)}</p>}
      {run?.withheldAckRejected && <pre>{run.withheldAckRejected}</pre>}
      {run?.error && <pre role="alert">{run.error}</pre>}
      <fieldset className="hdfs-reader-manual-settlement">
        <legend>{t("hdfsReaderAcceptance.manualTitle")}</legend>
        <p>{t("hdfsReaderAcceptance.manualScope")}</p>
        <div className="control-row">
          <button type="button" disabled={active || state.armedPhase !== null || state.armedWithheldAck || manualActive}
            onClick={() => hdfsReaderSettlement.arm()}>{t("hdfsReaderAcceptance.manualArm")}</button>
          <button type="button" disabled={!settlement.armed}
            onClick={() => hdfsReaderSettlement.disarm()}>{t("hdfsReaderAcceptance.manualDisarm")}</button>
        </div>
        <p role="status">{settlement.armed ? t("hdfsReaderAcceptance.manualArmed")
          : manual === null ? t("hdfsReaderAcceptance.idle") : t(`hdfsReaderAcceptance.manual.${manual.phase}`)}</p>
        <div className="control-row">
          <button type="button" disabled={manual?.phase !== "ready"}
            onClick={() => { void hdfsReaderSettlement.fetch().catch(() => undefined); }}>{t("hdfsReaderAcceptance.manualFetch")}</button>
          <button type="button" disabled={manual?.phase !== "fetched"}
            onClick={() => { void hdfsReaderSettlement.acknowledge().catch(() => undefined); }}>{t("hdfsReaderAcceptance.manualAcknowledge")}</button>
          <button type="button" disabled={manual?.phase !== "ready" && manual?.phase !== "fetched"}
            onClick={() => { void hdfsReaderSettlement.discard().catch(() => undefined); }}>{t("hdfsReaderAcceptance.manualDiscard")}</button>
          <button type="button" disabled={!manual?.sessionAvailable || manual.presentationStatus !== "none"}
            onClick={() => { void hdfsReaderSettlement.readPresentation().catch(() => undefined); }}>{t("hdfsReaderAcceptance.manualPresentation")}</button>
        </div>
        {manual?.error && <pre role="alert">{manual.error}</pre>}
        <label>
          {t("hdfsReaderAcceptance.manualEvidence")}
          <textarea readOnly rows={6} value={JSON.stringify(settlement, null, 2)} spellCheck={false} />
        </label>
      </fieldset>
      <label>
        {t("hdfsReaderAcceptance.evidence")}
        <textarea readOnly rows={6} value={JSON.stringify(state, null, 2)} spellCheck={false} />
      </label>
    </details>
  );
}
