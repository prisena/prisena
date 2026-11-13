# Complete token-free Format source metadata codec

This HD-13b checkpoint supplies only a value/frame codec. It does not install a
Source grant, Reader readiness, descriptor import, original payment, successful
qualification or HDFS Open. Host/Worker integration and paired native acceptance
remain separate.

`hdfs_source_metadata::MetadataSpec` borrows a repeatable exact-size block
iterator from the actual immutable observation. Its exact `encoded_len` precedes
caller allocation and payment; encoding writes only into that exact supplied
extent. Host callers need no temporary copied block vector. The frame carries
only fileId, length, modification time and the complete ordered block vector
(pool, id, generation, offset, length), beside its fixed version/build header.
It contains no location, SPN, protocol request, credential or block token.

The Worker decoder borrows the whole original paid frame, validates the complete
contiguous vector and every text/extent, and exposes immutable views. The digest
uses the existing Reader's exact canonical content fingerprint. It is correlation
only: full-content equality retains every value, never a digest-only baseline.
The original slice fingerprint entry delegates to the equivalent borrowed
iterator implementation; its byte format and allowances remain unchanged.

The finite metadata FD cohort retains a 16 MiB frame bound and the existing
Reader's 4,095-block, 255-byte pool and Unicode-control contour. These limits do
not authorize a file, FD or byte allocation. The actual native Source importer
must pay its complete backing/control quote, claim the metadata-only FD once,
import outside the registry lock, then revalidate the actual Source/Job/current
scope before installation. Its original persistent witness share is distinct
from Parquet capture P and transient reading W/quarantine.

## Checks performed

Seven new codec tests and three existing Reader Source tests pass. The new cases
cover canonical roundtrip, every truncation, trailing/build/fingerprint refusal,
complete changed-content inequality, malformed ordering, empty file, printable
Unicode, exact 4,095/4,096 boundary and oversized-frame preflight.

An independent review found that the initial codec checked only ASCII controls,
where the existing Reader uses `chars().any(char::is_control)`. Two new encode
and raw-frame decode regressions actually failed on that source (2 failures,
exit 101). The sole production correction adopts the existing Unicode rule;
the identical regressions then pass with all seven new cases. No original
Reader rule or assertion was relaxed. Red source, original executable, logs and
the succeeding executable remain preserved.

Locked Contract library/test Clippy with warnings denied passes. The first
workspace format check found only a module-declaration ordering difference in
`lib.rs`; that mechanical move was applied and static format/diff checks pass.
The seven/three tests and strict result belong to the source immediately before
that declaration-only move. No other Rust body or test changed afterward. The
next substantive build will cover the sorted declaration as well; no extra
Cargo round was performed for its ordering alone.

Exact records on the verification host:

| Record | SHA-256 |
| --- | --- |
| Original candidate source manifest | `4bd7832cf89fb102fc45fd2ecf555e95acd885f6b6bc09dec3b84ee76a66f439` |
| Executed Unicode-red source manifest | `ad1bf7d008682772be93b019cfc591c9d8d88348650b2fe01cca386ad34af660` |
| Executed Unicode-green source manifest | `7123a6c6cdcdd1d3d952d6c9158da2504a1ace694c4c0c2cd993f9bb2669ba6a` |
| Final declaration-sorted source manifest | `3d60beeb68be12107fd5dde5d7e13e764328bb3be758baa7f49d228febe97879` |
| Red test executable | `f615a975b28b80a7eebd8d069a7758b43aa83978f6f2f222ed8ae37664ef368e` |
| Green test executable | `cb04ef194a10be67432091e9e9e6b1c6f1a59f52f8c837925e61d4141d913331` |

No native App, Reader, fixture, vault, network or FD import ran. The shared Cargo
lease used two jobs, no incremental compilation or new target, stayed above the
15 GiB boundary and was released after compiler exit. The added Contract source
changes BUILD_ID; final Host/Worker source composition and fresh paired artifacts
remain mandatory before any application qualification.
