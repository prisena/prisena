# ADR-0046: Let the Bottom Panel use the viewport

> [!WARNING]
> **The side-docked Panel's 200–420px bounds superseded by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).** Every
> Region now has Code-OSS's minimum and no fixed ceiling, and every sash takes
> its range from the current viewport, as this record's bottom Panel already
> did. The 35px restore strip and the explicit Maximize stand. The original
> body is preserved.

- **Status:** Accepted and implemented in the working tree on 2026-08-12; 457
  frontend tests across 47 files with 2,641 `expect()` calls, the production
  frontend build, and a focused 1280×720 Browser Mock interaction check pass;
  complete required-size light/dark four-Panel-Alignment and native WKWebView
  acceptance pending
- **Date:** 2026-08-12
- **Decision owners:** Repository owner and prototype maintainers
- **Refines:** ADR-0034's requested/effective Tool-region size contract and
  ADR-0037's movable Panel geometry
- **Preserves:** ADR-0034's presentation-only Tool Dock boundary, responsive
  projection, labelled bounded separator, reset, and no-persistence decisions;
  ADR-0037's side-docked bounds and remembered cross-axis size

## Context

The Bottom Panel contains dense Preview, Physical entries, and Run Result
tables. Its previously implemented fixed 410px state ceiling left usable
vertical space inaccessible in a taller Workbench and made pointer and keyboard
resize stop for a reason unrelated to the current viewport.

The default Bottom Panel Alignment is Justify. Pinned Code-OSS 1.132 permits a
top- or bottom-positioned Panel to maximize only with Center alignment because
its Workbench grid cannot maximize the other horizontal spans. Carrying that
gate into Prisena disabled Maximize in the reset layout even though the user
wanted the active Tool to replace the Workbench content temporarily.

Prisena therefore favors the inspection workflow over exact Code-OSS maximize
behavior. This is a deliberate local deviation, not a claim that Code-OSS
supports four-Alignment bottom maximization.

## Decision

### Remember any finite Bottom Panel height request

A bottom-positioned Panel has no fixed state-level maximum height. The Tool
Dock may remember any finite requested height so enlarging the window can
restore more of the user's intent. `NaN`, positive or negative infinity, and a
request below the minimum remain invalid. A side-positioned Panel remains a
width and keeps its existing finite 200–420px bounds.

An unrestricted remembered request does not create an unrestricted rendered
track. Normal bottom resize projects one finite maximum from the current
Workbench viewport. With the accepted metrics, it subtracts 59px of App
Chrome, Status Bar, and Shell inset, the 6px resize sash, and a 35px Editor
restore strip. For viewport height `H`, the largest effective normal Panel is
therefore `H - 100px`. The Panel remains at least 120px when admitted;
the pure layout currently admits viewports at or above its 574×419 minimum and
returns a typed `viewport-too-small` outcome below that boundary. Bottom-specific
height suppression is not part of this decision.

Pointer drag, keyboard resize including Home and End, and ARIA separator values
must use that same finite viewport edge. They must never expose infinity or a
fixed application-wide pixel ceiling. The retained 35px Editor strip keeps the
Pane tab surface and a route back to normal layout reachable. Consuming that
strip requires the separate explicit Maximize action.

### Maximize every Bottom Panel Alignment across the Workbench content

Left, Center, Right, and Justify remain the four normal horizontal footprints.
An explicit Maximize ignores that normal footprint temporarily and lets the
Bottom Panel occupy the complete Workbench content surface below App Chrome and
above the Status Bar. With viewport height `H`, its effective maximized height
is `H - 59px`; the Shell's retained 2px bottom inset remains part of that
boundary. The Panel never grows outside the application window.

While a bottom-positioned Panel is maximized, Primary Sidebar, Secondary
Sidebar, and Editor are occluded rather than closed or responsively suppressed.
The Activity rail is likewise hidden within the replaced Shell surface, while
App Chrome and Status Bar remain visible. The pure projection must report the
occlusion so presentation code, commands, and accessibility state do not claim
that hidden Tool Views are effectively visible.

Occlusion does not rewrite peer-region requested visibility or sizes, Tool
placement, active Tool, Panel Alignment, Workspace state, or evidence. Restore
removes the occlusion, restores the prior normal Alignment and requested Panel
height, and reprojects that request against the viewport that exists at restore
time. Closing or changing dock orientation continues to leave maximized mode
through the existing explicit layout transitions.

## Consequences

The Bottom Panel can use the vertical space of each concrete window without a
magic 410px stop, while normal layout still retains an accessible recovery
surface. Remembered and effective sizes remain distinct: a large finite request
may survive a smaller viewport without rendering beyond it.

Maximize is now a stronger presentation mode than the pinned Code-OSS
top/bottom behavior. Its full-Shell occlusion and four-Alignment admission need
Prisena-owned pure, adapter, browser-geometry, accessibility, and restore tests.
Historical Code-OSS research must retain the upstream Center-only fact and name
this behavior as a local product decision.

The decision adds no persistence, native command, file access, evidence owner,
detached window, or arbitrary floating geometry. Browser Mock evidence does not
accept WKWebView pointer, focus, or macOS fullscreen behavior.

## Verification

The frontend gate passes 457 tests across 47 files with 2,641 `expect()` calls,
together with the production frontend build. At 1280×720 DPR 1, the Browser Mock interaction
check drags the Bottom Panel from 220px to 620px, leaves a 35px Editor restore
strip, and then maximizes the Panel to 661px inside the 663px Workbench content
row. Restore returns the Panel to 220px, and the application console reports
zero errors.

The complete 1440×920 and 1080×700 light/dark matrix across Left, Center,
Right, and Justify remains pending. Native WKWebView/macOS pointer, keyboard,
window-resize, fullscreen, occlusion, focus, and restore acceptance also
remains pending.

## Revisit conditions

Revisit the 35px restore strip if the Pane tab surface or Restore path is not
reliably operable in WKWebView, or if measured inspection work requires a
different normal-layout recovery boundary. Keep the effective maximum finite
and viewport-derived.

Revisit full-Shell occlusion if users need simultaneous Sidebar context while a
Tool is maximized. Any replacement must state whether it follows Code-OSS
Center-only behavior or introduces another explicit Prisena deviation.

## Rejected alternatives

- **Keep the 410px maximum.** Rejected because it ignores available viewport
  space and blocks dense table work for no product reason.
- **Render an infinite or off-window Panel.** Rejected because remembered intent
  is not geometry; pointer, keyboard, ARIA, and CSS tracks need one finite
  current-viewport boundary.
- **Let normal drag consume the whole Editor.** Rejected because it removes the
  sash-adjacent recovery surface and conflates ordinary resize with Maximize.
- **Keep Code-OSS's Center-only bottom maximize gate.** Rejected because Reset
  uses Justify and the user explicitly prioritizes a reachable full-Workbench
  Tool view over exact upstream grid behavior.
- **Rewrite requested region state during Maximize.** Rejected because
  maximization is temporary presentation occlusion, not a close, move, resize,
  or responsive-suppression intent.

## References

- [ADR-0034: Adopt a presentation-only Tool Dock Layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0037: Move the Panel and Editor Groups by drag](0037-move-the-panel-and-editor-groups-by-drag.md)
- [Code-OSS 1.132 Panel research](../research/code-oss-1.132-panel-tabs-and-tree-icons.md)
- [VS Code 1.132 upstream reuse manifest](../UPSTREAM_VSCODE.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
