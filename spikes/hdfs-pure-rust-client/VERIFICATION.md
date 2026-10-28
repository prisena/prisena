# External API verification, 2026-10-28

The unchanged four-file API probe passed `cargo check` and Clippy with warnings
denied on Apple Silicon, Rust1.98.1. [verification.json](verification.json)
records the actual source/tool identities, zero Cargo exit statuses and bounded
compiler stream hashes. No authentication, credential fixture, HDFS transport,
service, Java client, example or upstream test was executed.

The experiment resolves public access to the actual message-key enctype chain:
`context.per_message_tokens()?.crypto().enctype().as_i32()` type-checks from an
external crate. The supplied-service-credential initiator, AP-REP step, sequence
getters, Wrap/MIC methods and Verified fields also type-check. This is an API
availability result; no negotiated values were observed.

The exact standalone lock has68 packages including the probe. Cargo metadata for
`aarch64-apple-darwin` selects42 packages including it; that is not a claim of42
runtime libraries or a count of compiler invocations. All67 registry archive
checksums matched the lock. Every one of2241 published regular files in41 selected
source trees was compared with its checksummed archive, totaling28200688 bytes.
The sole allowed extra extraction marker was Cargo's bounded `.cargo-ok`.
The first read-only audit assumed `.cargo-checksum.json` existed and stopped;
the completed audit instead compared archive members directly. No integrity
check was skipped and no candidate code was run for that correction.

Before compilation, separate reviewers checked six selected build scripts and
their helper paths, two proc-macro entry/direct-I/O surfaces and the owned source.
Those checks do not constitute a semantic audit of every Syn/quote/compiler or
cryptographic path. Build scripts and macros did execute during compilation.
Cargo's actual child was waited; the result does not measure every descendant's
retirement. Polling observed output within1MiB per stream; this is not an allocator
or universal no-overshoot proof. Source/review records remain hash-bound to the
actual local experiment; compiler logs and downloaded source/build caches are
kept outside Git.

A normal reproduction from this worktree is:

```bash
cargo check --manifest-path spikes/hdfs-pure-rust-client/Cargo.toml --locked --lib --target aarch64-apple-darwin
cargo clippy --manifest-path spikes/hdfs-pure-rust-client/Cargo.toml --locked --lib --target aarch64-apple-darwin -- -D warnings
```

The recorded run used an explicit pinned compiler, a fresh private Cargo cache,
a private target directory, one build job, an environment without ambient Rust
wrappers/configuration, and `--offline` after a separate locked fetch. The two
commands above reproduce type checking; ambient settings are not claimed to
reproduce the exact recorded artifact cohort. No full application linkage,
resource accounting, secret erasure, Kerberos/HDFS interoperability or dependency
adoption follows. The root application manifests and lock were not changed.
