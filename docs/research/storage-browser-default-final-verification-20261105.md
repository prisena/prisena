# Local/S3 default switch — final scoped verification, 2026-11-05

The prescribed standalone WP-F checks passed at
`0b5a23045b67dccf47ac80cfa2b664555db3c7dc`, based on main
`d2e4d32d825c21e0e233d4ba58f9ea0fdcd211b8`. Later documenting commits do not
relabel either the executed code or Native App/Worker artifacts.

## Exact standalone automated checks

| Check | Result |
| --- | --- |
| Ordinary default frontend build, no build-selection override | Passed |
| Complete Bun suite | 2,823 passed, zero failed |
| `cargo test --workspace --locked --offline -j 2` | 4,565 reported passes, zero failures, 91 ignored |
| `cargo clippy --workspace --all-targets --locked --offline -j 2 -- -D warnings` | Passed |
| `bun run wire:check` | 125 schemas / 3 generated outputs, passed |
| `bun run format-host:check` | Passed |
| `cargo fmt --all -- --check` | Passed |
| `bun run format-plugins:check` / `bun run marks:check` | Passed |

Reported Rust passes include child-process reports; they are not claimed as
4,565 distinct scenarios. Rust/graph checks used the explicit all-formats
validation selection. The ordinary frontend build/tests used no
`PRISENA_BUILD_CONFIG` override. Both use the locked source/dependency graph.

The first task harness incorrectly inherited the all-formats override into the
Vite ordinary-default assertion: 2,822 tests passed and that assertion failed.
The isolated command reproduced it; removing only that environment variable
made all six Vite tests pass. Product code and assertions were unchanged. The
full corrected suite above passed; the initial failure record is retained.

The additional complete Worker feature matrix is **partial, not passed**. It
was started beyond this PR's required scope and encountered the15GiB space
protection, not a failing product assertion. The final Spec scope review
confirmed that WP-F's named Rust/build/test/wire gates do not require every
Standard Commands entry when Worker/plugin composition, Worker runtime/proto
and dependencies are unchanged. The extra run was stopped; no test or Clippy
command was weakened. Passed test executables were losslessly archived with
verified decompression hashes, and unused historical incremental caches were
removed. Required checks were not skipped. This is no qualification for the
unimplemented Reader or changed Worker compositions.

## Native evidence and owner scope

The [native continuation](storage-browser-default-native-verification-20261104.md)
binds the actual D4 pair, environment and four process selections, lifecycle,
real Local/S3 Parquet data, lock/unlock recovery, revision fences, nonempty
in-flight delivery reload and UI-module evidence. The executed source is
`d4b671757d327be30cb78147e9e5e2b5664b6cb2`; its HD-7-only additions remain
separate from the standalone default code. No default HDFS/SFTP/FTPS promotion
or HDFS file Open follows from that union artifact.

The owner's explicit instruction skips only system Sleep/Wake verification.
It remains not run/not passed. The other prescribed default cases and retained
source-bound UI observations were executed/reviewed; ignored Rust tests and
Extended cases are not silently promoted to passes or new Must gates.

The [index-demand decision](storage-browser-index-demand-decision-20261104.md)
keeps the current policy and no-go, using both direct owner100k responses and
the published Local/S3 parity record. It grants no index or broader performance
qualification. HD-7 counters, Reader integration, complete VoiceOver and release
acceptance remain separate.

## Independent review

Both Sol Standards and Spec reviews of `d2e4d32d...0b5a2304` report zero new
findings; the original native HDFS guard P1 remains resolved. The Spec review's
remaining exact-source automation condition is fulfilled by the checks above.
The optional-matrix scope note is separate and does not claim that matrix passed.
