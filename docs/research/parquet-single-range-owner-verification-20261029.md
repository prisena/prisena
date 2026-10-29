# Parquet single-range original owner preservation

The leaf's read_random_access_range previously always allocated a complete
BytesMut destination and copied reader chunks into it. For one complete valid
range<=8 MiB, it now returns the reader's original Bytes after the same exact
length validation. Invalid/empty/out-of-file guards, addressability checks and
failure strings remain unchanged. The >8 MiB allocation/chunk/copy/freeze body
is byte-identical. No API, source revision, format/type profile, dependency,
selected quote or cap changes.

Exact source before SHA256:
`77668bfa59d0a6600175cab9164f01dabdfda421748e1c62bb1d4e32c4c3db22`.
Installed source:
`ed2817b9907b67eea9adde631a03726ec008ee39cc7e53c0b8202b78d93cbf9f`.
The production delta is seven lines. One new positive private owner test covers
16 bytes and exactly8 MiB at nonzero offset, original and clone/slice pointers,
and owner Drop only after the last slice. It models no payer or credential.

## Actual installed checks

Rust1.98.1 locked/offline on the actual independent worktree:

- New owner test passed; compiler/test log SHA
  `90b8e210b7051f493950a96d7914b47fe90748e4f3bdd2331cb94fe71bb1d8b3`.
- The selected random-access suite passed6/6: overview, complete Open, Preview,
  Page Detail, the new owner test and one existing format mutation case matched
  by the broad filter. The100,000-page case was explicitly skipped. These are
  project Parquet tests; no HDFS authentication or stopped workload substitute
  was selected. Log SHA
  `c8d7e8fc8082cb5adb095cb74cc230c10a102178d447e53a6a132ef6ddc0bf01`.
- Strict Clippy --lib --tests for prisena-parquet passed with -D warnings,
  log `7d90f42b718b3dcb0ea017eb0ce0b5bdf2a40501c4d1e8ca697b21d369ec5b70`.
- Rustfmt and git diff --check pass. The installed byte hash and the unchanged
  larger-range body were checked mechanically. Manifest/lock/wire types are
  unchanged; no generated output or new Tauri permission is involved.

Independent Standards/Spec source review reported zero P1/P2 and confirmed
exact input/candidate hashes, unchanged larger-range body and the limited owner
Drop claim. It did not repeat compilation or extend native qualification.

## Source ownership and remaining integration

Returning the original Bytes preserves its owner; observing T::drop in the test
does not prove Bytes::from_owner's private control Box has already deallocated.
No HDFS RangeQuarantine, cross-role payment, original Job grant or registered
async producer is installed by this change. New Arrow control and coalesced
output owners still require their real original payments. The unchanged larger
copying path cannot be declared paid merely because input chunks were paid.

The normal NativeInput, original Host funding, private Reader producer/final
receipt and full native browse/inspection/Preview/read-only SQL gates remain
open. No native application or HDFS/allocator/security acceptance is claimed.
