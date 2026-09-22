# Pinned SQLCipher native adapter

This reduced `libsqlite3-sys` 0.38.2 retains upstream MIT Rust ABI bindings
and error mapping. Its build script is replaced with a single offline source
lane for SQLCipher Community 4.19.0 and vendored OpenSSL 3.6.3. It has no
system SQLite, package discovery, runtime extension loading or network fallback.

The generated amalgamation comes from upstream tag `v4.19.0`, commit
`c4b275a47932888216bade83aff2bbc73df0ff85`, through the repository's
`spikes/sqlcipher-credential-vault/build_upstream.py`. `provenance.json`
records the input archive, SQLite identity and generated file hashes.
The build verifies the amalgamation hash. License notices for the Rust
adapter, SQLCipher and SQLite accompany the source; OpenSSL retains the
notices supplied by `openssl-src`.

SQLite temporary storage is memory-only. Extension loading is disabled.
The application separately verifies the runtime SQLCipher version, provider
and active cipher before accessing a credential database. Updating this source
requires rerunning the credential-vault regression and interrupted-rekey gate.
