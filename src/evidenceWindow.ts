import {
  DEFAULT_SETTINGS_VIEW,
  connectApplicationSettingsChanges,
  readApplicationSettings,
} from "./applicationSettings";

/**
 * How many rows one bounded evidence window asks for.
 *
 * The readers that need this number are request builders, not components — a
 * default parameter in `src/api`, a route's initial account request — so it
 * cannot arrive through React context. It is cached here instead and refreshed
 * from the settings document, which is the same shape `ThemeProvider` uses for
 * appearance: read once at boot, then follow the change event.
 *
 * Reading it through a function rather than exporting the number is what makes
 * a default parameter pick up a committed change: `limit = evidenceWindowRows()`
 * is evaluated per call, `limit = EVIDENCE_WINDOW_ROWS` once at module load.
 *
 * `null` means "not read yet" rather than a second copy of the default. It has
 * to be resolved lazily: `applicationSettings` reaches `isTauri` through
 * `src/api`, which reaches back here, so touching `DEFAULT_SETTINGS_VIEW` while
 * this module is still evaluating would read it before it exists.
 */
let cached: number | null = null;

export function evidenceWindowRows(): number {
  return cached ?? DEFAULT_SETTINGS_VIEW.evidence.windowRows.value;
}

/**
 * The bound a reader refuses to exceed for one request, independent of the
 * setting. A committed window longer than this would have every request
 * rejected, so the ceiling stays where the readers put it.
 */
export const MAX_EVIDENCE_WINDOW_ROWS = 500;

/**
 * Starts following the setting. Called once from the Workbench entry point;
 * safe to call again, since a second call simply re-reads.
 *
 * A failed read keeps the registered default rather than blocking a window from
 * being requested at all — the settings surface is where that failure is
 * reported, and a reader with no window is worse than one with the default.
 */
export function followEvidenceWindowSetting(): () => void {
  let active = true;
  let unlisten: (() => void) | undefined;

  readApplicationSettings()
    .then((view) => {
      if (active) cached = view.evidence.windowRows.value;
    })
    .catch(() => undefined);

  connectApplicationSettingsChanges((view) => {
    if (active) cached = view.evidence.windowRows.value;
  })
    .then((stop) => {
      if (active) unlisten = stop;
      else stop();
    })
    .catch(() => undefined);

  return () => {
    active = false;
    unlisten?.();
  };
}

/** Resets the cache between tests, back to "not read yet". */
export function resetEvidenceWindowRows(): void {
  cached = null;
}
