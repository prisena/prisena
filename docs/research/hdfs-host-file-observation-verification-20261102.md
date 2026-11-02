# HD-10 Host file observation: source and component verification

**Status:** the internal implementation, synthetic tests, strict checks and Host
graph gate pass. The owned-fixture `needBlockToken=false` protocol check passed
before and after the funding review correction below. Independent re-review
closed the P2 with no new P1/P2 findings. This does not
enable application HDFS Open, a Reader, DataNode body access or native acceptance.

The initial component-tested code is `d94466af9b196c014c58267dd79411c88cb18b8f`,
rebased onto main `a8d8612d` after the WP14 contract increment. The first
protocol run used `06ecbdc4` (only documentation after that code). Funding review
then found a P2; the corrected code and second protocol run are bound to
`62bf92ae87a2e7c9b9522d3ed3cda961e112f52d`. The narrow Host storage choice is
[ADR-0248](../decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md),
implementing ADR-0245 D-H12/17 without weakening the Reader Storage contract.

## Implemented boundaries

- `NnClient::get_located_file_info(path, need_block_token)` uses the original
  contained native scope, checked method/call/client correlation, and existing
  RPC/GSS transport. The 8 MiB logical response is admitted before reassembly,
  retains its original payment after connection close and supplies no decoded
  witness or source authority by itself.
- The separate `HostObservationRequest`/`host_requirements`/`observe_host` leaf
  API borrows immutable wire and prepaid caller scratch. It checks complete
  content, all locations, redundant tail and configured mappings, and requires
  explicitly empty token fields. It exposes no token getter. Reader
  `ObservationRequest`/`observe` still requests and requires valid block tokens;
  the owning `Funding`/`Storage` contract is unchanged.
- Core pays the exact requested Box-slice Layout before allocation, initializes
  every element before one narrow `assume_init`, and retains the
  original Permit through actual Box free. This is the distinct Host contract,
  **not** a Vec implementation of the Reader's stronger complete-backing
  contract. Decoded scratch, retained witness and result quotes jointly obey
  16 MiB; raw/GSS/configuration owners retain separate original payments under
  the unchanged 128 MiB operation / 256 MiB aggregate ceilings. D-H2 allocator,
  runtime and physical-RSS residuals remain explicit.
- Full retained content equality includes File ID, length, mtime and every
  ordered pool/block/generation/offset/length member, excluding access metadata.
  All referenced main/tail mappings freeze their configured numeric service
  endpoints. Until HD-9, a configured DN connect hostname is rejected before
  acquisition; no ambient DNS or DN connection occurs here.
- The existing dedicated HDFS process driver owns typed Check/Observation
  results in its same fixed 32-slot mailbox. Its real producer, original vault
  drain, quarantine and actual join remain mandatory; the Check facade is
  unchanged. Bounded synchronous decode runs only on that dedicated runtime,
  with checkpoints between finite passes and per admitted/copied block. There
  is no detached blocking task. Publication rechecks current Window,
  Connection/Revision/Binding and expiry; HD-15 must still supply Root/source
  authority and activation.
- Activation gets a fresh 15-second Host account. Reading preparation instead
  borrows the original `ReadingOperationAccount`, preserving its deadline,
  spending and aggregate owners while clamping this Host phase to at most
  15 seconds. Draining the Host phase leaves the original reading account open;
  normal Check/discovery drain still closes its own operation account.

## Initial component checks

Rust **1.98.1**, macOS **27.0.1 (26A434), arm64**. The shared target was used
only during the coordinator's exclusive leases; tracked Rust mtimes were
refreshed first and compiler output named this HD-10 worktree. Raw non-secret
logs are `/private/tmp/hd10-*.log` and
`/private/tmp/hd10-verification-metadata.json`.

| Check | Result |
| --- | --- |
| Core library locked check | passed |
| Core, NN and file-observation `clippy --all-targets --locked -- -D warnings` | passed after two lint corrections; no new Box indirection or reduced quote |
| Core `hd10_` unit filter | 5 passed, 1 owned-fixture test ignored |
| file-observation unit tests | 6 passed |
| NN unit tests | 33 passed |
| file-observation doc tests | 5 passed, including Host/Reader request type separation |
| actual `hdfs_process_aggregate_baseline`, isolated process | 1 passed, including the new Observation locked-vault and canceled-vault-drain cases plus existing Check behavior |
| `bun run format-host:check` | Host and schema export engine-free on aarch64 and x86_64 macOS |
| `cargo fmt --all -- --check`, source/patch verifier, `git diff --check` | passed |

The process test intentionally catches fictitious NN/vault panics. These are
test inputs; the result was success with retained real quarantine/drain owners,
not a claim that panic proves cleanup. The locked/canceled Observation cases
record zero KDC acquisitions and return to the original account-control baseline.
Other tests cover preallocation refusal, witness-field comparison, source
containment, missing/extra token data, incomplete tails/mappings, cancellation
and preservation of the original reading account after phase drain.

The maximum legal wire-block-count case has 4,095 main blocks plus one redundant
tail, one replica and one mapping. Its **331,474-byte** synthetic response was
validated in **45,973 µs** in the final debug test binary. This is a finite
component measurement, not an 8 MiB worst-case, release, network, full native
control-clock or UI latency claim. Checkpoints do not interrupt an individual
synchronous pass; limits and late publication refusal still apply.

Initial `d94466af` component-test executable SHA-256 (not the later funding fix):

- Core: `35cf841ecfe470bf341893dd26b8c20b38cd585e40fdc0d56fb7897f5a4351f4`.
- file-observation: `301dde9f6d56ceb39e651b8223c78e2cc534afceed69c9e5fcab550a3a5d9222`.

The 903 locked package name/version/source/checksum identities are unchanged.
The only normal dependency change is the authorized Core → file-observation
edge. Its test-support feature is selected only by Core's dev dependency. The
Host still has no mapped-storage, DN, Reader-runtime or engine edge. Both leaves
retain original inventories/provenance; their additive exact patches record the
`69eceba8` source base, with current source hashes and historical hashes separate.

```sh
cargo test -p prisena-core --lib --locked hd10_
cargo test -p prisena-hdfs-nn -p prisena-hdfs-file-observation --lib --locked
cargo test -p prisena-hdfs-file-observation --doc --locked
cargo test -p prisena-core --lib --locked hdfs_process_aggregate_baseline -- --ignored --test-threads=1
python3 -I -B crates/prisena-hdfs-file-observation/verify-source.py
```

## Funding review correction and revalidation

Independent Spec review found no P1/P2. Standards/funding review identified a
P2 in the fresh-channel call: evaluating `Arc::new(channel)` before entering
`begin_nn_reserved` allocated its backing before the full controller payment.
The existing successful `NnFunding` field order already retired `_channel`
before `_payment`; it was preserved and needed no extra backing charge.

`62bf92ae` adds `begin_nn_reserved_owned` for a newly reserved channel. It
performs the original validation, single-consumption and full `reserve_live`
admission before the real Arc constructor, and keeps that one payment in the
returned funding owner. Payment refusal releases the original reserved slot
without allocating the Arc or assigning NN work. The identical fresh-channel
pattern in Check and synchronous `begin_nn` now uses the same helper. The
already-shared discovery API retains its original separately prepaid actor
backing contract. Channel priority, counts, selected final quote and retirement
order are unchanged.

The new test drives actual `reserve_live` refusal with synthetic ledger pressure,
and puts a tripwire at the production helper's Arc constructor. Reinstating the
old order made it fail (`left: 1`, `right: 0`); restoring prepayment passed.
Success observes the exact full quote before construction and one construction;
failure and final Drop restore the original slot/live baselines, while assigned
work is not refunded.

After the correction: HD-10 unit filter **6 passed / 1 fixture ignored**,
NN-account regressions **4 passed**, process aggregate baseline **1 passed**,
Core all-target strict Clippy and all-workspace format checks passed. Logs:
`/private/tmp/hd10-arc-{red,green}.log`, `hd10-account-regressions.log`,
`hd10-process-after-arc.log`, `hd10-strict-after-arc.log` and
`hd10-format-after-arc.log`. Both exact additive patches retain their original
bytes; two exact `.gitattributes` paths apply the repository's existing
`whitespace=-blank-at-eol` convention to unified-diff context. The actual review
range `git diff --check a8d8612d...HEAD` and source/patch verification passed.

The coordinator additionally ran the complete Core library suite on the
corrected source: **1377 passed, 0 failed, 50 ignored**, in 59.89 s
(`hd10-full-core-after-fix.log` in the session directory below). Independent
funding re-review checked payment-before-construction, failure slot release,
unchanged final quote and successful Drop order, and closed the P2. The
independent Spec/protocol review found no P1/P2. These checks do not replace
the later application or Reader acceptance gates.

## Actual owned-fixture protocol observations

The coordinator ran `hd10_fixture_token_free_oracle_observation` twice against
the owned HD-8 fixture, first at `06ecbdc4`, then at `62bf92ae`. Both returned the
complete **346,300-byte / 6-block** oracle witness, **1 mapped numeric DN** and
**1 admitted NN RPC**; original-account retirement and actual process-driver
join assertions passed. The test uses a test vault adapter and the fixture's
explicit synthetic keytab. It is **protocol-library evidence**, not native
credential input, application Open, Reader or deployment acceptance.

Non-secret records are under `/private/tmp/prisena-storage-completion/native/`:

| Source | Test log | Observation JSON | Observation window |
| --- | --- | --- | ---: |
| `06ecbdc4` | `hd10-token-free-test.log` | `hd10-observation.json` | 684799 ms |
| `62bf92ae` | `hd10-paid-token-free-test.log` | `hd10-paid-observation.json` | 78881 ms |

Each window contains exactly one external alice AS ISSUE, one NEEDED_PREAUTH
and one NN TGS ISSUE; requested/ticket/session enctypes are all 20. NN external
connection, alice authentication and `auth-conf` counts are each one. The only
external ClientProtocol call is `getLocatedFileInfo` (one), corresponding to one
allowed external `getfileinfo` audit row. There are no DataNode events or atime
changes. Internal heartbeat counts are fixture traffic, not application RPCs.
These window lengths include observation/setup time and are **not** test or
network-execution durations. The test harness separately reported 0.04 s and
0.02 s for its two complete tests; neither is presented as isolated RPC latency.

## Remaining application gates

With the coordinator-owned HD-8 fixture running, explicitly set
`PRISENA_HDFS_ACCEPTANCE_KEYTAB` to its synthetic `alice.keytab`, then run
`hd10_fixture_token_free_oracle_observation -- --ignored --test-threads=1` to
reproduce the scoped protocol check. Keep server audit/RPC and atime evidence
separate from the test log, as above.

Reader confinement/private supply, source fences, ranges, actual Reader exit/reap,
Parquet Open and native application verification remain HD-12 onward. No existing
Default-key/Master Check record is relabelled as this new observation's evidence.
