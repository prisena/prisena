# Independent narrow source review: corrected NN PaidArc

Standards: **0 P1/P2 findings**. Spec: **0 P1/P2 findings** in this owner-retirement
correction. This is not a new whole-leaf, allocator, runtime, native or acceptance
review. The old V2 finding is fixed by the reviewed correction; its former
zero-finding review cannot be relabelled as having covered the old defect.

Reviewed exact candidate: `/private/tmp/prisena-hdfs-nn-install-v2-draft-20261029/`
`snapshot/crates/prisena-hdfs-nn`. `src/listing.rs` SHA256 is
`2a4023b96706b986bd126648ee8956bceddfd5fa7b962520d8ae010d4439a965`;
`src/transport.rs` is
`35da3d89a7d276c5ab61b66bbe0a2547b1d48a503b9a0d674c890824e4c3bf32`.
The retained exact zero-context delta is
`d32c7e100cd5285b34ac1f887dcdbe10e6c15dccc96a449f76fd23159a6f1e89`.
Structured facts: `prisena-hdfs-nn-paid-arc-narrow-review-facts-20261029.json`.

## Standards

The safe private wrapper adds no unsafe code, public wire/interface, allocation
or provider/runtime dependency. Its invariant-only `expect` sites cannot be
reached through malformed file/network input: `None` exists only during its own
exclusive Drop after `take`. Names and comments state the owning payment purpose.
The scope remains the original two private owner families rather than a general
public smart-pointer API. No documented standard breach or actionable baseline
smell was found in this delta.

## Spec and source evidence

- `src/listing.rs:10–39` keeps the `Option<Arc<T>>` tuple field private to the
  listing module. `new` creates only an ordinary strong Arc; `Clone` immediately
  rewraps a strong clone. Deref returns only `&T`. There is no raw Arc accessor,
  `Weak`, downgrade, raw-pointer conversion, `new_cyclic`, `DerefMut` or caller
  allocator. A search of all five production source files found only these Arc
  operations. The publicly exposed Directory/page/cursor types expose borrowed
  projections, never the private wrapper or Arc.
- `PaidArc::drop` takes its sole Arc into `Arc::into_inner`; the ordinary Arc
  destructor cannot later run on that moved field. Every private owning alias
  uses the wrapper, so concurrent final wrappers all take the same into_inner
  path. A nonlast into_inner decrements one strong reference without dropping T;
  the unique final decrement reads T and releases the implicit Weak before
  returning T. No externally retained Weak exists to prolong the backing.
- This ordering was checked against the actual pinned Rust 1.98.1 source:
  `alloc/src/sync.rs:1230–1255` uses ManuallyDrop, Release fetch_sub/acquire,
  ptr::read, then `drop(Weak { ... })` before `Some(inner)`. The Weak Drop at
  `:3498–3520` invokes allocator deallocation for the final weak reference.
  The source file hash is
  `5df6230fefb967e2059a97de56d50bf2452f4805b22009f603faaa89c027a0d1`,
  matching the retained ledger source index. Thus the caller's outer
  `drop(Arc::into_inner(arc))` drops the moved payload and its original permit
  after the original Arc allocation's allocator deallocation. This is allocation
  lifetime evidence, not a claim that cached allocator pages leave RSS/kernel.
- All DirectoryState and Retained links, Directory, ListingBatch, ListingPage,
  PageCursor and ServerCursor links now use PaidArc. Both constructors and the
  transport/listing function parameters are changed consistently. Existing
  clone/move/page/server continuation paths create only further PaidArc aliases;
  no old bare Arc owner remains in another source file.
- DirectoryState and Retained still place their original payment after their
  dependent payload fields. After Arc backing retirement, normal field Drop
  releases owned path/entry buffers and nested directory aliases before that
  payment. `mem::forget` could only leak the owning Arc/payment, never claim zero
  while freeing the owner; the public surface adds no new way to construct one.
- The delta neither removes nor lowers a Claim. Directory and listing quotes
  still use the actual `size_of` owner types plus their original 16 KiB/64 KiB
  enclosures. Cursor quotes still use actual cursor types. There is still one
  Arc allocation per DirectoryState/Retained and no new heap box, retained vector
  or copied projection. Public method signatures, RPC choices and bounds remain
  unchanged. No physical allocator/RSS bound is inferred from this source review.

No compiler, test, executable, Docker, authentication, credential, network or
service command was launched for this review. No raw runtime/authentication logs,
provider tests/testdata or stopped paths were interpreted. Only the narrow
production correction, its metadata, and pinned std implementation were read.
