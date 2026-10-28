# Checked pure Rust Host and native HDFS verification

2026-10-28. **PASS** for the exact normal Linux/arm64 Docker cohort below.
Application HDFS, macOS native runtime and the Host/Reader boundary are not
accepted by this component result. Root application manifests and lock remain
unchanged. [ADR-0232](../../../docs/decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)
owns the staged implementation route.

## Actual V5 result

[The index](verification.json), [build receipt](evidence/v5-client-build.json),
[public runtime receipt](evidence/v5-pass-runtime.json) and
[outer wait/removal receipt](evidence/v5-pass-parent.json) bind182 source inputs,
the actual binary and unchanged before/after inputs. No raw auth/service logs,
credentials, binary artifacts or compiler logs are retained in this directory.

| Observation | Actual value |
| --- | --- |
| Host acquisition | Checked provider;4 actual externally owned TCP exchanges,4995 read/write bytes including both prefixes |
| TGT, NN, DN Ticket/session types |20; session keys32 bytes |
| NN/DN message-key type |20, expected encryption key length32 bytes |
| Full file |346300 bytes,6 blocks, independently byte-equal |
| Additional remote ranges |5 cases,1133 requested bytes |
| DN reads and actual EOF |13 and13 |
| Packets / physical data bytes / CRC32C chunks |105 /350584 /686 |
| NN inbound / DN combined privacy records |4 /195 |
| Post-read metadata |Same file ID, size, replication, block size and ordered block/DN witnesses |
| Owned retirement |All20 children actually waited and exited0; no forced termination |
| Outer retirement |Docker wait0 and cleanup wait0; exact container removed and absence checked |
| Private cleanup |State, configuration and generated classes removed after actual waits |

The file SHA256 is
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Requested flags62 are not peer-flags evidence. Actual authenticated privacy
records are checked independently of integrity-only SASL negotiation. There is
no stock DataNode fallback or local-file substitute for a remote range.

## Exact source/build cohort

The maintained krb5=1.0.0 baseline preserves all143 original archive files and
licenses/manifests,20 added files and2 inventory/patch controls. Nine published
production files change. V5 inventory SHA256:
`5a128c0594fb4c18f6bb3ac62e4d35125bb056b77c497fe2e616c7d681d53eab`;
exact patch SHA256:
`7957d8ee29702dadfc64f0ca35ef670c1e0cf9be5fbb27ca37cd85758fac1520`.
The full archive/source verifier passes. Original upstream tests/testdata remain
opaque preserved inventory and were not executed.

The standalone lock fixes77 packages:73 registry and4 local. All73 registry
archives match their checksums; the selected Linux graph has49 packages,45
registry and4 local. [Registry/build-source facts](evidence/registry-cohort.json)
record this finite closure; they are not a cryptographic/compiler audit.
Provider features are explicit `prisena-host-acquisition` and its checked/type20
requirements; defaults and provider Tokio/profile features are off.

Rust1.98.1 builds offline/locked for aarch64-unknown-linux-gnu with static CRT.
The actual2525000-byte ELF SHA256 is
`af33992ef04bc747a8f830fd22b382aae7a9d51908e0c6352537f080c75f7676`.
It has no PT_INTERP or DT_NEEDED entries. Ordinary Rust/libc OS calls remain;
no client JVM or MIT/Heimdal dependency enters this artifact.

The fixed cached Rust image is `sha256:c1999f81da8e1f787006d58cbaece8ac4837d7ae04ad16784d829470f4bebc8d`;
the Hadoop image is `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`.
The unchanged exact server cohort uses Hadoop3.5.0, one NN/one DN, ordinary
replication1, the existing controlled DN/JDK overlays and328 ordered stock JARs.
Java service wrappers and infrastructure kinit only prepare/seed the disposable
services; Rust independently acquires its own tickets and reads the file.
The container has no network or published ports,3GiB memory,2 CPUs,512 PIDs,
384MiB private state,128MiB tmp and16MiB file limits. Normal runtime was12633ms.

## Failure, diagnosis and correction

- [V3 first run](evidence/v3-first-failure-parent.json) failed with fixed
  `auth-host-protocol`, before HDFS reads. Its
  [runtime receipt](evidence/v3-first-failure-runtime.json),
  [build](evidence/v3-client-build.json) and recoverable
  [provider patch](evidence/provider-v3/checked-client.patch) remain retained.
- V4 added only fixed first-failure checkpoints/categories, with no relaxed
  admission. [Its run](evidence/v4-diagnostic-failure-parent.json) identified
  `auth-host-inner-encoding`; [runtime](evidence/v4-diagnostic-failure-runtime.json),
  [build](evidence/v4-diagnostic-client-build.json) and
  [provider patch](evidence/provider-v4/checked-client.patch) remain distinct.
- V5 changed one behavior: the strict decrypted EncKDCRepPart preflight accepts
  literal tags25 and26 for AS as well as TGS, as permitted by
  [RFC4120 section5.4.2](https://www.rfc-editor.org/rfc/rfc4120.html#section-5.4.2).
  Outer AS/TGS phase, key usage, complete bounds/schema, actual20/32-byte policy,
  identity, flags, request nonce and issuer-validity checks remain. With that
  sole behavior change, the same normal scenario passed. No raw peer tag was
  logged; the result supports the compatibility correction without inventing
  a packet capture.

The corresponding [V3 client delta](evidence/v3-client-from-v5.patch) and
[V4 client delta](evidence/v4-client-from-v5.patch) transform the current V5
non-provider inputs back to their exact earlier source bytes. Together with
each archived provider patch/inventory and build receipt, they preserve the
failed source cohorts rather than only their diagnostic labels.

Both failures retained real wait results and completed owned cleanup, with no
forced termination; they are not relabelled passes. No stopped malformed,
replay/tamper/fault/stress/sanitizer workload was resumed.

## Limits and next application work

The16MiB acquisition and independent4MiB GSS/control payments have finite source
quotes and actual owning permits. They do not certify all allocator usable
capacity, RSS, complete secret erasure or the application aggregate account.
The probe combines test Host and reader in one process; its strict service-only
output is not private Reader delivery or OS confinement. The old two-RPC
metadata observation is not the production single getLocatedFileInfo witness.
No vault/native sheet, directory UI, Parquet application Open/Preview/SQL,
macOS runtime, multi-DN/HA/EC/encryption-zone or distribution gate is qualified.
Those application stages continue under the implementation plan.
