# WP-L: historical dual-path harness and current Browser measurements

Date: 2026-11-05. WP-L retires the old Explorer implementation and its
list/recognize APIs. The current measurement harness keeps Browser cohorts;
it no longer executes a legacy Explorer or produces a fresh legacy comparison.
FSEvents, extended Local scan, raw traversal, loopback sources, budgets and
current Browser assertions remain independent and retained.

## Historical source checkpoint

The last main checkpoint before this retirement is
`4671f7e157893caea2ba7e879b6092d8d5e0fd39`. Git retains the complete runnable
dual-path implementation, including the old registry APIs, at that revision.
The following SHA-256 values were computed from `git show <ref>:<path>` bytes;
all paths are relative to `crates/prisena-core/src/workspace_browser/application/`.

| Historical harness path | SHA-256 |
| --- | --- |
| `measurements.rs` | `0469f83a188390f055d1531624cafe3693df6dfc467cb201c953ffb0bdfbea95` |
| `migration_tests/wpp/compare.rs` | `3ece0509db98006122972ba2b18ae3a0378d29392d158282f3a9231d28e041a1` |
| `migration_tests/wpp/idle.rs` | `713b06e684c6ebce91b22cb803fe6b7995d428f6327f5b6ac43d4dce4d14aecf` |
| `migration_tests/wpp/reach.rs` | `4a307cd428cebd205f51259531e2c90e4314d154928ed3bf0b4ac9c847c80ed4` |

To reproduce a dual-path comparison, use a checkout of that exact revision
and the original environment/cohort instructions in
[WP-P §13](storage-browser-performance-20261031.md#13-复现). Its entry points are:

```bash
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_compare_local -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_compare_s3 -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_idle -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_reach -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked --features storage-browser-measurements wp7_migration_comparison -- --ignored --nocapture --test-threads=1
```

The first four entries dispatch their isolated legacy and Browser child cohorts;
the final entry is the earlier first-window heap/Local-operation report. Current
source refuses a requested legacy cohort with this historical revision as the
reproduction target, instead of silently measuring Browser under a legacy label.

## Existing evidence remains source-bound

[WP-P](storage-browser-performance-20261031.md) retains its original measured
revisions, values, workload qualifications and result locations. Its §3 lists
untracked raw records under the original worktree's `target/wpp-checks/raw/`,
including `compare-local-release-20261031T172445Z.jsonl`,
`compare-s3-release-20261031T172337Z.jsonl`, and the `reach`, `idle` and
`fsevents` records. This retirement does not move, delete, recreate or relabel
those files, and does not claim that untracked raw files are available elsewhere.
Later [WP-F records](storage-browser-default-path-gates-20261103.md) retain their
own native source/artifact bindings and the owner's unrun Sleep/Wake exception.

The checkpoint above identifies preserved harness source, not the source of
every published sample. A rerun at that checkpoint is a new measurement of that
checkpoint; current Browser-only runs provide no new legacy denominator and no
native application acceptance.
