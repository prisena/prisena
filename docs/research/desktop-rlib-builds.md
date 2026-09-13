# Desktop rlib-only build experiment

Follow-up to merged PR #257, requested in [issue #259](https://github.com/prisena/prisena/issues/259).
The macOS executable uses the Rust library directly; the package now emits only
`rlib`, omitting unused `staticlib` and `cdylib` products. This is an output
selection change, not a dependency inversion or plugin loader.

## Paired observations

All samples use the merged timing harness, Apple M2 Max / 12 logical CPUs /
96 GiB RAM, Rust/Cargo 1.94.0, `dev.debug=1`, and the debug hook from PR #257.
The same dedicated source path and target directory are used throughout.
Dependencies and Generator resources were already present; this experiment
does **not** measure fresh-target cold compilation.
The JSON uses `<measurement-checkout>` and `<measurement-target>` as stable
roles in place of the machine's absolute paths.

| Scenario | staticlib + cdylib + rlib | rlib only |
| --- | ---: | ---: |
| Unchanged native build after conditioning | 12.14 s | 9.87 s |
| Paimon parent-to-child transition | 33.88 s | 30.42 s |
| Cargo portion of that transition | 27.80 s | 24.65 s |
| Paimon compiler unit in that transition | 2.54 s | 2.47 s |
| core compiler unit in that transition | 9.95 s | 10.06 s |
| Tauri library compiler unit in that transition | 11.68 s | 10.17 s |
| Final application binary compiler unit | 1.88 s | 1.81 s |

The measured unchanged saving is 2.28 s and the measured transition saving is
3.47 s. These are single samples, not confidence intervals. In particular,
removing extra products does not remove the roughly ten-second shell compiler
job or the core invalidation chain. Compiler units can overlap and include
linking where applicable; the table is not a linker-only breakdown.

The first original-output invocation after the earlier session took 19.01 s;
the immediate repeat was 12.14 s. The first crate-type conversion took 21.24 s
and its unchanged repeat 9.87 s. These initial/conditioning samples remain in
the [JSON observations](desktop-rlib-builds.json), separately from warm calls.
Do not present the one-off conversion cost as an unchanged build.

## Source and sequence

The controlled source pair is parent
`8b03c33b6a36e0385037c4d6df630b93ec9a8a5d` to child
`6a02da8f4d2d1ba08c95f0f1eccd36948fbe1bd2`, matching the earlier Paimon scenario.
The hook patch is present for every sample and `CARGO_PROFILE_DEV_DEBUG=1`
holds the profile constant. Only `src-tauri/Cargo.toml`'s crate-type list changes
between the two compositions.

After the unchanged samples, the parent is compiled with rlib-only output,
then the child is measured. The original output list is restored, the same
parent is compiled again, and the same child is measured. Conditioning runs
are retained separately. No benchmark builds ran concurrently.

This historical source pair changes the shared Quick Look model as well as
Paimon implementation code. It is a contract-changing branch scenario, not
evidence that a Paimon-only implementation edit must rebuild an isolated host.
The static adapter comparison tracks that separate question in issue #260.

For reproduction, use `scripts/measure-dev-build.mjs` with:

```bash
node scripts/measure-dev-build.mjs --label chosen-label \
  --cwd /path/to/disposable-checkout --output-dir /path/to/new-report-directory \
  --cargo-target-dir .scratch/target --env CARGO_PROFILE_DEV_DEBUG=1 \
  -- bun run tauri build --debug --no-bundle -- --timings
```

Keep source path, target, hook, profile and compiler context fixed during the
comparison. Use a distinct output directory for every command. The JSON stores
commands, dirty instrumentation state, unit durations and SHA-256 hashes of
the raw Cargo timing HTML retained in `.scratch/format-plugins-wayfinder/build-runs/`.

## Current-source verification and scope

The implementation branch is based on merged commit
`67b30359706d10e01f0ca921468cf2de9b91667c`, which includes later Quick Look work
beyond the historical pair. Its real `tauri build --debug --bundles app` succeeds
with rlib-only output and both resource verification hooks. `otool -L` confirms
the generated `.app` executable has no `libprisena_lib` dynamic dependency.
The current application's actual library harness also passes: **58 tests,
0 failures, 1 existing ignored native test**, using the locked custom-protocol
build. No new test merely restates the crate-type list.

Reusing the historical target for that different checkout initially exposed
stale model metadata: Avro saw the historical model API rather than the current
source. Invalidating only `prisena-model` artifacts in this task's scratch
target corrected the validation build. No source workaround was applied, no
timed sample was overwritten, and the owner's root target was untouched.
Separate checkout targets avoid that cross-checkout cache hazard.

The manifest/lock dependency identities and runtime implementation are unchanged.
The current product is macOS desktop only; an external/mobile consumer requiring
another library kind would need an explicit new output and validation decision.
This debug bundle is functional build evidence, not signed distribution or
native Window acceptance.
