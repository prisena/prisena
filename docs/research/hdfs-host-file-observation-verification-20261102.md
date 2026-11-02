# HD-10 Host file observation: source and component verification

**Status:** the internal implementation, synthetic tests, strict checks and Host
graph gate pass; independent publication review remains pending. The owned-fixture `needBlockToken=false` protocol check is
implemented as an ignored test but has **not run in this record**. This does not
enable application HDFS Open, a Reader, DataNode body access or native acceptance.

The tested code is `d94466af9b196c014c58267dd79411c88cb18b8f`, rebased onto main
`a8d8612d` after the WP14 contract increment. Subsequent changes in this record
are documentation only. The narrow Host storage choice is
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

## Actual checks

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

Final test executable SHA-256:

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

## Remaining protocol and application gates

With the coordinator-owned HD-8 fixture running, explicitly set
`PRISENA_HDFS_ACCEPTANCE_KEYTAB` to its synthetic `alice.keytab`, then run
`hd10_fixture_token_free_oracle_observation -- --ignored --test-threads=1`.
It must observe the oracle's complete 346,300-byte / 6-block witness, one mapped
numeric DN and one NN RPC, with no Host DN connection. Capture server audit/RPC
and atime evidence separately. The test uses a test vault adapter, so even a pass
is **protocol-library evidence**, not native credential or application acceptance.

Reader confinement/private supply, source fences, ranges, actual Reader exit/reap,
Parquet Open and native application verification remain HD-12 onward. No existing
Default-key/Master Check record is relabelled as this new observation's evidence.
