# ADR-0072: Generate the app icon before every Tauri launch

- **Status:** Accepted and implemented on 2026-08-24
- **Relates to:** ADR-0047, ADR-0048, and ADR-0058

> **Build lifecycle update, 2026-09-21:** ADR-0144 replaced Tauri CLI hooks with
> the Application Build Plan. Its `dev` and `build` phases now compile the icon
> before the host, and Tauri explicitly names the generated `AppIcon.icns` and
> derived `AppIcon.png`. Identical outputs retain their mtimes. The historical
> hook commands below explain the original fix; use `bun run dev` today.

## Context

The editable `src-tauri/AppIcon.icon/` document is tracked while every compiled
file under `src-tauri/icons/` is intentionally ignored. Production build already
ran `bun run icon`, but development ran only Vite before Tauri codegen. A fresh
worktree could therefore have no `AppIcon.icns` at the moment the debug context
was generated and could launch with a generic framed application icon or reuse
stale icon bytes.

Tracking compiled icon resources would create a second source of truth and
contradict the accepted Icon Composer ownership boundary. Relying on developers
to run an undocumented manual command would leave clean worktrees nondeterministic.

## Decision

Keep `src-tauri/AppIcon.icon/` as the sole tracked source and keep
`src-tauri/icons/` entirely ignored. Set Tauri's `beforeDevCommand` to
`bun run icon && bun run dev`, matching the already-established production
ordering. Icon compilation must finish successfully before Vite and Rust dev
compilation begin.

Tauri's bundle configuration continues to name only `icons/AppIcon.icns` and
the separately allowlisted `icons/Assets.car` resource. No generated image is
committed.

## Evidence

`tests/tauri-window-config.test.ts` fails if either dev or build stops compiling
the tracked icon before use. `tests/app-icon-generation.test.ts` verifies the
source geometry and that actool emits non-empty ICNS/CAR artifacts. A real
`bun run tauri dev` run showed icon compilation before Vite and Cargo, and the
resulting debug executable contained the exact generated 54,272-byte ICNS byte
sequence.
