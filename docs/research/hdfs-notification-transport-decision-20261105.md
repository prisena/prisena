# HDFS notification transport decision evidence — 2026-11-05

ADR-0255 now records a coordinator-accepted design under the existing owner
delegation. Implementation and native qualification remain separate. Its
[original unaccepted proposal](hdfs-notification-control-proposal-20261104.md)
is preserved verbatim; the accepted bodies of ADR-0228/0245/0249/0254 are unchanged.

The superseded special-Tonic sender WIP was archived before replacement, against
`0e2dfd5bde1211dd676ef8e1ecacb66d7c403190`, with all21 modified/new source files.
The private archive is
`/private/tmp/prisena-reader-superseded-tonic-sender-20261105/complete-wip.patch`,
SHA-256 `f88ec45a547c11eff727de4a8940c6680613b21ae0b22af031942fbbb01e8102`.
Its companion manifest records every source file size/hash and the exact source
checkpoint. That WIP was not compiled, tested or natively qualified. The earlier
Host CP1 checks retain their earlier exact-source binding; they do not verify the
later WIP. No production Some profile or Source constructor was opened by it.

The selected-library memory experiment used the root-selected registry graph:
Tonic/tonic-prost0.14.6, prost0.14.4, Hyper1.11.0, h2 0.4.15, Tokio1.53.1. Its
final two tests passed: independent canonical Bytes uniqueness plus actual
underlying successful flush distinguished small copied output from the earlier
DTO/backing release, without another application message, ping or WINDOW_UPDATE.
Its initial mismatched-transitive/early-incoming-close failure is separately
archived and is ineligible evidence. Neither experiment paid the original
application controller, DTO, queues or generic library backings.

The full ownership inference was rejected by concrete source inspection:
Tonic's EncodeBody retains its BytesMut encoder allocation/tail while RunJobs
stays open; h2's frame Buffer retains slab capacity after DATA entries are
removed. A payload anchor and flush cannot prove those separate backing
allocations were physically destroyed. These selected immutable source files
were read locally; their SHA-256 values are:

| Selected source | SHA-256 |
| --- | --- |
| `tonic-0.14.6/src/codec/encode.rs` | `ecda7904e0b103187118d1034f90c60729c29db438a95652595f9106f63e3ad2` |
| `h2-0.4.15/src/proto/streams/buffer.rs` | `631aa4360b7b942c3899c6fb7455e682655c3ac099a170d5c3d566af3fec8318` |
| `h2-0.4.15/src/codec/framed_write.rs` | `e1e503c5ad20e51795fc11ef896e162cbcfd31d01d4c6e4e9d1d0f250792f4ee` |
| `bytes-1.12.1/src/bytes_mut.rs` | `48bf55ffb1e3062082cae343c223e063104e3eee0a18f291a72942026062adbd` |

Moving all HDFS retirement facts to the existing reverse connected descriptor
datagram removes these notification bytes and growth from Tonic/Hyper/h2. It
adds no lane, FD, task, endpoint, credential, amount or fresh account, and gives
no broad library exception. Ordinary Jobs retain their existing codec. Exact
fixed framing, independent original Source/import/Format payments, actual ACK
and no-publication binding, physical sender/receiver destruction and retained
unknown debt remain required. Schema-v12/backend registration, a genuine native
Source factory, full original caller qualification and fresh paired Reader
acceptance remain implementation/verification work.


## Worker migration component checkpoint

The private protocol now describes three separately measured role layouts and
reserves the former gRPC JobEvent fields/names3–6. The selectedprotoc33.4
include-imports/include-source-info descriptor is68,631bytes, SHA-256
51aa860d8a7bc57e5b1a6ef6ecdfc36c9a37d92ac52cf2c5f7da43e2996cc06e.
Root independently measured it before updating the expected descriptor pin.
Source/import actors exist before Submit; future Format allocation consumes
only its same-original prepaid share after an independently matched original
partition key. Existing Job driver emits fixed datagrams and frees actual
Arc/Weak/Mutex state before final Control. Claimed-FD rejection receipts are
separate from published-Job cleanup; unknown/late-insert failure retains debt.

Initial actual tests caught two repairs: all read-only amount/IPC checks must
precede the ownership-moving Format-preparation step (original Capacity
assertions preserved), and Darwin AF_UNIX ENOBUFS is atomic no-delivery
backpressure as well as WouldBlock. The pending exact frame/ordinal is retained;
no successful packet is retried. The real socket/backpressure and System.dealloc
before Control assertions remain. Actual final component results: all-target
Runtime/Hostcheck0, reader-open requirements tests0, HDFS execution16/0,
private reader-job4/0 and Runtime/Host strictClippy0. Logs bind the frozen source
under reader-reverse-cp3-{first,gates,repaired}-20261105 on the verification host.

Actual Format sole-waiter construction/reap alternatives, full forward source
header/metadata custody, SDK/Parquet consumer/Session/result encoding aliases,
complete selected native qualification and application registration remain
separate unfinished work. Reverse fact retirement does not prove ordinary
Submit/result transport backings gone. No Source/Some profile/HD15 entry was
enabled by this checkpoint; no new lane, task, FD, credit or ceiling was added.
