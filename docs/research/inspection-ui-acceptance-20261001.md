# Inspection UI verification, 2026-09-30 / 2026-10-01

This scoped pass covers the ten inspection UI annotations. Automated checks
began on 2026-09-30; native observations continued after midnight on
2026-10-01 (Asia/Shanghai). It is a debug smoke, not release or distribution
acceptance.

## Tested source and environment

- Git base: `4abd6f691885bb5336a36f76982140a55cd584ad`, plus the working-tree
  changes to Document/Tool presentation, breadcrumb matching, byte selection,
  Arrow headers, metric hit targets and the native hover presenter. No commit
  or push was made during verification, which preceded PR publication.
- Default selection: `build-configs/default.json`, plugin `parquet`, Worker
  build `15c1cc453649130d`. The Host described the adjacent real Worker; native
  Open and Query subsequently showed one ready Worker.
- macOS 27.0 (`26A428`), Apple Silicon, Rust 1.98.1, Bun 1.4.2.
- Fresh debug Host and Worker copied into a disposable locally ad-hoc-signed
  `Prisena Inspection Smoke.app` under `/private/tmp/prisena-hover-smoke-kpxfhcvw/`.
  The Host was built with a separate test configuration identifier
  `app.prisena.hover-smoke-20260930`; the final bundle's identifier was
  `app.prisena.inspection-smoke-20261001`. Its native WebView loaded
  `http://localhost:1420/`. System appearance was restored after testing.
- Fixture: the unchanged `test-data/prisena-demo.parquet`, 346,300 bytes,
  SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
  Native Revision `rev·55ee1a253d08b978` is the path/stamp binding, not this hash.

## Automated results

Passed: `bun run build`, 1,376 Bun tests, 504 Rust tests including doctests,
`cargo fmt --all -- --check`, workspace Clippy with warnings denied,
`wire:check`, `format-plugins:check`, `marks:check`, `frontend-selection:check`,
`format-host:check` and `default-worker:check`. The final focused UI pass
covered 84 tests. `dist` contains no Browser Mock recording.

New regressions exercise the real placeholder-descriptor breadcrumb pattern,
native hover text/coordinate bounds and unknown fields, coalesced motion,
ordered dismissal, stale-picture disposal, native refusal fallback, and hover
placement at screen/viewport edges. The placeholder breadcrumb test failed
before the fix and passed afterwards.

Initial sandboxed attempts could not use Xcode services or local stub-server
ports. The affected checks passed outside that sandbox. A temporary wrapper
bundle and native-window inventory calls also produced tool timeouts; those
attempts are excluded from the UI pass below. The standard signed temporary
bundle was then opened and exercised through native computer use. Existing
debug linker `__eh_frame` and Vite chunk-size notices remain; they are not a
distribution or performance-budget claim.

## Observed UI results

| Case | Result |
| --- | --- |
| Real native picker and Open | Passed: opened the tracked fixture; 6,000 rows, 12 Row Groups and 15 physical leaves were visible |
| Column breadcrumb | Passed in Browser Mock and native: Overview crossing → Row Group #1 / `vendor_id` → Dictionary Page #0 → `vendor_id` returned to the already-projected Column Chunk |
| Removed pointer sections | Passed: Preview/Physical entries/Properties pointer sections and repeated `decoder native` card footers were absent; the reads remained in the subject bar or their Tool |
| Physical entries action | Passed natively: Page #1's subject-bar action revealed the Tool, showing retained 100, `ENTRY LIMIT REACHED`, and window 0–99 of 128 |
| Dictionary Page | Passed: native detail loaded; Browser Mock's Physical entries Tool explicitly retained the unavailable reason rather than inventing entries |
| Byte selection | Passed: Browser Mock `+0006` highlighted ASCII `a`; native Page #1 `+0006` / `5D` highlighted ASCII `]`, with decimal 93 in the readout |
| Preview | Passed natively: Page Preview 0–49 → 50–99 of 128; file Preview 0–49 of 6,000 with 13 retained columns, real values and metadata links |
| Query / shared Arrow header | Passed: native `SELECT COUNT(*) AS rows FROM data;` produced a new Run with one retained row, value 6,000 |
| Native hover | Passed: activating the `note` column head showed an AppKit reading while keyboard focus remained on that grid head; navigation dismissed it. The reading extended past the main frame's right edge. The screenshot API crops to the main frame, so the out-of-frame portion is outside its captured image |
| Browser hover | Passed at 1080×700: keyboard focus showed a body portal above the editor/Outline boundary, z-index 1,000, within the viewport; edge flipping also passed unit checks |
| Figure cursor | Passed: hit testing the Row Groups and Schema numbers resolved to their actual button overlays with computed cursor `pointer`; the global enabled-button cursor rule had to be overridden |
| Appearance and minimum size | Passed: native System/light and Dark observations; Browser Mock Preview and Physical entries at 1080×700, plus the annotated 1607×968 layout |

The final CSS specificity polish was checked in Browser Mock after the native
pass: selecting an alternating row retained its accent background, and the
Row Group metadata header retained its distinct purple tint. This last colour
check was not repeated in the native app after the Mac locked.

Screenshots were saved in the temporary test root as `native-file-preview.jpg`,
`native-page-preview.jpg` and `browser-minimum-dark.jpg`. Native captures show
`NATIVE EVIDENCE`; Browser Mock remains labelled. System appearance and the
browser viewport were restored. The Mac locked during final UI cleanup, so
the known idle temporary Host and Worker were stopped by PID; this is not a
native Window-close/drain observation.

Tracked copies for PR review:

![Native file Preview](../assets/inspection-ui-20261001/native-preview.jpg)

![Browser Mock minimum-window dark Preview](../assets/inspection-ui-20261001/minimum-dark.jpg)

Not run in this pass: native Generate/cancellation, remote/vault flows,
cross-window replay, the complete fullscreen/multiple-display/layout matrix,
x86_64 UI, release bundling, notarization or Gatekeeper acceptance. Existing
acceptance of those cases is not extended by this report.
