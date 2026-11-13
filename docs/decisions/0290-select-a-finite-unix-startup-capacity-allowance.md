# ADR-0290: Select a finite Unix startup capacity allowance

- **Date:** 2026-11-07
- **Status:** Accepted accounting policy under the owner's standing instruction
  to complete the Reader work. Complete startup/source and native acceptance
  remain required before selection.
- **Scope:** Supply the independent AF_UNIX capacity allowance required by
  ADR-0252. This adds no kernel-memory, credential or reader exception.

The selected same-binary Reader startup creates three Unix stream pairs. Each
of their six ends initially admits 8 KiB in each direction and is configured
to 64 KiB in each direction. Reserve a separate capacity allowance of
`6 * 2 * (8192 + 65536) = 884736` bytes before any pair is created. Both initial
and configured capacities are included through the transition. This is a
conservative capacity-based accounting share, not an observed allocation or
a claim about actual socket bookkeeping, mbufs, kernel memory or RSS.

Bind this fixed policy to the selected startup source, macOS 27.0.1 / Darwin
27.0.0 / arm64 cohort, pinned SDK/libc ABI and the actual initial/configured
capacity checks. Unsupported cohorts, changed defaults, failed configuration
or mismatched readback refuse and close actual owners. A larger observed value
never selects a larger allowance. The source still checks all six ends and
their send/receive capacities. Three temporary spawn-source duplicates add
descriptor ownership, not three more socket-buffer allowances. Child standard
streams and temporary descriptor checks remain separate measurable controls.

The public XNU reference used by the existing adapter documents the shape of
the two default sysctl values; it is not established as the installed Darwin
27 kernel source. This policy therefore makes no exact installed-kernel
allocation claim. ADR-0252's named kernel/spawn/loader/OS-stack residuals remain
explicit and are not priced as zero. An administrator changing defaults across
the bounded checks can still create an undetected ABA window; the supported
cohort assumes stable defaults during startup. No application-owned Rust buffer,
copy, task, descriptor or credential may be moved into that residual boundary.

Core may compose this independently selected capacity share only with the
complete actual Host/child/runner/settlement source census and genuine original
payments. The getter alone creates no qualification, account, socket or process.
Keep the existing Job/aggregate/Reader/task/queue ceilings and actual
per-domain FD-close, join, reap/group-absence and physical-free-before-credit
gates. Insufficient original headroom must refuse before constructors; failure,
cancellation, partial pairs/duplicates and changed capacity must preserve the
same original debt until their actual owners retire.
