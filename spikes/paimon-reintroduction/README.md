# Paimon reintroduction probes

These excluded experiments support the new plugin plan. They do not adopt
Paimon dependencies into the application, admit a source, or verify native rows.
The historical fixture corpus and OCF decoder experiment have narrower
evidence, described below. The independent Java writer supplies a current
official-writer oracle alongside those historical references.

`source_probe.py` checks official Paimon Rust 0.4.0 source identity and records
the original dependency candidate's compatibility limits. Its complete archives
and extracted source remain in `/tmp`, outside Git. Only a small independent
harness template, recorded identities and this executable reproduction ship.
Python 3.12+, curl and the repository's Rust toolchain are required.

From this repository root:

```bash
# Fetch missing official archives and immutable tag metadata; verify every
# regular source file's content/mode, both complete archives and Apache SHA512.
python3 spikes/paimon-reintroduction/source_probe.py verify --fetch

# Actual no-deps Cargo metadata. This does not resolve/compile dependencies.
python3 spikes/paimon-reintroduction/source_probe.py metadata

# Attempt full offline dependency metadata; P1a records real failure here.
python3 spikes/paimon-reintroduction/source_probe.py metadata --full

# Optional independent registry retry, bounded per command; no compiler runs.
python3 spikes/paimon-reintroduction/source_probe.py metadata --full --online --timeout 90
```

`--cache /absolute/scratch/path` changes the scratch destination. The default is
`/tmp/prisena-paimon-source-probe-20261026`. `--application-root` selects the
read-only application lock comparison when the script is used elsewhere.
The resolved cache must be outside the application tree and cannot contain it;
macOS `/tmp` resolves normally to `/private/tmp`. Existing archive/source links
are refused. `--fetch` publishes completed downloads without replacing existing
cache members. Each invocation creates an exclusive `run-*` directory for logs
and evidence, printed on stderr; full metadata uses a separate exclusive
`original-harness-*` directory directly under the cache. Old results and harnesses
are never overwritten. The recorded historical `metadata-evidence.json` remains
unchanged. Source and application lock changes force a nonzero exit.
Network subprocesses remove the six upper/lowercase HTTP/HTTPS/ALL proxy
variables; Cargo retries also disable HTTP multiplexing. A failed full metadata
command returns nonzero and remains a failure in that run's `metadata-evidence.json`.

`source_probe/Cargo.toml` is a template copied next to the verified scratch
source. The script materializes its ordinary `src/lib.rs` there. Do not add this
harness to the application workspace. The optional `cross-version-types`
feature contains the real public provider-to-engine handoff for a future
compiler run; P1a did not compile it and claims no compiler diagnostic or pass.
Its full dependency graph currently fails before producing an isolated lock.

See [SOURCE_PROBE_REPORT.md](SOURCE_PROBE_REPORT.md) for executed results,
candidate rejection reasons, and comparison with a bounded neutral leaf route.

The [fixture provenance](fixtures/PROVENANCE.json) and
[literal oracles](fixture_oracles.json) preserve four complete archived tables
with97 files/93,027 bytes and nine Snapshot cases. Verify them with:

```sh
python3 -B spikes/paimon-reintroduction/verify_fixtures.py
```

This reconstructs the four exact archived Git trees and checks JSON/oracle
coherence. It does not execute a current reader or query. In particular,
`pk_dv` Snapshot5 records a nonempty DV while Snapshot8 has an empty successor;
checking only latest would miss the intended deletion-mask test.

The [current OCF probe](ocf-probe/README.md) has a separate locked89-package
graph and two passing tests:50 Zstandard OCF files/79 actual decoded records,
plus a smaller full-scan record-budget refusal. Its strict Clippy and the
unchanged reader inventory gate pass. This uses the legacy checked path;
Complete Zstandard admission, Paimon normalization, SQL and native acceptance
remain future gates.

The [official Java writer](java-writer/README.md) generates current Paimon
2.1.0 append, PK deduplicate MOR and nonempty-DV tables with literal row
assertions after each commit. Its independent artifact/row evidence does not
qualify the application's reader. It preserves default Zstandard manifests.
