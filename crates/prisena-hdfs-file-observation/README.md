# Bounded HDFS file observation

This engine-free leaf admits one complete `getLocatedFileInfo` request/response.
The owning Reader API requests `needBlockToken=true`; the distinct borrowed Host
API requests false under ADR-0245 D-H12 and ADR-0248. It validates bounded framing, field
presence/counts and the ordinary closed replicated-file shape before copying.
It has no socket, credential acquisition, filesystem or allocator of its own.

`observe` retains the complete ordered content witness (File ID, length, mtime,
block pool/ID/generation/offset/length) independently from private token/replica
access. Full content comparison excludes ephemeral access information. All main
and redundant-tail replicas must map to the immutable configured bindings. A
witness is not Connection/Binding/path/Job authority or an atomic snapshot.

The native caller supplies original Control and Funding implementations. Typed
allocation claims precede copying; returned storage owns its original payment
through actual free. The 16 MiB leaf ceiling covers wrapper/storage charges
jointly, not only decoded length. Raw/GSS/request/config copies, concurrent
observations, shared controller/runtime and actual source authority stay paid by
their original callers. Checkpoints do not interrupt synchronous passes: drive
this work in an owned blocking producer and actually join it.

The concrete [mapped-storage adapter](../prisena-hdfs-mapped-storage/README.md)
implements that storage interface. Neither crate is connected to an application
HDFS action yet. Real protected NN replies, transport correlation, Reader
bootstrap/private supply, source fences and native acceptance remain required.

HD-10's `HostObservationRequest`, `host_requirements` and `observe_host` form
the additive allocation-free Host interface. The caller owns and prepays the
logical frame and exact scratch slices; the returned views borrow them and have
no token getter. Content/location integrity, mapping and redundant-tail checks
are shared with Reader admission, while Host token fields must be present and
empty. Core copies the admitted content into its own original requested-layout
owners under [ADR-0248](../../docs/decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md),
not through the Reader `Storage` trait. The Reader's stronger complete-backing
contract and mapped adapter are unchanged. Original caller bounds, actual join
and source authority remain separate; metadata admission enables no file read.

`SOURCE.prisena.json` preserves the initial reviewed production hashes and source
origin, and binds the additive HD-10 production/test-support inventory separately.
`upstream-inputs/` preserves the original repository kernel and pinned
schema identities; `kernel-adaptation.patch` is the unchanged initial adaptation,
followed by the exact `hd10-host-observation.patch` from its recorded repository base.
Historical fixture metadata in that provenance supplies no new runtime result.

```sh
cargo +1.98.1 check -p prisena-hdfs-file-observation --lib --locked
cargo +1.98.1 clippy -p prisena-hdfs-file-observation --all-targets --locked -- -D warnings
python3 -I -B crates/prisena-hdfs-file-observation/verify-source.py
```

[HDFS source contract](../../docs/HDFS_REMOTE_READING.md) owns admission and
remaining gates. The [verification record](../../docs/research/hdfs-file-observation-storage-verification-20261029.md)
separates source checks and actual memory tests from network/native acceptance.

HD-12's Reader `observe` and private access views borrow the sealed
`HdfsServiceConfig`; the token-free Host entry still requires the valid Host
configuration. This admits the distinct KDC-free Reader type without weakening
Host configuration or Reader Storage. Its exact additive source adaptation and
all prior source inventories are recorded under `hd12` in `SOURCE.prisena.json`.
The validator checks the earlier HD-10 patches at their immutable successor
base, and the HD-12 patch against current installed sources.
