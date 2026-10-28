# Pure Rust application authentication adapter verification

Source `e61c0c08` adds `prisena-hdfs-auth` and the exact controlled krb5 1.0.0
root selection under ADR-0232. This library is not yet called by the native
Connection/vault or Format Worker. HDFS actions remain disabled. Its
[interface guide](../../crates/prisena-hdfs-auth/README.md) owns current-key
selection, exact service subsets, ownership and external IO obligations.

## Source and dependency selection

The root uses exact `=1.0.0`, defaults disabled, with the unchanged complete
`third_party/krb5` inventory and root path patch. Provider inventory SHA-256 is
`5a128c0594fb4c18f6bb3ac62e4d35125bb056b77c497fe2e616c7d681d53eab`;
exact patch is `7957d8ee29702dadfc64f0ca35ef670c1e0cf9be5fbb27ca37cd85758fac1520`.
Original manifests/licenses and all 143 original files remain; opaque upstream
tests/testdata were not executed. Provider is not a workspace member.

Root Cargo.lock SHA-256 is
`b4249ed7cad70cb32c32b6442a2d51a85d1aeb5647be66f18ab8de2808ddc44b`.
All 823 prior package name/version/source/checksum identities remain; the new
root contains 831. Six new registry identities are aes 0.9.3, cipher 0.5.2,
cpubits 0.1.1, inout 0.2.5, rand 0.8.8 and rand_chacha 0.3.1. The other two are
local krb5 and the auth leaf. Existing graph changes add only zeroize edges from
digest 0.11.3 and block-buffer 0.12.1; other lock edits disambiguate retained
versions. Engine/vault pins and the Paimon footer edge remain unchanged.

The independent locked compile-only harness selects the actual auth library and
provider. Its selected macOS provider package/feature tree matches selecting the
auth leaf from the root. Its smaller graph is not described as the whole app's
feature graph. Core/Tauri normal/build graphs currently contain neither auth
nor krb5. Selecting all workspace roots together can still unify shared features
and recompile ordinary application dependencies.

## Actual installed-source checks

Rust 1.98.1 production-only root provider/auth check and the independent harness
check pass, as do source inventory verification and both relevant format checks.
The recorded strict Clippy commands exit zero. A later source-budget audit found
that a dependency-only `cargo clippy -p krb5` invocation can report `Fresh`
without dispatching a Clippy driver for this outside-workspace provider. Those
old command exits therefore do **not** independently qualify provider lint;
workspace/auth/harness lint and provider-library compilation remain separate
facts. Actual provider-driver verification belongs to the next exact source
cohort and must record driver dispatch, rather than infer it from Cargo success.
No provider tests/examples/all-target checks are used. The auth lib source
SHA-256 is
`6f0d0ad6be2b36b7d7c698af89446c472815abd417c11fe8e50d6bb0a45f02a3`;
its private parser is
`a834d26296dbd7bec415e28d83ebec9617fe301934ac8b08581376860c1f1483`.
The external harness compiles, without executing, actual keytab confirmation,
preparation/begin/run, service output outliving preparation, checked GSS entry
and fixed diagnostics. These checks establish interface/source compatibility,
not an actual native keytab sheet or Host cancellation/IO retirement.

## Ordinary application regression

The same source passes the ordinary locked workspace test run: 3,046 passed,
0 failed, 32 existing ignored and 0 filtered across 85 target summaries. Strict
workspace all-target Clippy also exits zero. The provider is excluded from
workspace membership; no krb5 tests/examples or auth test bodies were executed.
The workspace's combined features triggered 109 package compilations, separately
from the unchanged selected native Host graph. Existing cached public archives
were checksum-verified and only two missing source directories were restored;
no lock update, network fetch or existing-cache overwrite occurred.

The [public evidence index](../../spikes/hdfs-pure-rust-client/app-auth-normal/evidence/index.json)
binds these actual checks, installed production gates and normal build/runtime
records. Native Host/Worker acceptance from the preceding settings increment
retains its earlier source/artifact binding; this library increment adds no new
native bridge behavior or UI acceptance claim.

## New normal Linux runtime

The new normal adapter actually invokes the installed library's
`confirm_keytab → prepare → begin → run`. It has no direct provider-acquisition
or duplicate key-selection bypass. It retains exact configuration and issued
service payments through NN/DN reads, after releasing acquisition, preparation
and the original zeroizing keytab owner. Drop ordering is a source/lifecycle
fact, not a whole-process secret-erasure proof.

The frozen 199-input snapshot, 182 exact actual application bindings and new
normal lock are recorded by the compact
[reproducible normal cohort](../../spikes/hdfs-pure-rust-client/app-auth-normal/README.md).
The snapshot index SHA-256 is
`845db43cf2171e31acc811c4fde965eda7fe5378021a7fc6c6768cb728cfa717`;
its 77-package lock has 72 registry identities, all present in the app lock.
Normal lock SHA-256 is
`29794d78509f6a2cbc0fb233c58dc232b96536f25c8d3018c495bfae47ad5ce3`.
The provider subtree differs from auth-only selection only by the existing
libc's `default,std` features from actual Tokio/socket2 transport. It uses app
sha2 0.11.0 and libc 0.2.189, not the older prototype's versions. This is its own
explicit normal feature/artifact cohort, not a claim of a full App build match.

The actual offline Rust 1.98.1 Linux/arm64 build succeeds. Binary size is
2,529,080 bytes, SHA-256
`57f4f8537b07d88bef4a3182e5ce8abdafa6b46081e3a6c6eb6c24798bd0e4cb`.
ELF inspection observes no interpreter, dynamic segment or needed library.
Build and cleanup each actually wait with exit 0; the owned build container is
removed. Actual application input identities are equal before and after.

A new owned normal Hadoop 3.5.0/KDC/controlled-DN run then passes:

| Actual observation | Result |
| --- | --- |
| Application auth/keytab admission used | true; 2 bindings / 2 named services |
| KDC TCP exchanges / bytes including prefixes | 4 / 4,996 |
| Actual TGT/NN/DN ticket/session and NN/DN message-key enctype | 20 throughout |
| File / ordinary replicated blocks | 346,300 bytes / 6 |
| Compared ranges | 5, totaling 1,133 bytes |
| DN reads / EOF connections | 13 / 13 |
| DN packets / physical data bytes / checked CRC32C chunks | 105 / 350,584 / 686 |
| NN / DN confidential application records | 4 / 195 |
| File byte equality, identity checks, stable observed metadata | true |
| Stock fallback | false |
| Owned children actually waited / all exit 0 | 20 / true |
| Forced termination / cleanup failures | none |

Normal runtime and cleanup container waits both return 0. The exact owned
container and private state/code/configuration are removed. Source, runtime,
server-class and all 182 actual application identities match before/after.
The public file hash remains
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Only fixed public receipts were inspected; raw auth/service/reader logs were not
read or published. Infrastructure Java/kinit prepares disposable services/data;
the tested client and authentication are Rust. Network is none, with no published
ports; all participants are in the owned container. This is not macOS HDFS IO.

## Limits and next caller work

The normal helper preserves its earlier two-RPC metadata observation. It is not
the production `getLocatedFileInfo` witness, new async directory module, per-Job
Reader or source/quarantine/final-reap implementation. Its complete-file oracle
comparison is a test operation, not application full-file staging. Requested GSS
flags remain labelled requested, not peer-negotiated evidence. Context/socket
reuse, adverse authentication cases, full allocator/RSS/secret erasure and
multi-identity lifecycle qualification are not established by this success.

Native keytab/vault transactions, original Binding and shared Host funding,
actual bounded directory/check operations, private service-only Reader delivery,
confinement, range/final fences and Parquet Open/Preview/read-only SQL remain
subsequent application increments. Existing stopped validation remains stopped;
this source selection and finite normal run waive none of those gates.

## Concrete caller adoption gap: Kerberos-owner payment

Subsequent concrete Host wiring identified a static quote incompatibility before
activation. The source guide's selected Kerberos-owner sublimit is **16 MiB in
total**, also retained for each reading Job by HDFS Reader. The current provider
reserves all 16 MiB as `HostAcquisition._working_payment` before acquisition and
retains it throughout `run(&mut self)`. It then separately reserves nonzero
`ServiceCollection` backing and each checked service's ticket/key/overhead owner.
Thus those simultaneous payments cannot fit that 16 MiB total; the adapter's
separate 256 KiB preparation payment requires explicit outer accounting too.

This is a source-proven incompatibility of the current quotes, not evidence that
the actual peak working set necessarily exceeds 16 MiB. The normal fixture's
funding does not establish that application sublimit. Native acquisition must
remain disabled until a reviewed phase/overlap ownership proof and payment
implementation satisfy the original limit. Do not reinterpret the limit as
working-only, omit escaped-output payments, or lower the current quote without
justification. The provider source and numerical policy are unchanged in this
increment; this recorded gap remains required follow-up work.

## Later main integration

Source `73b046b7f784b6c814cdd1f1e91eb37096104dff` merges main `17e29a53`:
Hudi held-footer pages and the alignment-plan status. Only CHANGELOG conflicted,
and both entries were retained. Auth, contract, provider, root manifest and
selected macOS/Linux auth-only package/feature trees are unchanged. All 831 lock
identities remain; the only new edge is Hudi → existing shared footer leaf.
Among the 182 frozen runtime bindings, only the complete root lock changes.
Use the recorded `e61c0c08` checkout to reconstruct the original exact runtime
cohort; neither its source index nor its receipt is rewritten for the later lock.

Integrated checks pass: 3,052 ordinary workspace Rust tests (32 ignored), strict
workspace Clippy, frontend build, the 18 affected Hudi/selection tests (189
assertions), generated wire/plugins, both Host target graphs, format and diff.
The actual Linux normal run and source-only assembly above retain their original
source/artifact bindings. No new native bridge/access or runtime acceptance is
inferred from this main integration.

## Later owner-budget correction

The separately source-bound [2026-10-29 correction](hdfs-kerberos-owner-budget-verification-20261029.md)
replaces the deterministic full-total Working quote with a derived 10 MiB
reservation and preserves the original 16 MiB total. Its new provider source,
actual direct lint and normal runtime must retain their own identities. Earlier
source/artifact/runtime observations above remain bound to their original
snapshot; none is relabeled as testing the correction.
