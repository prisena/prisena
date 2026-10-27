# Pure byte/Protobuf verification

Run from the repository root, with the exact cached image already present:

```sh
python3 spikes/hdfs-dn-coexistence/framing/run_checks.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --output /private/tmp/prisena-dn-framing-unique-output
```

The output and its `-input` sibling must be fresh. The controller requires an
explicit absolute Docker CLI file and local Unix socket, validates and records
their resolved paths, and uses a fresh empty Docker config. It strips inherited
Docker/JAVA/HADOOP/credential settings, validates the exact image without pulling,
and snapshots only its explicit18-file source allowlist. Snapshot hashes are
checked against captured files before execution and the real inputs are checked
again afterward. Only that read-only independent snapshot and its owned output
are mounted; the snapshot has no writable output-bind alias. Outer worktree,
credentials, old builder/runtime and the stopped draft are never mounted.

The image entrypoint is replaced by `/usr/bin/timeout`,120s with5s kill-after,
then `env -i` and this directory's pure compiler script. Container limits are
768MiB memory,2CPUs,128PIDs,64MiB tmpfs and1MiB/one log file, with read-only root
and `--network none --pull never`. `javac --release 17 -Xlint:all -Werror
-proc:none` uses the explicit JAR-only classpath; the public test JVM has128MiB
maximum heap. No Hadoop bootstrap, daemon, UGI login, participant construction,
GSS/SASL call, KDC, data socket or user credential file is invoked.

Success requires positive owned-label inspection, wait and removal success,
explicit daemon no-such-container confirmation, empty private config removal
and stable real source inputs. Generic inspect failure is not treated as absence.
Container source/JAR/tool/legal inventories must match before/after; produced
classes must match an exact nine-class allowlist and remain byte-identical
across the public consumer run. Nine observed class-resource hashes are bound
back to the exact wrapper bytes and upstream JAR entries. Stock SASL resources
use `Class.forName(...,false,loader)` and are not initialized by the metadata
lookup. Generated protobuf classes are genuinely used by parsing.

## Actual checks

The standalone public consumer has11 groups:

1. Independent literal READ fields/defaults and ACK values; partial duplicate
   embedded-message merge and legitimate negative int64 through real protobuf.
2. Version/op refusal before body, partial EOF, invalid length and terminal reuse.
3. Exact/+1 logical request and ack bytes, with remaining source bytes proving
   over-limit refusal before body reads.
4. Exact4096/+1 cumulative tags, nested tags, END_GROUP counts, unknown LEN opacity.
5. Genuine matched group root1+15/depth16 and+1, malformed contained shapes,
   fixed values and root-only depth1.
6. Real SequenceInputStream fragments and request→ack→request→ack boundaries.
7. Every immutable limit's0/negative/+1/long-overflow refusal and lower bounds;
   actual monotonic deadline metadata only.
8. Literal control input/output, fixed failure text, unsupported extensions,
   exact/+1 envelope and outbound pre-prefix refusal.
9. Shared inbound/outbound aggregate, exact/+1 aggregate reservation, eight/+1
   future-evaluation admissions and pre-body aggregate refusal.
10. Consecutive protected records and independent encoded/decoded exact/+1 caps,
    malformed/truncated frames and pre-body/pre-prefix refusal.
11. Actual new/generated/stock class-resource origins and hashes without stock
    SASL initialization.

There were three actual vertical red/green steps: missing public read interface
then one literal group passed; real4097-tag request accepted then bounded scan
refused it; missing public ACK/frame interface then four public groups passed.
Additional selected boundary groups passed in the full11-group cohort. They
are ordinary pure wire/protobuf tests, not adverse authentication/crypto/GSS
sequence tests. No test substitutes a private callback or manufactured provider.

The initial missing-interface red predates the no-writable-alias controller fix;
its failure is compiler evidence only. A later controller setup refactor
accidentally overwrote the container name with a source filename; Docker refused
it before container creation (exit125), and no compiler/test ran. That failed
attempt is retained with cleanup not passed. The corrected final run uses a
fresh output and records the actual successful cleanup. All receipts, including
reds, remain under the paths/hash pointers in verification.json; none is replaced.

An independent parent replay of the final18 frozen inputs also passes all11
groups. Its nine produced classes and component JAR match the writer's final
run exactly; actual resource origins, pinned artifacts and mandatory compiler
cleanup are independently checked. The compact parent receipt is recorded in
verification.json. This repeats only the pure component cohort.

## Limits of these results

The body read and scan precede generated materialization by source inspection;
remaining-byte tests observe pre-body-read refusal. Neither proves exact total
heap or allocator payment. The decoded limit occurs after an external provider
has already allocated its answer; deadline metadata/evaluation admissions do
not execute or interrupt any provider. No outgoing chunker, authentication,
strict20/all-context-flags confirmation, live record exchange, listener, ordinary
client coexistence, worker/throttler/peer retirement, native closure, vault,
Host/Reader/application acceptance or distribution acceptance is qualified.
Setup/allocation/release-fault injection and hard-death behavior are unrun.
The unrelated stopped SASL validation remains stopped with no substitute proof.

The15 owned source/guide files pass the scoped staged whitespace check. A full
staged check reports18 existing diagnostics in byte-identical upstream context
files (trailing spaces, a blank EOF and an equals-sign license separator). Their
nine inventoried original hashes remain exact; verification.json records the
exceptions. Upstream sources/license text were preserved rather than rewritten.

The current portable-controller writer and independent parent replay each pass
all11 groups over the same current18 inputs. The earlier hardcoded-socket
controller results remain historical; only run_checks.py changed in the compiled
input cohort, and current classes/JAR match those earlier artifacts. An actual
non-socket CLI input is refused before output creation or any Engine call.
