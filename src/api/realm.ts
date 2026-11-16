declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

/**
 * Whether this bundle runs inside the Tauri shell. A leaf module, so settings
 * and other boot-time readers can ask without importing the whole API facade.
 */
export const isTauri = () => (
  typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__)
);
