# Bounded HDFS file observation

This engine-free leaf owns one complete `getLocatedFileInfo(path,
needBlockToken=true)` request/response. It validates bounded framing, field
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

`SOURCE.prisena.json` binds the unchanged reviewed production source and source
origin. `upstream-inputs/` preserves the original repository kernel and pinned
schema identities; `kernel-adaptation.patch` is the exact bounded adaptation.
Historical fixture metadata in that provenance supplies no new runtime result.

```sh
cargo +1.98.1 check -p prisena-hdfs-file-observation --lib --locked
cargo +1.98.1 clippy -p prisena-hdfs-file-observation --all-targets --locked -- -D warnings
```

[HDFS source contract](../../docs/HDFS_REMOTE_READING.md) owns admission and
remaining gates. The [verification record](../../docs/research/hdfs-file-observation-storage-verification-20261029.md)
separates source checks and actual memory tests from network/native acceptance.
