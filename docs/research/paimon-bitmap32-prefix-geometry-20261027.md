# Bitmap32 prefix geometry prerequisite

This source-only follow-up adds `deletion_vector::inspect_bitmap32_prefix` to
inspect exactly the caller-held eight bytes containing the BE length and magic.
It returns only a checked stored-frame size after confirming Bitmap32. The
complete `admit` constructor shares the same check and remains the only way to
obtain a checked borrowing view. Other encodings do not inherit Bitmap32's
length+8 convention.

The caller still applies source/range/storage limits before I/O, pays the fixed
scalar work and owns the original bytes. Prefix success does not verify the
index version, CRC, portable structure, cardinality or physical-file row count.
It grants no source, native reader, Query P/W or row authority. Existing complete
admission still requires every original check and its cumulative work budget.

The two original Java frame records in `test-data/paimon-pk-oracle-v1/oracle.json`
supply length22/stored30 and length24/stored32 cases. Tests also distinguish
prefix success from truncated or corrupt complete-frame admission and cover
signed lengths, declaration mismatch, unknown/Bitmap64 magic and the caller-paid
allocation-free scalar path. No fixture or Java source is changed or rerun.

Both pure-leaf feature modes pass their complete unit suites: no-default 127,
metadata-zstd 145, with zero failed/ignored/filtered; warnings-denied all-target
Clippy passes in both modes. The normal/build dependency tree contains no
DataFusion, Arrow, Parquet, SDK or Worker. The original84 fixture inputs, lock
and all118 native-cache file bytes/modes/mtimes remain unchanged.

The actual test executables, depfiles and fingerprints are copied and bound to
37/40 actual local source/fixture inputs respectively, with only the two changed
Rust files supplied by the frozen working tree; other inputs match Git base
`d9700dd6cbb2084d537056f59480bd18c2f3c163` exactly. This is a pure-leaf result,
not a Worker feature, native allocator or application qualification.

- Source/artifact summary:
  `/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-paimon-dv-prefix-first-c463m8he/summary.json`
  SHA-256 `ea816f5a1665e9b65cd5d60118f095591617b324e619805de8321e2bcaa17208`.
- No-default binding SHA-256:
  `fe1338fab763b82396ba744ea0fca119479a026dc4e45ce928217c0d7dcc30e4`.
- Metadata-zstd binding SHA-256:
  `083a67bed89a62c037184c69072793211c2fb1a59b563c7d171035c21c7d11f0`.

This follow-up does not activate DV/PK rows or supply Open association, actual
physical EOF, masking, complete storage admission or native acceptance required
by [the Paimon plan](../PAIMON_PLUGIN_PLAN.md).
