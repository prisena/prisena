# Paid mapping storage for HDFS observations

`allocate` implements the file-observation Storage interface with one exclusive,
anonymous private mapping. It validates typed length/alignment/arithmetic,
rounds to the actual platform page size and obtains the complete backing payment
before `mmap`. It initializes the exact requested extent without a Vec or hidden
user-space allocator backing. Empty storage performs no mapping or backing debit.
The mapping remains stable until the owning value drops.

The returned permit is `Send + 'static` and must independently own the original
local/aggregate debit; borrowed views do not satisfy the contract. The enclosing
observation's OwnerClaim pays the inline handle. Permit/controller allocation
and execution/runtime ownership retain their separate original payments.

Drop scrubs every mapped byte, including spare page/padding, then calls `munmap`
before releasing the original payment. If release cannot be confirmed, it retains
the debit and latches a process-level failure diagnostic. Later allocations
refuse; already admitted concurrent work is still independently funded. This
latch is not a linearizable cancellation fence or an actual Job/account-zero
receipt. There is no claim of complete secret-copy erasure.

The byte charge is the complete page-rounded user mapping. It does not measure
kernel mapping metadata/page tables, physical RSS, swap or thread stack. Those
are not hidden user-space allocations by this adapter. It adds no source/file
access and no network, JVM, MIT/Heimdal, vault or environment entry point.
The application target remains macOS; Linux is used for the separate Docker
component cohort and must retain its own artifact evidence.

```sh
cargo +1.98.1 test -p prisena-hdfs-mapped-storage --lib --locked
cargo +1.98.1 clippy -p prisena-hdfs-mapped-storage --all-targets --locked -- -D warnings
```

The tests exercise actual normal mapping initialization/mutation/Drop, empty
storage and preallocation page-rounding refusal. They do not force an OS release
failure or run authentication/protocol fault workloads. See the
[verification record](../../docs/research/hdfs-file-observation-storage-verification-20261029.md).
