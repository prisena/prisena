# Current checked OCF compatibility probe

This isolated 89-package lock uses Arrow 59.3.0 and the application's existing
inventoried Arrow Avro reader. It invokes the neutral **legacy checked-record**
path, not `complete-records`. No application dependency or source file changes.

From the repository root:

```sh
CARGO_TARGET_DIR=/tmp/prisena-paimon-ocf-target cargo test --manifest-path spikes/paimon-reintroduction/ocf-probe/Cargo.toml --locked --offline -j 1 -- --nocapture
cargo fmt --manifest-path spikes/paimon-reintroduction/ocf-probe/Cargo.toml -- --check
CARGO_TARGET_DIR=/tmp/prisena-paimon-ocf-target cargo clippy --manifest-path spikes/paimon-reintroduction/ocf-probe/Cargo.toml --all-targets --locked --offline -j 1 -- -D warnings
python3 -B spikes/paimon-reintroduction/verify_fixtures.py
bun run avro-source:check
```

On 2026-10-26, Rust1.98.1 on macOS/aarch64 passes both tests, formatting and
warnings-denied Clippy. The reader source check verifies30 published files
and7 patched files. The independent lock retains all five selected Arrow
packages at59.3.0. The first build takes38.04s and the scratch target initially
uses193MiB; these are observations, not a resource reservation or upper bound.

The first test fully drains all50 Avro OCF metadata files in the pinned
historical fixture inventory: all50 use Zstandard, and79 records decode.
Manifest/list `_VERSION=2` and index-manifest `_VERSION=1` values are checked
through actual Arrow arrays. Decoded totals agree with each file's captured
framing counts. The second test lowers the first nonempty file's full-scan
row budget by one and verifies refusal before a record producer is returned.

These are decoder compatibility observations over trusted archived bytes.
They do not interpret Paimon fields, reconcile active files, apply deletes,
execute SQL, validate hostile data, establish original P/W ownership or grant
native source authority. The legacy OCF calls' limits are not a Complete
metadata proof. The current Complete profile accepts null/qualified Deflate,
so admitting ordinary Zstandard Paimon manifests still needs a reviewed
bounded resource/codec path. See the [source report](../SOURCE_PROBE_REPORT.md)
and [OCF guide](../../../crates/prisena-ocf/README.md).
