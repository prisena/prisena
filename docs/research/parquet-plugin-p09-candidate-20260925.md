# P09 release candidates and automated gates, 2026-09-25

> **Later result, 2026-09-26:** the [final local native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> passed on newer candidates containing #504–#508. The receipts and pending
> statements below describe this dated pre-native checkpoint only.

**Status:** this records the exact default and A+B release candidates for
[P09 #500](https://github.com/prisena/prisena/issues/500) and the automated
gates the plan requires of a final candidate. All of those gates passed.
P09 is **not** complete. Its native matrix has not been measured: on
2026-09-25 the owner scheduled it for later, and it was not waived. The
candidates are unsigned local builds, and signing, notarization and
distribution remain separate gates.

## Environment

- **Source:** `main@0558ac56ea12d889bc477247da3e84533ab5106c`, with a clean
  tree. This commit includes the [migration cleanup](parquet-plugin-p09-migration-cleanup-20260925.md).
- **Machine:** Apple M4 Pro, macOS 27.0 (26A428).
- **Toolchain:** rustc 1.94.0 and Bun 1.4.0.

## Candidates

Each candidate was built with `bun run prisena:build -- --profile release`
using its configuration, then checked with `bun run prisena:verify` using the
same profile and configuration.

| Candidate | Configuration | Application receipt | Verified prepared receipt |
| --- | --- | --- | --- |
| Default | `build-configs/default.json` | `8ec528a2cafe8513d6894089c0c0fc4f0e15dfabdc0fc45bedebdbb0be8e2627` | `31ef0d49b6fc167ce6abcc8d0c0f5a5587753cc42ba2344b598ae30e023601f9` |
| A+B | `build-configs/parquet-verifier-development.json` | `14f3437ac43770abd3f835d676bbe6eedacd2ca8909fa6066b860776ddee5742` | `dfdee320b14aae940c309c38015f41ff6ef2f38fe4f32bb20d998373eac0f90f` |

- **Shared identities.** Both candidates carry function catalog
  `113da38d2030c28469410249566d0b3157c835174bb546abc0e35662866c7035` and the
  macOS arm64 startup contract
  `b095c185006a9ce3df0ff15febb657432dc00052a32c8d34571ba81a005300b0`.
- **Packages.** The default candidate stages one Worker package,
  `plugin-parquet`. The A+B candidate stages that same package, with a
  byte-identical executable (`e3379d6b…`), plus `plugin-parquet-verifier`.
- **Bundle on disk.** Both builds write to the same
  `application/macos-aarch64/release/` directory, so the bundle left there is
  the A+B candidate. The default receipt stays archived. Rebuilding
  `build-configs/default.json` from this commit reproduces the default bundle
  for the native matrix.

## Automated gates

| Gate | Result |
| --- | --- |
| `bun test tests` | Passed: 2,052 tests across 179 files |
| `bunx tsc -b` | Passed |
| `bun run frontend-selection:check` | Passed: all 18 profiles |
| `bun run format-plugins:check` | Passed |
| `bun run plugin-imports:check` | Passed |
| `cargo fmt --all -- --check` | Passed |
| `cargo test --workspace --locked` | Passed on rerun; see below |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed |
| `bun run format-host:check` | Passed: the host graph is engine-free on both macOS targets |
| `bun run plugin-conformance` | Passed; see below |
| `node scripts/ci/check-parquet-plugin-insertion.mjs` | Passed on `0ff2adb`, whose tree is identical to this commit's; see below |

**Workspace tests.** The first run failed in the AppKit Editor Window test,
`editor_window_configuration`, with "native window transition did not
complete". The display had turned off at 13:23:59 (`pmset -g log`). While the
display is asleep, that test's window animation cannot finish. Cargo stopped
at that binary. The source was unchanged when the whole workspace was rerun
under `caffeinate -u -d -i` with `--no-fail-fast`. The rerun passed 55 test
binaries: 813 tests passed and 3 were ignored. The custom-harness Editor Window
test also passed.

**Conformance.** The conformance run took 111 s. It covered:

- the 35 focused frontend tests;
- the Parquet Worker integration test: 11 passed, 3 ignored;
- the real staged-package suite for A plus the Open-only plugin (prepared
  receipt `84eab04d…`);
- the same suite for A plus the verifier (prepared receipt `8e83c556…`);
- the Preview-without-Query package check (prepared receipt `83ad8305…`).

**Insertion gate.** This gate was run without `--prepare`. The P06 run with
`--prepare` remains the latest staged probe-package evidence.

### Ignored tests

An ignored test counts only when it was run explicitly.

- `compiled_parquet_packages_share_only_their_own_process_and_recover_independently`
  ran with real prepared packages inside `plugin-conformance`, once for each
  second plugin, and passed.
- The two Silo remote-discovery tests need the pinned Silo environment. They
  were not run.
- These three Parquet Worker tests were not run:
  - the compute-heavy Query cancellation gate;
  - the wide-fixture Query;
  - the P08 near-capacity measurement.

## Not measured

The native matrix in #500 has not been run on these candidates:

- WKWebView File/Tool/Run/Generate;
- Editor Windows;
- multi-owner Windows;
- crash/retry;
- native A+B concurrency;
- cold and warm startup;
- first-use and chunk-failure recovery;
- the P08 bridge share at the 2 MiB result capacity;
- the representative light/dark, narrow-window, reduced-motion and keyboard
  cases.

None of these is reported as passed, and P09 stays open until they run and
pass.

## Follow-up: #498, 2026-09-25

[#498](https://github.com/prisena/prisena/issues/498) changed the Worker
result policy after these candidates were built:

- A Job's allowance is now the smaller of its operation's declaration and
  its frozen `resultPayloadMib`.
- Query operations declare the 64 MiB contract ceiling.

The default Query result capacity is therefore 8 MiB, not the 2 MiB these
candidates enforce. The native matrix must use candidates rebuilt from a
commit that includes the fix. The P08 bridge share must be measured at the
configured capacity; its linear extrapolation is about 240 ms at 8 MiB.
