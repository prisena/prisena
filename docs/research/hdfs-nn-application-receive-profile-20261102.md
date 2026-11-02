# Fixed NN application receive profile: source and verification

ADR-0250 selects a receive-only 1 MiB plaintext profile for the native NN
constructor. This record accompanies its current complete source inventory and
exact patch in `crates/prisena-hdfs-nn/SOURCE.prisena.json`, based on HD-12
`34c082745f663d7bc58999749e9777e69efa6a38`. The original HD6 candidate
`b2c5d6698e749465df4c9dc7dbc39e3aadea9407` remains frozen. Its prior native
observations do not qualify these changed source/artifact bytes.

## Reproduction and cause

The unchanged owned Hadoop 3.5.0 fixture used `dfs.ls.limit=1000` and 5,005
children. The actual production NativeRuntime/Driver loop reached authenticated
NN `getFileInfo` and `getListing`, delivered zero entries, and reported
`TrustChanged`. It reproduced twice in 0.04 and 0.02 seconds. Removing Browser
projection and all continuation left the first native listing failing as
`Leaf(Protection)`.

A temporary, subsequently removed probe emitted fixed phases and lengths only:
the mixed directory's record was 1,448 bytes with 1,376 plaintext bytes and 21
entries. The large directory's first listing record was 70,113 bytes; it failed
`ApplicationBounds` before unwrap. No key, token, plaintext or provider error
chain was logged. The original service audit showed auth-conf and the two
metadata methods, with no DN activity.

The exact [Hadoop Server source](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/ipc/Server.java#L3722-L3740)
wraps a whole RPC reply as one SASL record. Its file SHA-256 is
`ec8fa2a740c191f6b7575defb2cca98f8936e5b40e3339db29256addfbbb8b4a`.
The selected JDK GSS server computes a negotiated raw send size, but `wrap`
itself does not fragment callers' input. The ordinary listing request has no
maximum-count field. This rules out a client continuation fix without skipping
unobserved entries. Changing the owned server would not repair client support.

## Source bounds and actual owners

For the selected enctype-20 provider, let plaintext maximum `P=1,048,576`,
protected token maximum `T=P+72=1,048,648`, and outer frame maximum
`F=T+16,384=1,065,032`. The advertised token limit fits the 24-bit SASL field.
The framing margin accommodates the existing bounded outer RPC fields;
unknown/duplicate/invalid fields still fail their original preflight.

`PerMessageTokens::unwrap` borrows the token and allocates rotation only for a
nonzero RRC. `profile::decrypt` authenticates the borrowed IV/ciphertext before
AES-CTS; `cts_decrypt` owns one ciphertext copy. Confounder removal uses `drain`,
and trailing header/EC removal uses `truncate`; retained output keeps that
capacity. `Verified`, `Plaintext` and `Pending` move the same Vec. Context keys
are derived at context creation, with no per-record KDF.

| Simultaneously retained variable backing | Requested-byte bound |
| --- | ---: |
| Original raw application frame | F |
| Optional rotated body | T − 16 |
| Decrypt/output backing, including retained capacity | T − 40 |
| SHA-384 digest | 48 |
| Conservative combined bound | F + 2P + 136 = 3,162,320 |

The native frame's 2 MiB CryptoControl payment precedes reading/allocation.
The 3 MiB DecodedRecord payment precedes unwrap and lasts until its final
Pending buffer is freed. The previous Pending is cleared before the next frame.
The fixed-owner and crypto Layouts fit the separate 64 KiB source margin within
these quotes. Funding refusal occurs before IO/unwrap; the existing provider's
infallible allocation sites do not thereby become recoverable process-OOM paths.

The external synthetic probe in `spikes/hdfs-nn-application-receive-profile/`
links through Cargo's public artifact report; it neither changes NN's
`forbid(unsafe_code)` nor adds an application dependency. On Apple Silicon with
Rust 1.98.1, a 1 MiB plaintext gave these requested-allocation observations:

| Case | Requested peak | Retained output capacity |
| --- | ---: | ---: |
| RRC 0, valid | 1,048,656 | 1,048,608 |
| RRC 37, valid | 2,097,288 | 1,048,608 |
| RRC 37, altered cipher | 1,048,680 | 0 |

Every measured allocation retired before its synchronous probe ended. Measured
Layouts in bytes were Mechanism 568, MessageTokens 304, ContextKey 296,
Verified 40, Plaintext 24, AES256 960, HmacSHA384 288 and SHA384 208. These are
selected requested layouts, not allocator usable size, complete stack depth,
kernel allocation, RSS or qualification of arbitrary generic payer types.
Core separately measured its actual Permit 104, NnFunding 264 and native
NnClient 1,192. Its generic owner/permit backing retains original caller payment.
Reader's selected LayoutProfile measures its own actual Payment and recomputes
the updated NN quote; no test payer substitutes for it.

The active NN receive claims total 7 MiB + 16 KiB Kerberos. The conservative
located-response all-site quote is 11 MiB + 16 KiB before original caller
owners: four unchanged 1 MiB crypto sites, one 2 MiB receive site, one 3 MiB
decoded site, context 2 MiB and connection Rust ownership 16 KiB. The 2 MiB
platform share and ordinary RPC/logical storage stay in their original Job
classification. Kerberos/Job/aggregate totals remain 16/128/256 MiB. Other
original owners can cause an earlier refusal; maxima need not fit together.

## Checks and qualification boundary

The unit regression first observed `Protection != Limit(Frame)`, then passed
with frame limits kept distinct from cryptographic failure. The fixed NN
profile tests cover exact maximum and over-maximum input, altered ciphertext,
direction, sequence gap/duplicate, multiple admitted records, unchanged default
DN receive/send and handshake caps, and unpaid frame/decoded refusal before
IO/unwrap. NN's source tests passed 38 cases at the first profile checkpoint.

The original owned-fixture command is:

```sh
PRISENA_HDFS_HD5_FIXTURE=1 cargo test -p prisena-core --locked \
  hdfs_hd6_owned_fixture_large_directory_through_driver -- --ignored --nocapture --test-threads=1
```

It now delivered **5,000 entries in 10 public pages**, then stopped at
`Limit(Entries)` in 0.37 seconds. The real original-account Kerberos peak was
11,143,641 bytes and Job peak 13,510,293 bytes; actual finish/drain and original
account retirement passed. The minimized first-native-batch check returned
1,000 statuses in 0.08 seconds; the mixed-name control returned 21 in 0.02
seconds. No fixture setting or state was changed by these tests.

Run both NN/DN feature modes, Core/Reader tests and strict checks, the exact
source gate, and the Host dependency graph gate for the final source cohort.
Both NN/DN feature modes passed (38 NN tests and 23 DN tests, with the unrelated
DN fixture ignored in each). Core passed 1,398 tests and Reader runtime passed
232; the Host/Reader contract passed 69. Ignored native/fixture tests were not
counted as passing. Independent production-only NN/DN strict checks passed. Strict
all-target checks passed for NN, DN, Core, Reader runtime and Tauri. The Host and
schema-export graphs remain engine-free on both macOS targets. The standalone
measurement rerun against final NN artifacts reproduced every table value above.

The source verifier preserves HD-12's inventory and exact patch at its immutable
successor base, then checks the current complete NN inventory and new patch.
The provider archive/inventory/patch remains unchanged. Contract BUILD_ID already
hashes the changed NN source; old Host/Reader artifacts must not be paired with
new ones.

These are component/production-path tests with a test credential adapter, not
native vault/UI acceptance, complete Reader activation or distribution acceptance.
The coordinator must rebuild the matching native application and Worker and
repeat the relevant UI workflow on this source. That paired native gate remains
pending in this record.
