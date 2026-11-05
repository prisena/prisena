# Carry the authoritative Reader header in the original sealed metadata FD

> [ADR-0259](0259-import-reader-pregrant-before-control-decoding.md) refines original pregrant timing before control decoding. This navigation preface changes no accepted body or qualification status.

**Status:** Accepted design, 2026-11-05, by the coordinator under the owner's
2026-10-31 standing recommendation delegation and current instruction to finish
Reader integration. This is not completed implementation, original-payer native
qualification, plugin registration or HDFS Open acceptance. Accepted bodies of
ADR-0228, ADR-0249 and ADR-0255 remain unchanged.

**Later allocation rule:** [ADR-0257](0257-adopt-selected-existing-backing-before-hdfs-ownership.md) selects a closed source-checked adoption rule for existing transport and native adapter/base backing; this accepted body remains unchanged.

The private Source header currently crosses Prepared/request/protobuf/Tonic
owners as copied String/Vec fields. A Job ACK or flush cannot prove destruction
of a persistent encoder or frame-slab backing. Keep the complete authoritative
header with its original owner and encode it once before the full witness into
the SAME existing read-only unnamed metadata FD. Ordinary gRPC carries only
bounded opaque ticket/reference, without a second full Source/payment DTO.

1. The canonical original native owner retains complete Source reference,
   opaque Connection Revision, Connection/Binding, immutable Source epoch,
   readiness/release/initial Source pregrant, independently selected metadata
   profile, provenance and complete content witness. An operation header adds
   its own actual original Window/intention, operation/pregrant/readiness/profile
   expectation, absolute deadline and predebit descriptors. It contains no future
   published Job. A later reading Job retains the Source epoch/root and receives
   its own actual original operation/task/control/header loan and pregrant;
   the initial import nonce is never reused as a later operation's grant.
2. The combined immutable FD retains the existing16MiB metadata-input ceiling;
   a separately bounded header consumes that same checked extent and does not
   add another allowance. Exact header, witness and whole-FD lengths are checked
   before allocation/sealing/import. Borrowed HeaderSpec/HeaderView and segmented
   encoding may avoid an extra combined Vec; they create no Source or money.
   Whole content equality, fingerprint, profile and source/activity fences remain
   separate and mandatory. No credential, token or HDFS service key enters this
   Format header.
3. Core's genuine original factory prepays actual canonical/header/input backing,
   RO sealer/FD twins, registered blocker, native clone/controller and receiver
   overlaps before construction or dispatch. It retains actual original custody
   through the last real Host Prepared/request/FD owner. An erased ownership
   envelope cannot substitute an arbitrary payer/amount or refund before its
   own backing physically frees. No new lane, FD, runtime, task, credential,
   endpoint, account, limit or broad library exception is introduced.
4. Host derives native Prepared and Source/import subscription expectations from
   the genuine original source/header owner, not a gRPC echo or amount. Install
   their separate original-paid nodes before the first metadata right or Submit
   can leave. The actual authenticated ACK still binds the published Job; a
   header/early retirement frame cannot manufacture that identity. The generic
   opaque ticket protocol retains its own bounded native bootstrap/caller census;
   no ACK/flush is relabelled as complete Source-header storage destruction.
5. Worker actually claims the original FD, validates read-only/unnamed kind and
   exact extent, bounded header/build/identity/profile and the SAME complete
   witness under the original native grant before materialization or payload.
   No decoded descriptor creates a fresh account, Source or resource allowance.
   Unsupported profile, wrong current identity, stale nonce, malformed extent or
   witness mismatch refuses. Partial owners and the claimed FD must physically
   close/drop before the separate NoAcceptedJob retirement producer can emit;
   rejected ACK alone proves no cleanup. Unknown outcomes retain actual debt
   until their real role receipts or sole native Format-epoch reap alternative.
6. Retained Reader wire export is fallible: the Source registry must not clone a
   full Reader SourceAuthority/Open account DTO to satisfy an old generic wire
   getter. Host, Runtime and the SDK consume the selected typed native header,
   original sealed ownership and exact reader/backend bindings. Ordinary Local,
   S3 and captured-copy APIs preserve their existing ownership and codec.

This changes only private native Source delivery. Browser frozen contracts,
credential sheets/vault, accepted source/read/final-fence rules, format selection
and application activation are unchanged. Implementation must update private
protobuf/descriptor/build identity and all source inventories, with no dual
full-header compatibility path. Required source tests include exact caps and
segmented identity, malformed/wrong/stale fields, actual claim/close and partial
cleanup, one-use native prepare/supply, ownership through last real aliases and
deallocation-before-refund. Complete original caller/layout/feature/artifact and
fresh native Reader evidence remain separate gates before Source/profile/HD15
can activate.
