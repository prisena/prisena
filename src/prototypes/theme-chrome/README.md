# Theme and chrome boundary prototype

> Decision: deferred. The production ThemeProvider and current window chrome
> remain authoritative. Archive when a chrome ADR selects a direction, or
> delete it if no chrome redesign milestone is scheduled.

This throwaway, browser-only prototype asks which macOS window chrome boundary
Prisena should adopt. It uses static mock evidence and does not call Tauri or an
inspection backend.

Run it with:

```bash
bun run dev
```

Then open:

```text
http://127.0.0.1:1420/theme-chrome-prototype.html?variant=E
```

Use the floating switcher or the Left and Right Arrow keys to compare variants
`A` through `E`. Start with `D` for an edge-to-edge macOS 27 structure, or `E`
for an Xcode 27-inspired full-window theme flow:

```text
http://127.0.0.1:1420/theme-chrome-prototype.html?variant=D
http://127.0.0.1:1420/theme-chrome-prototype.html?variant=E
```

Appearance, theme pack, background intensity, density, and accessibility
controls are intentionally session-only. Variants `A` through `C` are retained
as the traditional baseline that motivated `D` and `E`.
