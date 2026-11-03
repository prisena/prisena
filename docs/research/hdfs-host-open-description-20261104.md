# Host read-only HDFS Open description and strict control syntax

Date: 2026-11-04. This Host increment is based on the fixed Worker description
interface integrated as `14e886c4` (peer `f9fb4f58`). It closes the read-only
query needed before metadata prepayment. It does not enable a Source, Reader,
private retirement proof, reverse-lane policy or new resource allowance.

`WorkerConnection::describe_hdfs_open` only queries a locally selected Open
operation. The description remains bound to the actual connection and the
original lane's authenticated context, contract/catalog identities, build and
target cohort. Those expected identities are moved from the reply only after
matching the original local startup binding. Unknown/non-Open/unavailable
profiles refuse. The actual Runtime handler reads its startup-frozen resolved
profile without executing an adapter or creating Job/Source/FD/account state.
The shared checked quote keeps witness and pregrant-control subtotals distinct;
neither the descriptor nor these numbers produces complete qualification or
funds. Actual native Source/current-scope and original payment gates remain.

The proposed reverse descriptor-lane decoder uses only the existing connected
socket, a fixed stack frame and a bounded ancillary buffer. It performs one
nonblocking read, requires exactly 523 canonical bytes and no ancillary data,
and drains/closes every unexpected delivered right before rejecting. It creates
no FD duplicate, task, heap error or retirement fact. Its source is included in
the build closure. Native policy adoption, original subscription storage,
sender-buffer retirement and an actual local receiver-retirement producer are
still separate work. Ordinary preparation continues to refuse Reader sources;
unsolicited Reader readiness/retirement events cannot create a subscription or
refund through the ordinary Job path.

## Executed checks

The final nine-source-file manifest is
`/private/tmp/prisena-hd13-host-description-lintfix-20261104.json`, SHA-256
`3110635b7adea3c41b1bf49195606a3ad6dc1e277a1b0308b5dc0f4f203d9168`.
The execution record is
`/private/tmp/prisena-hd13-host-description-verification-20261104.json`, SHA-256
`9b3a657d454b9a761fbd5f5234078cfb77f577118e27dd793ebeac2eb45f1d46`.

Thirteen tests passed: Host description identity/cohort shape (1), actual
unavailable-profile RPC with an ordinary connection (1), strict local reverse
syntax/right closure (3), shared quote arithmetic (3), actual frozen Runtime
description/context checks (2), original Generation-loss regression (1), and
the proposal's fixed control codec (2). Core/Host/Contract library checks;
Core/Host/Contract/Runtime all-target Clippy with warnings denied; engine-free
Host/schema graphs on both macOS targets; formatting and diff checks pass.

The initial library check caught the existing Generation loss snapshot's new
protobuf Option field; it now initializes/clears Reader readiness just as it
clears ordinary credential readiness. The first strict run found four Copy
fixture clones and an explicit non-Drop borrow-ending call. Only test style was
changed; actual FD-close ordering and all assertions remain. Both first logs
are retained. The affected tests and strict gate were rerun on the frozen final
source, which stayed unchanged thereafter.

These are component/transport design checks, not paired native acceptance.
No external fixture, credential/vault operation, Source constructor, Reader
startup, full Worker matrix, PR publication or merge occurred in this gate.
