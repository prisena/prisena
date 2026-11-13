# Existing-queue native transport checks

This standalone test package compiles the selected h2/Hyper/Tonic source APIs
through repository-relative paths. Its frozen lock retains 82 exact application
registry package identities, plus four selected local sources (86 in total). It is test
tooling, not a new application crate, account, queue or authority constructor.

Run Cargo with the coordinator's serial target and 15 GiB free-space floor:

- `cargo test --manifest-path third_party/native-transport-checks/Cargo.toml --locked --offline -- --test-threads=1`
- `cargo clippy --manifest-path third_party/native-transport-checks/Cargo.toml --locked --offline --all-targets -- -D warnings`

The original component gates are recorded in
`reader-forward-composite-r5-20261106` and `reader262-genuine-stream-r2/r4-20261106`.
They cover fixed wake forwarding and genuine affine same-connection reservation,
without declaring complete original payment, codec/outer retirement or native
Reader qualification. Source/Some gates remain closed. The root Cargo graph and
feature/native workflow require their separate checks after source selection.
