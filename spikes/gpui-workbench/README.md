# GPUI route spike

> Decision state: **open**. This spike exists to answer one question and then
> be disposed of. Archive condition: the route ADR from
> [Decide the technical route in an ADR](https://github.com/prisena/prisena/issues/87)
> records adopt / reject / park. On reject or park, delete `spikes/`; on
> adopt, the migration map decides what — if anything — survives.

**Owner question** (map
[Evaluate a GPUI-native technical route for the Workbench](https://github.com/prisena/prisena/issues/81)):
is a GPUI-native frontend a route worth taking for Prisena, given a real
`prisena-core` behind it?

**Decision trigger:** the route ADR. Nothing here is production code, and
nothing here is evidence about Prisena's behaviour — the panels are
placeholders that say so on their faces.

## What it must answer

1. **Core workbench shape** — dock regions, a real Explorer tree, a
   virtualized metadata table, tabs, light and dark, 1440 × 920 and
   1080 × 700.
2. **SQL editing and one real query** — `tree-sitter-sql` highlighting and a
   real read-only DataFusion query from `prisena-core`, across the tokio
   bridge.
3. **Build and dev-loop cost** — measured cold and warm builds, iteration
   feel, dependency weight. See `MEASUREMENTS.md`.

Accessibility depth is deliberately not a gate here (owner's charting
choice); it graduates into its own ticket only if the ADR trends toward
adoption.

## Running it

```bash
cd spikes/gpui-workbench
cargo run
```

The pinned toolchain (`rust-toolchain.toml`, channel 1.97.1) applies to this
directory only. The application at the repository root keeps its own Rust
1.91 pin, and `spikes/` is excluded from the root Cargo workspace, so the
zed/gpui dependency graph never enters the application's resolution.

## The card-geometry patch — prepared, not applied

The spike currently builds against **stock** gpui-component. Visual grammar
is deliberately a later step: the kernel wiring is what the route ADR needs
first.

The work is banked, not lost. gpui-component's theme covers colour and corner
radius, but the dock's geometry is fixed — `TabPanel` fills its region with no
radius or border, and `DockArea` composes regions flush with no gutter — so
ADR-0030's floating cards are unreachable through configuration.
[Issue #88](https://github.com/prisena/prisena/issues/88) chose patching over
forking the layout or rebuilding the dock, and
`patches/0001-dock-card-geometry.patch` is that patch, already written and
proven to build and run: a `DockGeometry` option (`gap`, `panel_radius`,
`panel_border`) beside the `PanelStyle` the dock already carries, read by
`TabPanel` the same way, defaulting to the existing flush layout so no
existing caller changes. 92 lines across three files, shaped so it could be
offered upstream.

To turn it on:

```bash
./setup-patched-dep.sh          # clones gpui-component at the locked rev, applies patches/
```

then restore the `[patch."https://github.com/longbridge/gpui-component"]`
section (with the sibling `gpui-component-assets` and `-macros` entries — a
`links` crate resolved twice otherwise fails) and construct the dock with
`.dock_geometry(DockGeometry::card(px(8.), px(8.)))`. The checkout is
gitignored and must live *beside* this workspace, not inside it: Cargo adopts
a nested path patch into the outer workspace and breaks its
`workspace.package` inheritance.

## Dependency pinning

`gpui-component` is pinned by `rev`. `gpui`, `gpui_platform`, and `gpui_tokio`
are declared with the **same rev-less git source** that `gpui-component`
itself uses: adding an explicit `rev` would make Cargo treat them as a second
source and the `gpui` types would stop unifying. This spike's committed
`Cargo.lock` is therefore the pin for the zed side — do not delete it, and
note that `gpui-component`'s own lock resolves an older zed commit than its
`main` HEAD, so "the rev you cloned" and "the rev that builds" are not the
same thing.
