# Measured static adapter comparison

Status: current hardened run-4 evidence recorded on 2026-09-14. Run-4
supersedes the provisional run-3 record and includes the deterministic typed
failure lifecycle test in its complete source manifest.

The injected host and Tauri shell remained Fresh after a real Paimon
implementation change. The direct host and shell rebuilt. Both static
executables relinked and produced the same native evidence. This establishes a
compilation seam without a worker process.

| Scenario | Direct dependency | Injected adapter |
| --- | ---: | ---: |
| Independent compiler-cold target | 149.87 s | 143.60 s |
| No source change | 0.40 s | 0.40 s |
| Paimon membership implementation change | 3.72 s | 3.11 s |

One serial sample per scenario on Apple M2 Max, 12 logical CPUs, 96 GiB memory,
Rust 1.94.0 and dev.debug=1. Dependency sources were cached; targets were
independent and contained no compiler artifacts. Direct ran first. These
samples do not establish a repeatable cold-build speed difference.

For the implementation change, Cargo reported:

| Compiler unit | Direct | Injected |
| --- | ---: | ---: |
| Real prisena-paimon leaf | 1.23 s | 1.20 s |
| Paimon adapter | 0.44 s | 0.45 s |
| Small Session registry | 0.32 s | Fresh |
| Real Tauri command shell | 0.50 s | Fresh |
| Final executable job | 1.55 s | 1.50 s |

Compiler jobs overlap through pipelining, so their durations are not additive.
The executable job includes compilation/linking; it is not a linker-only timer.
The 0.61-second wall difference belongs to these small hosts, not the production
core or native shell.

A separate [actual full-application control](FULL_APPLICATION_CONTROL.md)
measured the identical helper change at 9.25 s: Paimon 1.32 s, core 2.78 s,
Tauri library 4.44 s and final executable 1.77 s, with the shared model and other
formats Fresh. That control compiled no comparison-spike Rust code, so the
contract and test hardening did not invalidate it. It anchors the current
downstream cost without claiming a production extraction or treating the
historical shared-model change as an implementation-only edit.

The exact mutation replaces BTreeSet membership with HashSet membership in
Paimon's first-seen distinct helper. Its output Vec and traversal order remain
unchanged. All native Current Revision, target/partition/bucket Quick Look,
Query values/counts/batches and reference relationships matched across both
compositions before and after. The production showcase deletion-vector oracle
returned 1/a1, 2/b2, 3/c1 and count/sum 3/6. Generated Tauri IPC also rejected
renderer path arguments, writes, closed Sessions and unsupported external-child
fixtures. Each Query retained its exact executed plan; varying native metrics
remain in raw reports rather than being compared as constants.

The run-4 source manifest enumerated 139 files and has SHA-256
`e941ec9a95223aff7cee2361036ad69210b71e20c9b1c0ae1d93813e71b4dfc5`.
It includes the typed lifecycle test source at
`397037282d227e21cd7f7f0e8695e947236b04e8642e0f598edceed395972b6d`.
The driver verified the exact file set and every hash before the first build,
after the before-smoke, immediately before mutation, after the after-smoke with
only `crates/prisena-paimon/src/quick_look.rs` overridden, and after restoration.
The restored Paimon source again matched
`a7094d4b479b7b96e12b30ca18ed0d9b14516e4a93157ab1f59113166363b37c`.
A concurrent source change stops restoration instead of being overwritten.

The neutral contract returns a typed Session-usability failure. The registry
drops a Session from that type rather than error-message text, and the Tauri
boundary exposes only its safe message. A deterministic generated-command test
uses a fake Factory/Session to prove that reusable failure leaves the Session
probe resolvable, typed discard removes it, and both errors equal their safe
messages. It passed directly and again in the complete locked workspace test;
there is no timed wait.

The changed binaries were 307,669,568 and 307,726,984 bytes. There is one engine
in each static executable. The shared-contract-change scenario remains
unmeasured; the historical Paimon transition also changes the shared Quick Look
model.

[measurement.json](measurement.json) is the sanitized schema-v2 projection of
run-4. It retains sampled wall/resource values, Cargo Fresh flags, relevant
compiler units, six timing-report hashes, implementation/test source hashes, all
five source-verification checkpoints, runtime gates and the focused lifecycle
result. Machine paths are represented by `<disposable-root>` roles. Raw HTML
and native JSON remain under that ignored disposable results path. The primary
evidence documents are post-run projections and are listed separately from
compiled/test source identity.

Final validation passed: both native IPC fixture matrices before and after the
refactor; paired Cargo Fresh assertions; the focused lifecycle test; locked
workspace tests/doc-tests; workspace all-target Clippy with warnings denied;
Rust formatting; Python syntax; JSON parsing; and diff/absolute-path checks.
This proves the excluded static route, not production extraction, native GUI
acceptance, contract-change isolation, remote behavior, cancellation, or
distribution.
