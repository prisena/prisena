import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";

export type ThemeMode = "system" | "light" | "dark";

export const accentOptions = {
  blue: { preview: "#2f80d0" },
  cyan: { preview: "#168da0" },
  violet: { preview: "#7b61c8" },
  amber: { preview: "#b36b13" },
} as const;

export type ThemeAccent = keyof typeof accentOptions;
type ResolvedTheme = Exclude<ThemeMode, "system">;

interface ThemeContextValue {
  mode: ThemeMode;
  resolvedMode: ResolvedTheme;
  accent: ThemeAccent;
  setMode(mode: ThemeMode): void;
  setAccent(accent: ThemeAccent): void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);
const darkModeQuery = "(prefers-color-scheme: dark)";

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [mode, setMode] = useState<ThemeMode>("system");
  const [accent, setAccent] = useState<ThemeAccent>("blue");
  const [systemMode, setSystemMode] = useState<ResolvedTheme>(readSystemMode);
  const resolvedMode = mode === "system" ? systemMode : mode;

  useEffect(() => {
    const media = window.matchMedia(darkModeQuery);
    const update = () => setSystemMode(media.matches ? "dark" : "light");
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = resolvedMode;
    root.dataset.themePreference = mode;
    root.dataset.accent = accent;
    root.style.colorScheme = resolvedMode;
  }, [accent, mode, resolvedMode]);

  const value = useMemo(
    () => ({ mode, resolvedMode, accent, setMode, setAccent }),
    [accent, mode, resolvedMode],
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
