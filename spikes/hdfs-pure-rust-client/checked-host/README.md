# Checked pure Rust Host authentication and HDFS read cohort

This excluded client exercises the controlled [krb5 source](../../../third_party/krb5/README.prisena.md)
through its externally driven `HostAcquisition` and checked service/GSS entry.
[Actual verification](VERIFICATION.md) records one normal Linux Docker pass and
the two preceding failures. It does not activate application HDFS.

The Host fixture admits a complete, bounded keytab from one explicitly owned
file, selects the unique current enctype20 key for the explicit client, and
owns numeric TCP AS/TGS IO with its original deadline and cancellation signal.
No client JVM, MIT/Heimdal acquisition, profile, resolver, cache, referral or
WebHDFS path is used. The returned service set keeps its real independent
payments through all reads; the private keytab/TGT do not escape acquisition.

Each NN/DN context prepays a separate4MiB selected context/control enclosure,
retained as the connection's final field through its dependent owners' Drop.
The initial token is explicitly retired before an error can retire that owner.
The [source review](SOURCE_REVIEW.md) explains the conservative2.625MiB requested
storage quote. Returned file data, allocator overhead/RSS, whole application
accounts and complete secret erasure are separate obligations. The32MiB probe
ledger is a real selected-payment ceiling, not the future application budget.

The finite native NN/DN reader compares the full six-block file and five new
ranges with a separately mounted oracle. It verifies each packet's CRC32C and
requires actual EOF on13 fresh DN sockets. Separate getFileInfo/getBlockLocations
and the post-read comparison remain prototype observations; production source
authority must use the selected single-observation contract.

## Checks and normal runtime

Use Rust1.98.1 and an explicit task-private offline Cargo cache. Production-only
checks must not run upstream tests, examples or the stopped SASL experiments.

```sh
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path spikes/hdfs-pure-rust-client/checked-host/Cargo.toml --bin prisena-hdfs-checked-host-integration-client --offline --locked -- -D warnings
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
```

`docker/build_client.py` requires explicit `--output`, `--cargo-home`,
`--docker-config`, `--docker-cli` and `--docker-socket`; optional `--target-cache`
must name a cache already owned by this task. It snapshots the complete exact
provider inventory, both packages, original production keytab parser and tools,
then builds offline in the fixed cached Rust image with network disabled.

`docker/run_fixture.py` requires explicit `--case`, `--binary`, `--build-receipt`,
`--module-build`, `--server-build` and the same three Docker arguments. Cases
must be fresh `/private/tmp/prisena-checked-host-hdfs-case-*` directories. Producer
directories supply the existing exact controlled server artifacts and receipts;
no server artifact is downloaded or implicitly rebuilt. The tool verifies exact
source/binary identity and creates one owned, bounded, network-none container
with no published ports. It exports only fixed public receipts after normal
stop/wait/cleanup. Raw authentication/service logs and credentials stay private.

The vendor guide and verification file are immutable authoring records from
before the runtime run; this directory's verification record owns the later
result for those exact source bytes. Application Host/vault integration, private
Reader supply/confinement, funded source publication, macOS native operations
and distribution remain separate stages.
