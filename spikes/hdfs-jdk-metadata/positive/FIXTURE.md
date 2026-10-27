# Actual normal healthy-context RED fixture

Current follow-up: the [provider case and compile-only checks](../TESTING.md) now
exist. The remaining body records the historical enum-only RED cohort, whose
provider case is absent by design; it is not the current derivative's status.
Its frozen execution inputs and actual evidence remain unchanged. The separate
[GREEN fixture](../green/README.md) now records a genuine successful metadata
inquiry and one same-context confidential message in its own fixed cohort.

Status: the root reviewed and executed the finite normal fixture. Both genuine
contexts established and the same healthy acceptor inquiry returned the expected
UNAVAILABLE16/-1 without metadata. [The verification record](healthy-red-verification.json)
binds the full receipts, root audit and exact frozen source/artifact cohort.
This is the actual feature RED; [Prototype non-exporting JDK GSS context metadata](https://github.com/prisena/prisena/issues/832) stays open and the metadata provider case
remains absent. No new run accompanies this documentation. Phase A's14 core
inputs remain the exact historical replay prerequisite; a later successful-case
cohort will have separate source/artifact identity.

## Public seam and the observed failing test

[HealthyMetadataRed.java](HealthyMetadataRed.java) uses two fresh Subjects,
instance-local explicit JAAS Configuration and nonnull no-prompt handlers. Client
keytab login intentionally acquires its fixture TGT; acceptor isInitiator=false
uses its named bound keytab. Public GSSManager factories take exact complete
principal names, principal OID1.2.840.113554.1.2.2.1, standard Kerberos mechanism
OID1.2.840.113554.1.2.2 and explicit INITIATE_ONLY/ACCEPT_ONLY credentials.

Only actual healthy establishment of both contexts, exact names/OID/side and
safe public mutual/conf/integ/replay/sequence/anonymity checks permit the inquiry.
The owning acceptor is the same public ExtendedGSSContext throughout. No acquiring
getCredDelegState/getDelegCred, session-key inquiry, reflection/private hook,
fabricated STATE_DONE context, provider/JAAS global change or SASL is used.

The selected enum exists while the source-bound Krb5Context remains unchanged.
Only its actual UNAVAILABLE from this healthy inquiry is the expected feature
RED. Any setup, authentication, permission, missing-context or other error fails
the harness. `passed=true` means this **expected failing metadata query** was
observed with the complete artifact/owner checks; it never means metadata API
success. Java records inquiryReturned separately. Fixed finite controller and
Java stages/statuses survive failure without raw error messages or cause chains.

The actual RED completes this TDD slice. No GREEN metadata assertions or
wrap/unwrap are implemented yet. After separate review, only the
selected provider-case delta can precede GREEN, including one fixed public32-byte
confidential wrap/unwrap on that same actual context. No malformed, tamper,
replay, order, negative-authentication or stopped-validation sequence is included.

## Exact inputs and historical RED replay

[fixture-cohort.json](fixture-cohort.json) pins the exact image, phase-A14 source
hashes, four retained parent receipt hashes, source-change manifest, two JAR
hashes and complete class-entry maps, inspected tool hashes, installed module/
security configuration and static library candidates. RED requires
metadataCaseImplemented=false and pristine unchanged Krb5Context source.
Static library candidates are not complete loader/plugin/native closure.

Provide the separately retained phase-A output explicitly. It must contain the
exact reviewed JARs and receipts; no binary is committed or fetched implicitly:

```sh
python3 spikes/hdfs-jdk-metadata/positive/run_fixture.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --phase-a-output /absolute/path/to/phase-a-output \
  --output /absolute/path/to/fresh-healthy-red-output
```

The actual run used this explicit-input interface after root review. Replay is
limited to this historical phase-A/core14/JAR cohort; it will refuse a changed
core or a successful metadata handler. The host controller is separate from the
frozen historical tool collectors and does not execute old builders. The mounted
input contains only:

- The four named fixtureInputs: host controller, fixture.py, Java consumer and
  fixture-cohort.json.
- source-inventory.json and its110 exact hash/blob/mode-checked primary inputs,
  each copied by its explicit declared path; no surrounding source directories.
- phase-a's two reviewed prototype JARs, source-changes.json and four exact
  receipt files; current phase-A14 inputs must match their retained source hashes.
- A finite input-manifest.json binding that exact independent read-only snapshot.

The container never sees the worktree, host credentials, existing caches or the
host's private Docker configuration. Only sanitized receipt output is writable
on the host; credential/state files stay in the private32MiB tmpfs.

## Selected finite normal setup

The image remains exact cached linux/arm64
e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775:
no pull, network-none, no ports, read-only root,2CPUs,768MiB,96PIDs,
private state32MiB, tmp64MiB, outer180s plus5s kill grace. The host output and
receipt together remain at most1MiB. These limits contain this prototype; they
are not source-derived JVM/native allocation payment or complete OS memory bounds.

[fixture.py](fixture.py) compiles only the public consumer against the explicit
patched public enum with annotation/implicit compilation disabled, then requires
its exact two emitted classes before and after use. The actual compiler exited0
with empty diagnostics; both class hashes remained unchanged. The verification
record retains the exact artifacts and actual class/module origins.

Native setup uses the source-qualified private stdin master-password route,
explicit enctype20 master/supported-enctype profiles and fixed fictional realm.
Local admin commands use positional script argv, explicit-p/-r/-d, two random
principals and exact private -norandkey keytabs. A stripped native environment
explicitly selects `KRB5CCNAME=MEMORY:prisena_metadata_admin`: source427–440 opens/
resolves the default cache even with-p, so-p alone does not close that path.
Do not pass-c, which changes initialization to cached credentials. This is a fixture-only
private native memory cache, not production credential policy or native accounting.

Only nonsecret framing/attributes are read from the two fresh keytabs: exact
principal/name type/enctype/key byte length/kvno. The parser seeks over key payload
bytes and never reads, hashes, fingerprints or exports them. It is a single-entry
positive-fixture observer, not a general keytab parser/importer qualification.

Foreground KDC uses-n and no-w. Actual sockets must be owned by that actual PID,
with one UDP and one listening TCP endpoint at127.0.0.1:61189 before Java begins.
No failed-auth readiness probe. Java receives only explicit configuration,
Subject-only and disableReferrals=true launch properties; clean options exclude
alternate principals/realms, native provider, debug and global JAAS/provider
changes. The sun.security.krb5.rcache property stays unset, selecting stock MemoryCache; normal replay
protection remains in the private VM, with no replay tests.

The genuine token loop has at most8 processing calls,64KiB each returned token,
512KiB aggregate and30s handshake deadline; the supervised Java process has45s.
These caller checks do not claim provider pre-allocation bounds. Actual class/
module origins and the two JAR/class maps must match, not merely a version label.
No auth tokens, raw diagnostics, keys, credential/state files or native logs
enter the host receipt. Logs stay bounded/private inside the container.

## Actual owner retirement is required

Every started Popen has a recorded actual PID/argv and a real wait result. Native
helpers and Java have finite deadlines. A surviving foreground KDC is signaled,
waited, and only on bounded timeout killed then actually waited. Any forced kill
prevents a passing harness result. Child failure/timeout is not another auth test
or a retry; uncertainty stays visible and no alternate path is attempted.

Only after all owned child waits return may this controller's actually created
state/keytabs/stash/DB/logs and compiled scratch be removed. Separate state/code
ownership flags are set immediately after successful mkdir; fresh-path refusal
never removes an existing unowned tree. Unlink/dispose/logout are observed outcomes,
not credential erasure or all-alias freedom. Host cleanup independently requires
positive owned-label inspection, actual Docker wait/remove and exact no-such-
container confirmation, preserving identity/command on failure. Generic inspect
failure cannot prove absence or ownership retirement.

The actual root run observed3 processing calls and976 aggregate returned-token
bytes, both healthy contexts, major16/minor-1 UNAVAILABLE and no returned metadata.
All eight child PIDs returned real waits with exit0, without KILL; the KDC's actual
PID owned the exact UDP/TCP loopback endpoints before Java. Source122/core14,
tools/static candidates, JARs and classes were stable. Private state was removed
after actual waits. Docker exited normally with wait/remove/exact absence and
private configuration cleanup confirmed. These observations qualify this normal
cohort only, not timeout/selector/fault ownership paths or credential erasure.

Metadata success, actual context20/32 inquiry, GREEN confidential message,
full authentication qualification, all role/enctype closure, complete native/loader/plugin source/
artifacts, adverse or stopped validation, allocation/funding, HDFS/listener
coexistence, application and redistribution acceptance remain separate. The three
historical tool-only inputs and their receipt remain byte-identical. Their old
Popen-before-selector-setup failure-retirement path is unqualified; they are not
current replay recommendations or active dependencies of this fixture.
