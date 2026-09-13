# Actual full-application implementation-change control

The same Paimon `distinct` membership refactor was also compiled through the
real current application, not just the small comparison hosts. This checks the
size and location of the current invalidation cost before attributing a saving
to a future extraction.

Source: `6a5a9caf51fcd9f3e184251e7e5cbe923863d3d3` (rlib-only PR #261), based
on merged PR #257. The runtime/kernel sources match the static experiment's
`67b3035` base. Rust 1.94.0, dev.debug=1, Apple M2 Max / 12 CPUs / 96 GiB.
The same measurement harness ran direct Cargo with the native custom-protocol
feature and macOS 26.0 deployment context; no frontend hook was included.

| Scenario | Wall |
| --- | ---: |
| No source change, after conditioning | 0.68 s |
| Real Paimon implementation-only change | 9.25 s |

| Changed compiler unit | Duration |
| --- | ---: |
| prisena-paimon | 1.32 s |
| Actual prisena-core | 2.78 s |
| Actual Tauri library | 4.44 s |
| Final executable | 1.77 s |

Cargo marked the shared model and every other format leaf Fresh. Paimon, core,
the Tauri library and final executable rebuilt. Units overlap through pipelining
and include linking where applicable; these numbers cannot be summed as wall
time or called linker-only timings.

This is a narrower change than the historical Paimon branch transition, which
also changed the shared Quick Look model. The earlier core 9.1 s + shell 10.2 s
must not be treated as a fixed amount every implementation edit can recover.
For this edit the actual observed downstream compiler units are 2.78/4.44 s.
The [small injected experiment](MEASURED.md) proves that its corresponding
units can stay Fresh; it does not prove that the whole production kernel has
already been extracted or that all 7.22 unit-seconds become wall-time savings.

The first conditioning run took 154.30 s while restoring the normal dependency
feature graph after library-test validation. It is retained in the JSON but
is neither a fresh-target cold baseline nor an incremental comparison sample.
The measured warm/edit calls followed it without changing target, source path,
features or profile. The one temporary helper edit was restored in `finally`;
no production leaf change is included in this PR.

[full-application-control.json](full-application-control.json) preserves the
exact commands, source hashes, Cargo Fresh flags, compiler units and timing
HTML hashes. Its machine-local target is represented by the
`<provided-target-directory>` role used by the reproduction command rather than
by the recorder's absolute path. [The exact patch](full-application-control.patch) changes only
membership lookup; the Vec and first-seen order remain unchanged. The static
native runtime comparison checks the same patch's value/reference equivalence.
These are single samples; no full-application runtime or GUI acceptance is
claimed for the temporary mutation.

To repeat, prepare the ordinary native build inputs in an rlib-only checkout
with dev.debug=1 and a clean Paimon source file, then run:

```bash
python3 full-application-control.py /path/to/checkout /path/to/new-results /path/to/target
```

The driver reuses that checkout's merged timing harness, records conditioning,
warm and implementation-change calls, saves the exact patch and restores the
leaf in `finally`. Use a fresh report directory and an uncontended target; its
conditioning phase is deliberately separate from the incremental comparison.
