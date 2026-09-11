# ADR-0122: Create the main Window once and deny Editor Windows a Workbench

- **Status:** Implemented 2026-09-10; rustfmt, shell-crate all-target Clippy with
  warnings denied, the locked workspace tests and the main-thread WebKit
  regression pass on 2026-09-10
- **Amends:** ADR-0119's native shell lifecycle and Editor Window bookkeeping
- **Preserves:** one Root, native Workbench, Session registry and Open budget per
  Workspace owner, the popup admission rule, the child's owner-held action
  closures, and the existing close and admission ordering

ADR-0119 moved creation of the `main` Window from configuration into
`build_workbench_window`, because only a builder can attach the popup
handshake. `tauri.conf.json` therefore declares `main` with `"create": false`.
The matching creation call lived in a `#[cfg(target_os = "macos")]` setup hook,
which also installs the application Connection registry, so a build for any
other platform started with no Window at all. Setup is now a single hook that
every platform runs. It creates `main` unconditionally and keeps the registry
install as a macOS-only statement inside the closure. `Builder::setup` replaces
an earlier hook rather than adding one, so exactly one may exist; a statement
removed by `#[cfg]` is removed before capture analysis, so the credential-store
handle that hook clones does not have to exist off macOS. This removes one
platform assumption from the lifecycle; it does not make the shell portable.
Several registered commands still name the macOS-only Connection registry
module without a gate, so the crate does not yet build for another platform for
reasons that predate and outlive this decision.

An Editor Window owns no native Workbench, Root, Session or Open budget. It
reads projections and calls action closures held by its opener, so no Session
command is expected to arrive from a child. Nothing enforced that. The
`CallerWorkbench` command extractor resolves the invoking Window's label
through a get-or-create directory lookup, so the first component to invoke one
of those commands from a child would have silently created a second, empty
Workbench under the child's label — a Workspace owner with no Root that no
close path would recognise. The fixed `prisena-editor-` label namespace, which
already selects the child's separate capability, is now a single shared
constant behind a pure predicate. The extractor refuses a label in that
namespace with an explicit error instead of creating anything. This is a
consistency rule inside one trusted same-origin relationship, not a new
isolation boundary; the Window-scoped Root and Open commands still resolve the
invoking label directly and remain unreached from a child by construction.

The Editor Window registry maps a child label to its owner label, and both
directions are exercised when a Window is destroyed. `close_window` opened with
a removal keyed by the closing Window's own label, which reads as owner
cleanup but is in fact how a closed child forgets itself. That removal becomes
a named `forget_editor_window` with the keying written down, called from the
destruction handler beside `close_editor_windows`, which handles the owner
side. Behaviour is unchanged: closing a Workspace owner still closes its
children, and each child still forgets itself when it is destroyed. Every other
lookup on the close path already reads or removes rather than creating, so
closing a Window that never owned a Workbench leaves the directory unchanged.

No command, capability, window, event, URL, transport or persisted state is
added or removed by this decision. It does not extend the native shell's
authority or make any distribution claim.

## Verification

Unit tests cover the label predicate against the minted namespace and against
Workspace owner labels that merely mention it, and assert that closing an
Editor Window label neither grows the Workbench directory nor disturbs the
owner's Workbench or a sibling child's entry.

`cargo fmt --all -- --check` and `cargo clippy -p prisena --all-targets
--locked -- -D warnings` pass with no output. `cargo test -p prisena --lib
--locked` passes 40 tests with 1 intentionally ignored, and `cargo test -p
prisena --test editor_window_configuration --locked` still prints its PASS
line for controller isolation and preserved opener state. `git diff --check`
reports nothing. `cargo test --workspace --locked` passes 796 tests with 8
intentionally ignored: ADR-0120's 793 plus the three added here.

The non-macOS shape of the setup hook is reasoned from `#[cfg]` statement
stripping and was checked with a temporary standalone `rustc` program of the
same shape, with its gate inverted so the host build took the branch where the
gated binding is absent. That program is not part of the source and this is not
a build of this crate for another platform: the pinned 1.94.0 toolchain has
only `aarch64-apple-darwin` standard library installed, so
`cargo check -p prisena --locked --target x86_64-unknown-linux-gnu` could not
run, and no toolchain was installed to make it run. macOS remains the only
platform with an executed build here.

No native bundle was rebuilt for this change and no Editor Window was opened by
hand, so the ADR-0119 and ADR-0120 native smoke evidence is unchanged rather
than re-established.

### 2026-09-10 follow-up

The decision above was implemented at one choke point and left forty-seven
others. `CallerWorkbench::from_command` refused the Editor Window namespace,
but only twenty-one commands used that extractor. Every other command reached
the same get-or-create directory lookup by a different route: forty-one in the
command facade and two generator commands called
`NativeWindowDirectory::workbench_for(&owner_window)` directly, while
`pick_local_workspace_root`, `open_mounted_root`, `close_workspace_path` and
`remove_workspace_root` handed a raw Window label to a directory method that
resolved it the same way. Any of them invoked from a child would still have
materialised the phantom Workspace owner this ADR exists to prevent. The
refusal was a property of one extractor rather than of the shell.

Those forty-seven commands now take `CallerWorkbench`, so all sixty-eight
Workbench-deriving commands of the eighty-eight registered share one refusing
entry point, and `workbench_for` is deleted: the directory offers no
Window-shaped lookup at all. The extractor also carries the label it checked,
which lets the four Root commands drop the `WebviewWindow` they only used to
name themselves, and lets `open_local_root`/`open_mounted_root` take the
already-resolved caller Workbench instead of resolving it again. Commands that
still take the Window — the pickers, the emitting close paths — keep it for the
Window itself, never for a Workbench.

`workbench_for_label` remains and is now documented as Workspace-owner-only,
with a `debug_assert!` refusing an Editor Window label. Its five production
callers are the extractor's already-checked caller label, three freshly minted
`prisena-window-*` labels, and the Mounted Root invalidation sweep, which can
only see labels that bound a Root and so are Workspace owners. A sixth caller is
the test-only constructor that stands in for the extractor. Nothing changes for
the Windows the shell mints itself.

Verification adds a mock-runtime test that builds a WebView labelled
`prisena-editor-1` and invokes three commands that previously created a
Workbench on sight. Each is refused with the extractor's exact message, the
Workbench directory stays at one entry, and the same commands still answer for
the Workspace owner.

#### The shell crate compiles off macOS

ADR-0122 recorded that registered commands still named the macOS-only
Connection registry without a gate. They do not any more. A
`#[cfg(not(target_os = "macos"))]` counterpart module is mounted at the same
`connection_runtime` path and mirrors only the surface the rest of the shell
uses: an empty `ApplicationRegistryState`, the two registry-changed emitters,
the registry install, the test constructor, and the same eleven command names.
The four settings and Mounted Root commands that live in the command facade get
counterparts beside them. Every one answers `Connections and remote Roots are
not available on this platform`. `generate_handler!` is byte-identical on both
platforms, so the frontend's command surface does not depend on the target.

Local flows keep working on the counterpart, because the registry is only
consulted where a remote intent already exists: `reacquire_session_access` is
reached only for a Session that has one, `reconcile_credential_cleanup` reports
that nothing changed, and `query_engine_settings` yields `None`, which is the
same "fall back to the registered defaults" answer the real registry gives when
no settings owner is ready. With the registry managed on every platform, the
Window-destroyed close path needs no platform gate of its own.

Two further platform assumptions turned up while doing this and are fixed the
same way. Tauri offers `title_bar_style`, `hidden_title` and
`traffic_light_position` only on macOS, so ADR-0055's overlay title bar and
ADR-0120's system title bar for the child are now applied through a gated
rebinding of the same builder; every other property of both Windows is shared.
`getrandom` and `rustix`, both reached only from macOS-gated code, move under
the macOS dependency table. `Cargo.lock` is unchanged by that move.

##### What was and was not executed

`cargo check -p prisena --locked --target x86_64-pc-windows-msvc` was attempted
after `rustup target add x86_64-pc-windows-msvc` (rustup-managed and reversible;
no system package or other toolchain was installed). It never reaches this
crate. It fails in the third-party `zstd-sys` build script, where `cc` is
invoked with `--target=x86_64-pc-windows-msvc` on a macOS host that has no
Windows CRT headers:

```
zstd/lib/legacy/../common/mem.h -> .../include/mm_malloc.h:13:10:
fatal error: 'stdlib.h' file not found
error occurred in cc-rs: command did not execute successfully
```

A Linux target was not attempted: it needs pkg-config libraries this host does
not have, and it would meet the same missing C runtime in the same build script
first. No cross toolchain, SDK or system package was installed to make either
work, so **no build of this crate for another platform has been executed**, and
macOS remains the only platform with an executed build. The added rustup target
is the only change outside the repository and can be removed with
`rustup target remove x86_64-pc-windows-msvc`.

What was executed is a configuration probe on the host: every
`#[cfg(target_os = "macos")]` and `#[cfg(not(target_os = "macos"))]` attribute
in `src-tauri/src` was temporarily rewritten to a pair of arbitrary `cfg` names,
one of which was supplied through `RUSTFLAGS`, so the host build compiled
exactly the non-macOS item selection. In that configuration `cargo clippy -p
prisena --all-targets --locked -- -D warnings` passes with no output and `cargo
test -p prisena --lib --locked` passes its 26 platform-independent tests. The
sources were then restored and confirmed byte-identical by SHA-256 to their
pre-probe state. This proves the shell's own `#[cfg]` selection is consistent
and that every non-macOS item type-checks. It does **not** prove the third-party
APIs those items use exist on another target, because the probe still compiles
against the macOS build of Tauri; that part — `title_bar_style` and its
neighbours, `WebviewWindow::ns_window`, the dialog parenting — was reviewed by
hand against Tauri 2.11.5's own `#[cfg]` attributes. Three dead-code
annotations, all `#[cfg_attr(not(target_os = "macos"), allow(dead_code))]`, mark
the Mounted Root machinery that is compiled but unreachable without a registry.

This is hygiene, not portability: the crate is no longer wrong by construction
off macOS, and nothing here is a distribution or platform-support claim.

#### A picker is presented on the Editor Window that asked

An Editor Window's Command Center invokes the action closures its Workspace
owner holds, so `pick_parquet` and its seven siblings always arrive from the
owner. The AppKit sheet therefore opened on the main Window while the reader was
looking at the child. Tab placement was already correct; only presentation was
wrong.

The eight picker commands take a trailing optional `presentingWindow`. One pure
helper decides what to do with it: the requested label is used only when the
Editor Window registry maps it to exactly the calling Window, through a new
read-only `NativeWindowDirectory::editor_window_owner` accessor. A stale label,
another Workspace owner's child, a Workspace owner label, or a child whose
native Window has already closed all fall back to the owner. A wrong label is a
presentation mistake, never a refused Open.

The resolved Window becomes the dialog's `set_parent` and, necessarily, the
Window whose attached sheet the Open cancellation path ends — that path exists
to dismiss the sheet, so it has to name the Window the sheet is on. That
parameter of `pick_open_path` is renamed accordingly; when nothing is requested
it is the owner, exactly as before. `pick_local_workspace_root` stays
owner-only. Nothing about ownership travels with the sheet: the Workbench, the
Open budget, the Open Attempt registry and the resulting Session all remain the
caller's, and the frontend fixes the target Pane before the picker opens.

No command, capability, event, window, URL, transport or persisted state is
added. This is a presentation choice inside ADR-0119's trusted owner/child
relationship, made from a registry the shell itself maintains rather than from a
renderer claim — and it is not an isolation boundary. The Editor Window
capability holds no `dialog:allow-open`, so a child could not open a picker
itself in any case.

#### Verification

`cargo fmt --all -- --check` and `cargo clippy -p prisena --all-targets
--locked -- -D warnings` pass with no output. `cargo test -p prisena --lib
--locked` passes 43 tests with 1 intentionally ignored — the 40 above plus one
Editor Window IPC refusal and two for the picker presentation rule. `cargo test
-p prisena --test editor_window_configuration --locked` still prints its PASS
line. `git diff --check` reports nothing. `cargo test --workspace --locked`
passes 799 tests with 8 intentionally ignored: the 796 above plus those three.

No native bundle was rebuilt and no picker was opened by hand, so the sheet is
not shown on a real Editor Window here; the ADR-0119 and ADR-0120 native smoke
evidence is unchanged rather than re-established.
