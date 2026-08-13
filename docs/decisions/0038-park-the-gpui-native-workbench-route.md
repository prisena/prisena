# ADR-0038: Park the GPUI-native Workbench route

- **Status:** Accepted — route parked
- **Date:** 2026-08-10
- **Decision owners:** Repository owner and prototype maintainers
- **Preserves:** ADR-0001's Tauri, React, and Rust split; ADR-0031–0037's
  implemented Workbench direction

## Context

Map #81 evaluated whether GPUI should replace the current Tauri and React
Workbench. Its bounded native spike proved that GPUI can call the
frontend-independent `prisena-core` kernel directly, enumerate a real
Workspace Root, render virtualized Parquet metadata, edit tree-sitter SQL, and
execute a real read-only DataFusion query through a Tokio bridge. The reviewed
query completed in 287 ms and returned a bounded 200-row, 13-column preview in
one output batch. The shell was also reviewed at 1440 x 920 and 1080 x 700 in
light and dark appearances, including the locally patched ADR-0030 card
geometry.

The route is therefore technically credible, but the spike did not prove the
implemented product's File and Run Tab lifetimes, recursive Split Tree, movable
Tool Dock, Paimon routes, complete Plan presentations, editor fitness, or
accessibility. It also exposed meaningful adoption and maintenance costs:

- 1,027 resolved packages instead of the application workspace's 714;
- a 188.62 s clean-target build with warm source caches and a 9.0 GiB target;
- a 4.77 s median warm touch rebuild;
- a separate 687.9 MiB, 789 s Metal Toolchain installation;
- Rust 1.97.1 instead of the application's Rust 1.91 minimum;
- a local dock patch, sparse native accessibility semantics, no
  state-preserving hot reload, and upstream compatibility warnings.

Meanwhile, the React Workbench is the mature product reference. Replacing it
would mean reimplementing roughly 30.6K lines of TypeScript and TSX plus 10.5K
lines of tests around a reusable Rust kernel, not merely polishing the spike.
No measured WebView bottleneck or required macOS interaction currently
justifies that migration cost.

## Decision

Park the GPUI-native Workbench route. Continue developing and refining the
Tauri and React product while deepening its layers: keep inspection and query
behavior in the shell-independent Rust kernel, keep Workspace and presentation
state behind focused modules and small interfaces, and keep the Tauri command
facade thin. These boundaries preserve the option of another presentation
adapter without funding or maintaining two frontends now.

Dispose of `spikes/gpui-workbench` under prototype governance. Retain this ADR,
the integration-seam research, the map and child-issue records, and the earlier
scaffold commits as the durable evidence they captured. Create no migration map
and assume no obligation to upstream or maintain the spike's dependency patch.

This decision does **not** define a future migration scope and does **not**
claim that GPUI either passes or fails Prisena's accessibility requirements.
Those are separate investigations only if a future product trigger reopens the
route.

## Consequences

Prisena can concentrate on product fidelity, workflow completeness, module
boundaries, testing, and native acceptance on the existing stack. The
application keeps React's mature editor and accessibility primitives, browser
inspection tooling, and fast visual-development loop, while the Rust kernel
remains usable by a future shell or narrower consumer.

Parking rather than rejecting records that the native route is feasible. It
also prevents the feasibility spike from becoming an unowned parallel
implementation or pulling GPUI's larger, newer dependency graph into the
application workspace.

## Alternatives considered

### Adopt GPUI now

Not selected because no measured product constraint currently pays for the
Workbench rewrite, dependency and toolchain growth, loss of the existing visual
development loop, or unresolved accessibility work. Adoption would also need a
separate migration map; this route-evaluation map deliberately does not define
one.

### Reject GPUI permanently

Not selected because the spike proved a real native adapter can use the kernel,
metadata, editor, and query seams. A future product bottleneck or a more mature
GPUI stack may change the trade-off, so a permanent rejection would overstate
the evidence.

### Park but retain the runnable spike

Not selected because a retained second shell would become stale or invite
unscheduled product work. The decision and measured evidence are durable; the
implementation was explicitly throwaway.

## Revisit conditions

Reopen the route through a new decision map when a concrete product trigger is
observed:

- profiling shows that the WebView cannot meet an accepted large-table or Plan
  target after virtualization and incremental rendering;
- a required macOS interaction, security, or distribution capability cannot be
  delivered cleanly through Tauri;
- or another real consumer needs the stable Rust kernel through a native
  presentation adapter.

Before adoption, a new spike must also show that the then-current GPUI stack
can provide accessible virtual tables and trees, named and keyboard-operable
tabs and splitters, production editor and IME behavior, and the densest Plan
surface without requiring a long-lived GPUI fork. Ecosystem maturity by itself
is readiness evidence, not a reason to migrate without a product trigger.

## References

- [ADR-0001: Use Tauri with a Rust-native data implementation](0001-tauri-rust-react.md)
- [GPUI spike integration seams](../research/gpui-spike-integration-seams.md)
- [Map #81: Evaluate a GPUI-native technical route for the Workbench](https://github.com/prisena/prisena/issues/81)
- [Decision #87: Decide the technical route in an ADR](https://github.com/prisena/prisena/issues/87)
