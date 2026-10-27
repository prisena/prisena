# Actual Hadoop READ_BLOCK handoff derivative

This source contract defines the actual Hadoop3.5.0 `DataXceiver`/`Receiver`
derivative. Source preparation supplies no compiler, runtime or enabled-listener
result; actual outcomes belong to the separate [ledger](../TESTING.md).
The owning implementation task is
[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826).
It preserves the existing stock creation/receive/dispatch path and adds one
explicit trusted GSS-worker entry. The complete enabled dual-listener/shared-
resource bootstrap is still absent. This cannot be installed as a working
DataNode package or counted as ordinary/GSS coexistence.

[source-changes.json](source-changes.json) binds complete original/modified
bytes and module/repository paths at Hadoop commit
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`.
[controlled-read-dispatch.patch](controlled-read-dispatch.patch) is the exact
unified derivative against those original repository paths. Original Apache
headers and unmodified whitespace survive; no stock SASL class is replaced.
The separately inventoried upstream originals are compiler/source context,
not a complete Hadoop/vendor/runtime source inventory.

`DataXceiver.create(...)` retains its ordinary role. The new package-local
`createGss(peer,dn,server,receiver)` accepts an explicitly supplied receiver;
there is no peer/frame/principal/mechanism inference, trial or fallback. It must
be called inside the already admitted GSS worker, after that worker constructs
its explicit context and receiver under the retained captured DataNode UGI.
The entire negotiation/read/write/close lifetime stays inside that same UGI
scope and worker. The bootstrap owns the receiver and observes `close()` in its
finally, including any prior disposal uncertainty. This source adds no default
credential factory, login or context-acquisition callback.

The immutable injected receiver negotiates once and supplies the exact protected
input/output and the same bounded logical READ/ack parser. On every reused GSS
operation, full version/op/logical-protobuf preflight precedes operation metrics,
`processOp` or a body handler. Only the admitted READ_BLOCK proto reaches the
new protected `Receiver.processReadBlock` helper. That helper retains the
original trace/conversion/`readBlock` behavior; the original stock parser calls
it after its unchanged parse. The existing READ token check, BlockSender,
checksum, storage and read-throttler path is preserved. The actual GSS trailing
ack uses the bounded parser, while stock ack parsing remains unchanged.

BlockSender's `baseStream` remains the GSS output adapter. Returning the raw
`SocketOutputStream` there would let its transferTo fast path bypass record
protection. The protected adapter cannot select that raw fast path.

The existing DataXceiver catches/logs business exceptions and closes its stream
in finally; the external GSS bootstrap must still observe its own receiver close
result and retain uncertain context/credential/native obligations. Peer close,
listener maps and metrics are not actual join, shared funding or native cleanup
proof. This patch does not fix the old DataXceiverServer admission/throttler/
counter/reset/startup model or enable another server instance unchanged.

Next source work must wire captured explicit credentials/context construction,
atomic combined admission, shared real throttlers, truthful Peer/server close,
transactional listener startup and actual worker/acceptor joins. Domain-watcher
ownership, enabled/disabled behavior and exact finite configuration/cohort
require their own implementation/evidence. The first development fixture may
explicitly disable domain sockets; that would qualify no domain handoff.

[The module guide](../README.md) owns participant/stream invariants and the
[server guide](../../../../docs/HDFS_CONTROLLED_DATANODE.md) retains all real
NN/DN/token/ordinary-client, allocation/funding, source/credential/expiry/native
and delivery gates. No tests, authentication, listener, production operation or
stopped abnormal validation ran during source preparation.
