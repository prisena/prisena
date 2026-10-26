# Hudi timeline-name prerequisite verification

Observed 2026-10-26 at source
`7e0a02bb83c736670f130fc8818d558dc5769b53`, based on the properties Open
stack at `ffe1d15f` ([#747](https://github.com/prisena/prisena/pull/747)).
The [source/log record](hudi-timeline-names-checks-20261026.json) binds every
changed source file and exact commands. The [leaf guide](../../crates/prisena-hudi/TIMELINE.md)
owns the API profile, limits, official sources and remaining semantic gates.

The pure module preserves each caller-owned basename and original ordinal,
including duplicate state files, ties and unknown evidence. Profiles 6/1,
8/2 and 9/2 expose requested/inflight/completed declarations, original textual
instant identifiers, explicit completion where present and labelled missing
legacy completion. Comparable-action aliases are separate from original
actions. It performs no sorting, state reduction, payload read, source capture,
archive loading, current-instant choice or file-slice selection.

Ceilings are 4,096 occurrences, 256 bytes per name, 1 MiB aggregate names,
32 bytes per digit-string instant and 4 Mi work units. All may narrow to zero.
Every name is validated without allocation, complete deterministic construction
work is admitted, then one fallible Vec reserves exactly the entry count.
Output strings borrow immutable caller inputs. Original caller interruption
errors survive. The quote covers that Vec and returned shell; source/witness,
caller error/checkpoint ownership and allocator overhead remain separate.

Integrated checks with Rust 1.98.1 pass:

- All 38 leaf tests: the 21 existing properties tests and 17 timeline tests;
  zero failed/ignored. Properties and timeline share the original test-only
  allocator observer; the properties parser's implementation is unchanged.
- Strict all-target leaf Clippy and whole-workspace rustfmt check.
- The independent verifier binds all 48 names from three exact official
  `cc5365b5` ZIP archives: v6 COW 6, v8 COW 6 and v9 COW 36, including clustering
  and genuine replacecommit declarations. It checks exact archive hashes and
  original ZIP names directly, not output from this parser.
- Root Cargo.lock remains byte-identical. No dependency, feature, plugin
  registration, wire payload, frontend or native capability changes.

Independent review found an initial allocation-before-refusal gap: narrowed
instant width and remaining parse work were checked after reserving output.
The corrected validation/replay order and actual requested-Layout observers
prove zero output allocations for these and malformed later-name prefixes,
one quoted Vec/no reallocations on success, and drained prefixes on every
reached interruption checkpoint. Final independent review confirmed the fix,
official Java naming/extension/comparator/mtime semantics, all fixture binds
and zero remaining actionable issues. Source hashes match the reviewed module.

The prior full workspace/Worker matrix and properties-only native acceptance
remain attached to `c64fb874` in their [own record](hudi-properties-native-verification-20261026.md).
They are not relabelled as acceptance of this unused module. H2 still requires
bounded real directory/member capture, actual timeline payload/transition and
replace/rollback/restore/clean/archive closure, frozen completed-instant and
file-slice semantics. H3/H4 COW/MOR Preview/Query and H5/H6 remain active goal
work. Names alone grant none of those authorities.
