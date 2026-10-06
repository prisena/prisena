/**
 * Development diagnostics: the Status Bar's performance line and what feeds
 * it. Vite's dev server (`bun run dev`, `bun run dev:browser`) defines
 * `__PRISENA_DIAGNOSTICS__` true unless `PRISENA_DEV_STATUS=0`; every build
 * (`bun run build`, `app:build`, `tauri build --debug`) defines it false, so
 * the code it guards is removed from the bundle (`vite.config.ts`).
 */
declare const __PRISENA_DIAGNOSTICS__: boolean;

/** Whether this realm shows and feeds the development performance line. */
export const DEV_DIAGNOSTICS: boolean = typeof __PRISENA_DIAGNOSTICS__ !== "undefined"
  && __PRISENA_DIAGNOSTICS__;
