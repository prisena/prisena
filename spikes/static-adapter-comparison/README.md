# Static Paimon adapter comparison

This excluded workspace compares two real static compositions of the same
local Paimon implementation. It does not change the application or claim a
production extraction. Both link one DataFusion engine and execute the same
generated Tauri command through Tauri's MockRuntime IPC harness. This is not
native Window or WKWebView acceptance.

The checked-in [static timings](MEASURED.md) are the current hardened run-4
cohort. Its complete source manifest includes the typed failure contract,
generated-command lifecycle test and restoration guard used by the passing build,
runtime and validation gates. The separate full-application control compiled no
comparison-spike Rust code.

The direct host constructs its Paimon adapter. The injected host accepts a
neutral Factory; only its final executable constructs the adapter:

    direct executable -> shell-direct -> core-direct -> Paimon adapter -> contract

    injected executable -> shell-injected -> core-injected -> contract
                        -> Paimon adapter ----------------> contract

The host registry and generated command implementations are identical shared
source files, compiled into two different crates. The direct crate imports the
adapter constructor; the injected crate receives an Arc<dyn Factory>. This is
dependency inversion inside one executable, with no worker, FFI or dylib.

The adapter uses the existing Paimon leaf's complete local capture and final
standalone remeasurement/sealing. It projects Current Revision and target,
partition and bucket Quick Look from that arena. The real pinned Paimon provider
validates source/snapshot witnesses before and after the Query leaf executes
and fully drains its exact physical plan. Successful queries have distinct Run
identities. Results retain at most 32 rows, 64 columns and 8 MiB serialized
replies. The accounted engine pool is 256 MiB with disk spill disabled; this is
not a whole-process memory bound.

The native harness grants one fixture directory at construction. Renderer
arguments cannot choose a path. The serialized registry owns Session lifetime
and permits one operation at a time. Adapter failures carry a minimal typed
Session-usability outcome; the registry discards a Session only from that outcome,
while the Tauri boundary exposes only its safe message. SQL uses production
read-only SQLOptions.
Fixtures containing external ORC/Avro children are explicitly rejected because
their composition and whole-Workbench publication remain in production core.
Remote sources, multi-Window ownership, process-wide admission, cancellation,
signed packaging and frontend migration are outside this experiment.

Build and exercise both compositions:

    cargo build --locked --offline -p comparison-direct -p comparison-injected
    python3 smoke.py target target results/smoke

The smoke uses partitioned_buckets and showcase_pk_dv. It checks actual Tauri
IPC; native target/partition/bucket evidence; aggregate count versus fully
drained rows; the existing production showcase DV oracle 1/a1, 2/b2, 3/c1; write
rejection; retained evidence stability; close behavior; and external-child
rejection. Raw reports retain ephemeral native references and plan metrics.
Comparison only normalizes native arena/session prefixes and excludes variable
plan metrics; it preserves reference relationships and order.

Create a disposable source copy for build measurements:

    python3 prepare.py disposable/run-1
    python3 disposable/run-1/spikes/static-adapter-comparison/benchmark.py

Preparation copies the actual five leaf/model/capture crates and three fixtures,
records the exact file set and each source SHA-256, and narrows only workspace
membership. The benchmark verifies that closed inventory before the first build,
before mutation, after each smoke, and after restoration. Each
composition has an independent cold target. The existing measure-dev-build
harness records cold/warm and implementation-change Cargo timings, logs and
artifact freshness. Builds run sequentially with dev.debug=1, direct first, with
one sample per scenario. These are compiler-cold targets with cached source
dependencies, not cold OS caches or network/download timings. The disposable
source manifest and mutation patch identify its exact source; Git context in
the generic harness refers to the enclosing repository, not the copied files.

The implementation change is a real, output-preserving Paimon Quick Look
refactor: its first-seen distinct helper uses HashSet membership instead of
BTreeSet membership, retaining the output Vec's order. The exact patch is saved,
outputs are compared before/after, and copied source is restored in a `finally`
block only while it still equals the exact benchmark mutation. Any concurrent
source change is reported and preserved. This disposable benchmark never mutates
the source repository from which `prepare.py` copied its cohort.

Success requires injected host/shell crates to remain Fresh while direct
host/shell crates rebuild. The final executable still relinks. This miniature
host does not measure the application's 9.1-second core or 10.2-second shell;
those costs cannot be claimed as recovered. The historical Paimon transition
also changes the shared Quick Look contract, so a contract-change comparison
is explicitly unmeasured. Private implementation isolation does not imply
immunity to changes in interfaces a consumer imports.
