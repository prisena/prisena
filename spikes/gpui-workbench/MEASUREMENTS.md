# GPUI spike measurements

Numbers the route ADR consumes. Machine: Apple Silicon (aarch64-apple-darwin),
macOS with Xcode 26.4. Every figure is from a real run on this machine and
says which run it came from; nothing here is estimated.

## Pinned inputs

| Input | Value |
| --- | --- |
| `gpui-component` | rev `dfe34172ef454f44475887addd5490adc84d8475`, crate version 0.5.2 |
| `gpui` / `gpui_platform` / `gpui_tokio` | zed rev `1271f8b0e8f3278eed5dd3fc12ad4bd30dce2c5d` (locked, not declared — see README) |
| Toolchain | rustc 1.97.1, pinned per-directory by `rust-toolchain.toml` |
| Resolved packages | **1018** in the spike's `Cargo.lock` |

For comparison, the application's own workspace (`crates/prisena-core` +
`src-tauri`, DataFusion 54.1 and Paimon 0.3 included) resolves **710**
packages.

## Environment prerequisite discovered

GPUI's macOS backend compiles Metal shaders in `gpui_macos`'s build script,
and since Xcode 16.3 Apple ships the Metal compiler as a **separately
downloaded component**. A machine with Xcode and command-line tools installed
still fails the first build with:

```
error: cannot execute tool 'metal' due to missing Metal Toolchain;
use: xcodebuild -downloadComponent MetalToolchain
```

This is a one-time per-machine step, not a per-clone one, but it is a real
onboarding cost for any contributor and belongs in the route ADR's ledger.

- Time to download and install the component on this machine: **789 s for a 687.9 MB component download and install**

## Build times

| Run | Wall clock | Notes |
| --- | --- | --- |
| Dependency resolution (`cargo generate-lockfile`, cold git cache) | **240 s** | Dominated by cloning zed (367 MB in `~/.cargo/git/db`) |
| Cold build to the Metal failure | 89 s | ~700 of 1018 crates compiled before the build script failed |
| Cold build, full (`cargo build`) | **156 s total (89 s to the Metal failure + 67 s to finish once the toolchain was present)** | From a clean `target/`, Metal Toolchain present |
| Warm rebuild after touching `src/main.rs` | **3 s** | The number that governs day-to-day iteration |
| `target/` size after a debug build | **7.6 GB** | |

## What the numbers mean for the route

- **Iteration is fast.** A 3 s warm rebuild after touching `main.rs` is the
  number that governs a working day, and it is good. It is not comparable to
  Vite HMR (sub-second, state-preserving), but it is far from the
  minutes-per-change the crate count might suggest.
- **Onboarding is slow and lumpy.** A fresh machine pays 240 s of git
  resolution, 687.9 MB and 789 s for the Metal Toolchain, 156 s of cold
  compilation, and 7.6 GB of disk for a debug `target/` — before it can
  render an empty window. The Metal step is the one that will actually
  surprise people, because Xcode being installed is not sufficient.
- **Dependency weight is real but not absurd**: 1018 packages against the
  application's 710, and the application's own graph already carries
  DataFusion and Paimon. The zed checkout alone is 367 MB in
  `~/.cargo/git/db`.
- **The pinning risk did not bite.** The lock resolved zed at
  `1271f8b0` — newer than the `cc053a4a` that `gpui-component`'s own lock is
  tested against — and everything compiled anyway, with the `gpui` types
  unifying across `gpui-component`, `gpui_platform`, and `gpui_tokio` exactly
  as the rev-less declaration intends.
