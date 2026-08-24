import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  applyApplicationSettingsMutation,
  connectApplicationSettingsChanges,
  readApplicationSettings,
} from "../applicationSettings";

export type ThemeMode = "system" | "light" | "dark";
type ResolvedTheme = Exclude<ThemeMode, "system">;

interface ThemeContextValue {
  mode: ThemeMode;
  resolvedMode: ResolvedTheme;
  setMode(mode: ThemeMode): void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);
const darkModeQuery = "(prefers-color-scheme: dark)";

/**
 * Projects `appearance.mode` from the Application Settings Document. The mode
 * is an `immediate` setting: a committed change arrives through the registry
 * broadcast and applies in every Window without a restart.
 */
export function ThemeProvider({ children }: { children: ReactNode }) {
  const [mode, setModeState] = useState<ThemeMode>("system");
  const [documentRevision, setDocumentRevision] = useState(0);
  const [systemMode, setSystemMode] = useState<ResolvedTheme>(readSystemMode);
  const resolvedMode = mode === "system" ? systemMode : mode;

  useEffect(() => {
    const media = window.matchMedia(darkModeQuery);
    const update = () => setSystemMode(media.matches ? "dark" : "light");
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);

  useEffect(() => {
    let active = true;
    readApplicationSettings()
      .then((view) => {
        if (!active) return;
        setModeState(view.appearance.mode.value);
        setDocumentRevision(view.documentRevision);
      })
      .catch(() => {
        // An unavailable registry keeps the default appearance rather than
        // blocking the Workbench; the settings surface reports the failure.
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;
    connectApplicationSettingsChanges((view) => {
      setModeState(view.appearance.mode.value);
      setDocumentRevision(view.documentRevision);
    })
      .then((dispose) => {
        if (active) unlisten = dispose;
        else dispose();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = resolvedMode;
    root.dataset.themePreference = mode;
    root.style.colorScheme = resolvedMode;
  }, [mode, resolvedMode]);

  const setMode = useCallback(
    (next: ThemeMode) => {
      // Apply optimistically so the shell stays responsive, then commit. The
      // broadcast reconciles every Window with the durable state.
      setModeState(next);
      applyApplicationSettingsMutation(documentRevision, {
        kind: "setAppearanceMode",
        value: next === "system" ? null : next,
      })
        .then((view) => {
          setModeState(view.appearance.mode.value);
          setDocumentRevision(view.documentRevision);
        })
        .catch(() => {
          // A refused write (stale revision or unavailable registry) must not
          // leave the shell claiming a preference the document does not hold.
          readApplicationSettings()
            .then((view) => {
              setModeState(view.appearance.mode.value);
              setDocumentRevision(view.documentRevision);
            })
            .catch(() => undefined);
        });
    },
    [documentRevision],
  );

  const value = useMemo(
    () => ({ mode, resolvedMode, setMode }),
    [mode, resolvedMode, setMode],
  );

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme() {
  const value = useContext(ThemeContext);
  if (!value) throw new Error("useTheme must be used inside ThemeProvider");
  return value;
}

function readSystemMode(): ResolvedTheme {
  return window.matchMedia(darkModeQuery).matches ? "dark" : "light";
}
