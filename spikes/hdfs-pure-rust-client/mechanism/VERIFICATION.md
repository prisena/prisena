# Mechanism source verification, 2026-10-28

The formatted normal RFC4752 mechanism source passed Apple Silicon `cargo check`
and Clippy with warnings denied against the same exact67 registry rows as the
[external API probe](../VERIFICATION.md). Both actual Cargo children returned0;
all four source inputs remained byte-identical through both commands.
[verification.json](verification.json) records actual source/tool/review identities,
stream sizes/hashes and terminal statuses. No context was established and no
protocol record, credential fixture, KDC/HDFS request or service was executed.

The README's author-status paragraph describes the original author delivery.
The installed source has since been formatted and type-checked by the parent;
this record owns that later result. The raw source delivery and source-only
reviews remain preserved separately without rewriting their pending status.

Independent Spec and Standards/API source reviews each found no P1/P2 within
this finite prototype boundary. They checked the normal state/sequence/record
logic and the explicit caller obligations. These checks do not qualify secure
credential import, all-role20 admission before internal derivation, zeroization,
allocation accounting, transport write ownership, cancellation/drain or HDFS.
Build scripts/macros execute while compiling; candidate runtime non-execution is
inferred from the source and library-only command, not independent syscall tracing.

From this worktree, the following checks reproduce type checking with the locked
dependency graph; the recorded experiment additionally used isolated caches,
explicit compiler binaries, a clean environment, one job and offline mode:

```bash
cargo check --manifest-path spikes/hdfs-pure-rust-client/mechanism/Cargo.toml --locked --lib --target aarch64-apple-darwin
cargo clippy --manifest-path spikes/hdfs-pure-rust-client/mechanism/Cargo.toml --locked --lib --target aarch64-apple-darwin -- -D warnings
```

Authentication, actual Hadoop compatibility, native linkage, application source
funding/Reader authority and production dependency selection remain separate.
