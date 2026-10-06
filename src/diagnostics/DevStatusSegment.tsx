import { useEffect, useState, useSyncExternalStore } from "react";
import { useI18n } from "../i18n";
import { devStatusStore, type DevStatusStore } from "./devStatusStore";
import { attemptSummary, devStatusDetail, frameSummary, isDevStatusShortcut } from "./devStatusLine";
import { frameMonitor, type FrameMonitor, type FrameSecond } from "./frameStats";

const NO_FRAMES = (): FrameSecond | null => null;
const NO_SUBSCRIPTION = () => () => {};

/**
 * The development build's performance line in the Status Bar: the latest
 * Open, Preview or Query attempt's measured stages and the last second of
 * this Window's animation frames. Clicking it or `⌥⌘P` hides it for the
 * session; a hidden line runs no frame loop. Nothing is persisted.
 */
export function DevStatusSegment({
  store = devStatusStore,
  monitor = frameMonitor,
}: {
  store?: Pick<DevStatusStore, "subscribe" | "getSnapshot">;
  monitor?: Pick<FrameMonitor, "subscribe" | "getSnapshot">;
}) {
  const { t, formats } = useI18n();
  const [shown, setShown] = useState(true);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !isDevStatusShortcut(event)) return;
      event.preventDefault();
      setShown((value) => !value);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
  const status = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  // Subscribing starts the frame loop, so a hidden line does not subscribe.
  const framesSnapshot = shown ? monitor.getSnapshot : NO_FRAMES;
  const frames = useSyncExternalStore(shown ? monitor.subscribe : NO_SUBSCRIPTION, framesSnapshot, framesSnapshot);
  const latest = status.latest[0];
  return (
    <span
      className="status-bar__item status-bar__dev"
      data-tone={shown && frames !== null && frames.over50Ms > 0 ? "warning" : undefined}
    >
      <button
        type="button"
        className="status-bar__dev-toggle"
        aria-expanded={shown}
        aria-keyshortcuts="Alt+Meta+P"
        title={shown ? devStatusDetail(status, frames, t, formats) : t("devStatus.show")}
        onClick={() => setShown((value) => !value)}
      >
        <span className="visually-hidden">{t("devStatus.name")}</span>
        {shown ? (
          <>
            <span className="status-bar__dev-job">
              {latest ? attemptSummary(latest, t, formats) : t("devStatus.noJob")}
            </span>
            <span className="status-bar__dev-frames">{frameSummary(frames, t, formats)}</span>
          </>
        ) : (
          <span aria-hidden="true">{t("devStatus.collapsed")}</span>
        )}
      </button>
    </span>
  );
}
