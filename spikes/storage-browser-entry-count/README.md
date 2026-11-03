# APFS directory entry-count probe (WP13-M)

This standalone macOS SDK probe calls `getattrlist(ATTR_DIR_ENTRYCOUNT)` with
`FSOPT_NOFOLLOW` for one caller-supplied directory. It does not enumerate, create
or modify files, and has no application or Cargo integration.

`entry-count.c` is the exact source used by the coordinator on 2026-11-02.
`observations-20261102.json` preserves that already executed finite result, with
temporary fixture paths replaced by descriptive labels. This preparation branch
did not compile or rerun it. Its SHA-256 is
`cac22c83ba2721986ecde4bf777ac7f68e45b79bfa7181dd49321eb7c0eb6a40`; the recorded
binary SHA-256 is
`2979bbe98aaf12e3ac0e1e2e2ee9cfc6dfa9f8dfa7adafe113bca58a5f3e0c74`.

On macOS 27.0.1 arm64, a stable ordinary APFS directory returned 100,000,
and stable case-sensitive APFS directories returned 9 and 10,001. All matched
the coordinator's independent `os.listdir` count and returned eight bytes with
status/errno zero. These are three count-accuracy observations; they establish
no timing, concurrent-mutation consistency, Browser reach, source authority,
count UI or native application acceptance. The small case-sensitive fixture
does not qualify a million-entry directory on that volume.

When the coordinator allocates a measurement slot, compile outside the tracked
tree and pass an existing, stable, non-secret fixture directory:

```sh
xcrun clang -std=c11 -Wall -Wextra -Werror -O2 \
  spikes/storage-browser-entry-count/entry-count.c \
  -o /private/tmp/prisena-entry-count
/private/tmp/prisena-entry-count /absolute/path/to/owned/stable/directory
```

For a new result, retain the source/binary hashes, OS/architecture, actual volume
type/case mode, enumeration oracle and returned record separately. Do not relabel
the 2026-11-02 record with a later source or binary, and do not place generated
binaries or fixture names in the repository. The caller owns fixture creation
and cleanup; this tool deliberately performs neither.

The [WP-P D9 preparation ledger](../../docs/research/storage-browser-performance-20261031.md#14-d9-trigger-data准备台账2026-11-02)
records the remaining measurements and the unchanged ADR-0243 gates.
