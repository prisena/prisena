# Credential authority gate

This isolated harness imports the actual `prisena-core` application preferences,
settings and Connection authority modules and runs their existing unit tests plus
the settings/Connection integration contracts. It gives a fast gate for the vault
cutover without resolving or compiling the eight format engines. No production
source is copied or replaced.

```sh
cargo test --manifest-path spikes/credential-authority-gate/Cargo.toml --locked
```

It uses its own lockfile, so passing it proves these module and contract tests,
not the application's complete locked dependency graph, native sheets, SQLCipher
storage implementation, or Worker/Tauri composition. Those require separate gates.

The harness intentionally omits host consumers of crate-private source projection
methods; resulting dead-code warnings are specific to this reduced composition.

Validation on macOS arm64, 2026-09-22: 107 tests passed (47 module, 14 authority,
42 registry and 4 historical-document migration contracts), including strict
v4 source decoding, v1-v3 retirement with preserved non-secret configuration,
credential redaction, pre-input draft validation and stale prepared-intent rejection,
atomic settings failure compensation, exact-binding
cleanup, and vault lock blocking new generations while an acquired lease
continues. Focused Clippy also passed with only the reduced composition's
dead-code lint disabled:

```sh
cargo clippy --manifest-path spikes/credential-authority-gate/Cargo.toml --locked --all-targets -- -D warnings -A dead-code
```
