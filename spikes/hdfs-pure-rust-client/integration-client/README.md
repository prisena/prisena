# Pure Rust native HDFS integration client

This excluded standalone crate exercises one normal, owned Hadoop3.5.0 fixture.
It is outside the application Cargo workspace and does not enable application
HDFS. The normal Linux arm64 Docker authentication/read run **passed** on
2026-10-28. Exact results, earlier failures and immutable artifact identities are
recorded in [VERIFICATION.md](VERIFICATION.md).

## Client path

`Cargo.toml` selects exact `krb5 =1.0.0` with default features disabled and the
existing local [RFC4752 mechanism](../mechanism/README.md). The client performs
explicit keytab AS/TGS requests and GSS/SASL itself in Rust. It does not invoke
Java, MIT/Heimdal GSS, `kinit`, a default credential cache or an ambient Kerberos
profile for its authentication.

The finite fixture uses only enctype20/32-byte encryption keys and privacy on
native NameNode RPC and the controlled DataNode GSS transfer connection. NN still
advertises stock DN19966; the client explicitly maps only that loopback endpoint
to GSS19968 and checks complete NN/DN service identities. There is no stock-port
fallback, WebHDFS or remote-file staging shortcut. Requested GSS flags are labelled
as requested flags, not actual peer-flags evidence.

The success oracle is the unchanged346300-byte Parquet fixture, frozen SHA256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
A full read covers six ordinary replicated65536-byte blocks. Five additional
ranges `(0,4)`, `(17,1025)`, `(65520,32)`, `(131056,64)`, `(346292,8)` total1133
requested bytes and cross block boundaries. Together they require13 fresh DN
contexts/reads, actual CRC32C verification, exact byte comparisons and clean EOF.
Before/after NN metadata must remain coherent. This is not a connection-reuse,
large-file memory-bound or production source-revision guarantee.

## Docker infrastructure

[The inner controller](docker/fixture.py) starts the exact cached Linux arm64
Hadoop image with the existing controlled DataNode/JDK module patches. Java runs
only the Hadoop services and ordinary fixture seeder. Infrastructure-only MIT
`kinit` gives that seeder a separate private cache; the cache is removed after its
actual CLI waits and is never supplied to the Rust child. The three existing
service wrappers are compiled unchanged. The old Java GSS consumer is not run.

The newly built Rust executable runs in that same owned `network none` container.
KDC/NN/DN remain on container IPv4 loopback, with no host ports or external network.
The outer owner preserves read-only root/input, cap-drop ALL, no-new-privileges,
3GiB memory,2CPUs,512PIDs,384MiB state tmpfs and128MiB temporary tmpfs. The fixed
outer deadline is360s plus10s kill-after; the Rust child has60s. A fresh fixture is
formatted/seeded once and the client runs once, without retry-until-green.

## Reproduction contract

Use the independent worktree and the source/lockfile cohort recorded in the
verification ledger. The build target is `aarch64-unknown-linux-gnu`, with the
reviewed static-link build settings. Before dispatch, bind the actual Linux ELF
hash, architecture, interpreter/dynamic-dependency inspection and build inputs;
a Rust target label alone is not a static-link proof. A macOS Mach-O executable
cannot substitute for this Docker binary.

[The outer controller](docker/run_fixture.py) owns the exact Docker CLI/socket,
cached image identity, module/server producer outputs, Rust executable, input
manifest and fresh output directory. Use its documented arguments and the
ledger's exact command after the cohort is frozen. It must not pull an unselected
image, reuse private state or import unchecked source/bytecode. Its snapshot has
explicit artifact-plus-source bounds of16MiB/file and32MiB total, distinct from
the older source-only fixture limit.

Successful verification requires the actual Rust process exit0 and its complete
fixed public summary, not a successful Java seed. The inner accepts one bounded
JSON line and empty stderr; a strictly validated static public error code on
exit1 remains a failure. Raw keytabs, tickets, tokens, service/auth/reader output
and exception messages are never exported. Only fixed public fields and bounded
source/artifact/process metadata enter the receipt.

Normal completion sends STOP+EOF to DN/NN, observes their exact shutdown/join
markers and actual zero waits, then stops and waits for the KDC. Failure ownership
preserves the first failure and independently reaps every started child; timeout,
TERM/KILL escalation or retirement errors cannot yield PASS. Private state is
removed only after actual waits. The outer independently waits/removes its exact
owned container and confirms absence. Directory removal is not erasure.

## Verification status and limits

The ledger separates source/build validation, each actual normal execution,
public results, cleanup, failed-first evidence and remaining gates. No adverse, malformed, fault, stress
or separately stopped validation is introduced by this fixture.

Even a passing Docker result establishes only this finite Linux client/server
interoperability cohort. It does not verify the macOS executable/runtime, app
HDFS, vault/native secret entry, Host-to-Reader service-ticket-only authority,
full credential zeroization/allocation funding, production authorization,
HA/EC/encryption zones, restart/rollout or maintained server Java delivery.
