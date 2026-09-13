# Measured static adapter comparison

The injected host and Tauri shell remained Fresh after a real Paimon
implementation change. The direct host and shell rebuilt. Both static
executables still rebuilt/linked and produced the same native evidence.
This establishes a compilation seam without a worker process.

| Scenario | Direct dependency | Injected adapter |
| --- | ---: | ---: |
| Independent compiler-cold target | 171.74 s | 163.37 s |
| No source change | 0.70 s | 0.58 s |
| Paimon membership implementation change | 4.32 s | 3.60 s |

One serial sample per scenario on Apple M2 Max, 12 logical CPUs, 96 GiB memory,
Rust 1.94.0 and dev.debug=1. Dependency sources were cached; targets were
independent. Direct ran first. These samples do not establish a repeatable
cold-build speed difference.

For the implementation change, Cargo reported:

| Compiler unit | Direct | Injected |
| --- | ---: | ---: |
| Real prisena-paimon leaf | 1.40 s | 1.38 s |
| Paimon adapter | 0.51 s | 0.50 s |
| Small Session registry | 0.37 s | Fresh |
| Real Tauri command shell | 0.58 s | Fresh |
| Final executable job | 1.65 s | 1.65 s |

Compiler jobs overlap through pipelining, so their durations are not additive.
The executable job includes compilation/linking; it is not a linker-only timer.
The 0.72-second wall difference belongs to these small hosts, not the production
core or native shell.

A separate [actual full-application control](FULL_APPLICATION_CONTROL.md)
measured the identical helper change at 9.25 s: Paimon 1.32 s, core 2.78 s,
Tauri library 4.44 s and final executable 1.77 s, with the shared model and other
formats Fresh. This anchors the current downstream cost without claiming a
production extraction or treating the historical shared-model change as an
implementation-only edit.

The exact mutation replaces BTreeSet membership with HashSet membership in
Paimon's first-seen distinct helper. Its output Vec and traversal order remain
unchanged. All native Current Revision, target/partition/bucket Quick Look,
Query values/counts/batches and reference relationships matched across both
compositions before and after. The production showcase deletion-vector oracle
returned 1/a1, 2/b2, 3/c1 and count/sum 3/6. Generated Tauri IPC also rejected
renderer path arguments, writes, closed Sessions and unsupported external-child
fixtures. Each Query retained its exact executed plan; varying native metrics
remain in raw reports rather than being compared as constants.

The copied Paimon source was restored, and production source stayed untouched.
The final binaries were 307,663,712 and 307,720,584 bytes. There is one engine in
each static executable. The shared-contract-change scenario is unmeasured;
the historical branch transition also changes the shared Quick Look model.

[measurement.json](measurement.json) retains sampled times, Cargo Fresh flags,
compiler sections, source hashes and runtime gate results. Reproduction commands
and limitations are in [README.md](README.md). Raw HTML timing and native JSON
evidence remain under the ignored disposable results path recorded in the JSON.
This proves the excluded route, not production extraction or native GUI acceptance.

Final validation passed: both native IPC fixture matrices before and after the
refactor; the paired Cargo Fresh assertions; workspace all-target Clippy with
warnings denied; Rust formatting; and Python syntax checks. Every compiled Rust
source and package manifest still matches the reviewed source snapshot.
