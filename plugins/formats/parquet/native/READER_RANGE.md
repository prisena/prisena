# Reader range backend kernel

`src/source/reader_range.rs` implements the Parquet side of one serial Reader
range lane. This is HD-14's **unregistered kernel**, developed before HD-13's
real Open source/Job import is available. It does not enable HDFS Open, add
`readerRange` to declaration schema v11, register a native backend or label
ordinary bytes as an observed HDFS witness. Those integrations remain pending.

The production channel implementation accepts only the existing SDK
`FundedRangeChannel<A>`. Its synchronous read performs the existing complete
range-token check, private paid quarantine, Bytes seal and post-seal authority/
original-deadline fence. The kernel adds no source grant, transport retry,
prefetch, complete-file staging, background task or runtime. The implementation
uses the existing `ParquetRandomAccess` interface, but both creation and polling
of its one named future are restricted to the same original blocking producer
thread. A `Send` future moved to another thread refuses before payload I/O.
After acquiring the pending slot, admission rechecks the sticky failure before
allocating the named Future. A foreign destructor can release its slot before
its old Box backing is freed; that release cannot admit a second backing. The
deterministic regression holds the old Drop open across the new CAS and verifies
that the new refusal remains zero-sized, with the original loan still held.

A borrowed Mutex serializes the caller's channel and 468-byte control workspace.
One pending future is admitted before its Box is constructed. Refusal uses a
zero-sized future and an empty internal String, without a second future backing
allocation or error-body allocation. The typed first failure is sticky. **The
final native adapter must consume that typed failure and map it to the fixed
`AdapterFailure` context before returning any error to a product caller. An
empty internal error is never product copy.** The tests exercise that mapping.

Dropping an unpolled future cancels the lane. Canceling during a synchronous
read closes admission; the live call and its original payment are retained
until the actual call returns under its original authority/deadline. Its body
is then discarded and the channel closes. No cancellation here proves a remote
join, Reader exit or Host reap. A successful adapter-local `retire` only returns
the borrowed lane to the original owner; that owner still has to finish the
Reader and pass independent Host current-source/reap and value-alias gates.
Raw adapter Drop closes rather than implicitly finishing a Reader.

## Original funding seam remains closed

`OriginalBlockingAdapterHold<P>` has no production constructor. Its test-only
constructor owns a finite fixture loan; that is **not** a production payer or
native qualification. The eventual HD-13/SDK owner
must create the hold only from the actual HDFS Open execution account, original
source/Job and authenticated disjoint Host Format share. It must establish that
the caller is the original registered blocking producer, then reserve before
construction and borrow the hold until the adapter, native Mutex and boxed
future backing are actually gone. It cannot be made from caller amounts,
quotes, `true`, a Query/local/S3 account or a captured-copy account.

`BlockingParquetRanges::layouts()` identifies the actual requested Rust layouts
of the complete adapter and its named future. It does not price the selected
platform Mutex backing, the 468-byte control workspace, the external caller/
driver/Task or allocator overhead. Those require the owning complete cohort
census, without double-paying any existing extent. The channel, quarantine and
returned Bytes retain their existing separate original loans through aliases.
No layout measurement opens this constructor or proves payment.

The external hold owns `P`, and a single-claim retirement latch belongs to that
same owner. A normal adapter Drop physically destroys its Mutex before marking
adapter retirement; the borrow keeps the external payment alive until that Drop
and the actual future Box destruction return. Forgetting an unpolled or already
Ready future leaves the pending slot unresolved. Forgetting the complete adapter
never marks retirement. In either case the external hold conservatively retains
the **actual owned payment** with `mem::forget`, rather than refunding it or merely
reporting a nonzero counter. Finite fixture tests check normal loan retirement
and all three forgotten-owner paths. This retention is a failure fallback, not a
successful drain, account-zero proof or substitute for the original owner join.

The unit fake implements only the private channel seam. It uses the tracked
trusted Parquet fixture to test the real leaf's bounded capture, exact extents,
one-slot behavior, typed refusals, cancellation and thread affinity. It mints
no validated SDK token, authenticated partition, source authority, final Host
receipt, Session or native acceptance. HD-13 supply/import, schema v12/backend
registration, observed-witness provenance and paired native qualification remain
separate unfinished work.
