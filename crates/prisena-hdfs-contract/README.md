# HDFS non-secret contracts

This dependency-free leaf implements the configuration and literal-path parts
of [`HDFS_CONNECTIONS.md`](../../docs/HDFS_CONNECTIONS.md) and
[`HDFS_REMOTE_READING.md`](../../docs/HDFS_REMOTE_READING.md). It performs no
network, DNS, credential, file, source or authentication operation. Constructing
a value grants no authority and does not activate application HDFS support.
There is no serialization or wire contract in this slice. Host, authentication
and transport code may later share these validated identities without depending
on each other or an execution engine.

`HdfsConnectionConfigV1::new` accepts borrowed user intent and owns bounded
copies: one 1–255-byte ASCII realm, a canonical client principal, 1–8 explicit
TCP KDC endpoints, one explicit NameNode service, and 1–64 DataNode mappings.
Each mapping preserves the advertised stock endpoint and explicitly selected GSS
connect endpoint/service. The only protection selection is
`Aes256Sha2GssapiPrivacy`; configuration is not observed negotiation or server
cohort evidence. Duplicate advertised endpoints and a shared connect endpoint
with contradictory service principals are refused. Several explicit mappings
may select the same connect endpoint and exact service. `mapping_for` returns
only an exact configured match; it performs no fallback or port derivation.

HD-12 adds a separate `HdfsReaderConfig`: the exact admitted service subset,
with numeric NN/DN connect tuples and no KDC field. It cannot be passed to Host
acquisition. Zero DN mappings are permitted only in this service-only type for
an empty file. Both roles borrow the sealed `HdfsServiceConfig` view for
NN/DN/observation checks; the Host constructor and its nonempty KDC/mapping
invariants are unchanged. This type split is recorded in
[ADR-0249](../../docs/decisions/0249-bind-reader-service-only-source-and-predebited-private-supply.md).

`Principal` uses its own reversible state-machine parse/unparse. Its canonical
text is the unique spelling this module emits for the structured identity:
components are separated by `/`, followed by one `@` and the realm; literal
`/`, `@` and `\` inside either part use only `\/`, `\@` and `\\`.
Other escape spellings, missing/empty parts and controls are refused. Original
canonical text is retained for display. Decoded components and decoded realm
are the identity for later Kerberos construction/comparison; callers must not
feed the text into a naive split/join or `krb5::parse` and silently change it.
Realm comparison is exact decoded ASCII identity. Component names preserve
ordinary spaces and Unicode without additional normalization. Text is at most
1024 UTF-8 bytes and a client has 1–8 components; a service has exactly two.
The service instance `_HOST` is refused as an implicit template. That spelling
as a literal service name or client component remains valid; nothing expands it.

`Endpoint` accepts a nonzero explicit `u16` port and a host of at most255 ASCII
bytes. Hosts are typed DNS, IPv4 or IPv6 without resolution. DNS labels have
1–63 ASCII alphanumeric/hyphen bytes and alphanumeric ends; a final DNS root dot
is accepted and retained. The [RFC1035 encoded-name limit](https://www.rfc-editor.org/rfc/rfc1035.html#section-3.1)
also applies, giving at most253 text bytes before an optional final root dot.
DNS identity uses ASCII lowercase, preserving typed
display spelling; the root dot is not silently removed from identity. Numeric
addresses compare by `IpAddr` value. Invalid shortened/octal/hex numeric forms,
URI brackets, scope suffixes, userinfo, paths and wildcards are refused. A host
spelling is never turned into a principal or an implicit network permission.

`HdfsMountedRootV1` contains a validated `HdfsAbsolutePath`. Paths are literal,
not URIs: at most4096 UTF-8 bytes,128 components and255 bytes/component. Root
`/` is valid; empty/dot/dotdot/reserved components, repeated/trailing separators
and controls are refused. `%` escapes remain literal and are never decoded.
`resolve_components` and `child` accept only validated individual components and
check the combined bounds before ownership. `contains` compares component
boundaries. This lexical containment does not prove absence of symlinks or
authorize namespace access; actual server observations and source authority
remain separate implementation stages.

Validated outputs have private fields and read-only accessors. Borrowed input
records are unvalidated intent. Constructors check byte/count bounds before
input-dependent copies; no unbounded raw input is retained. Every ordinary
configuration failure is a fixed `ValidationError`, without raw input text.

The unit tests exercise only the public configuration, principal, endpoint and
contained-path interfaces. Network, authentication, source/Generation authority,
serialization and application integration remain in later slices. From the
repository root run:

```sh
cargo fmt --all -- --check
cargo test -p prisena-hdfs-contract --locked
cargo clippy -p prisena-hdfs-contract --all-targets --locked -- -D warnings
```
