# ADR-0176: Support a persisted high-refresh preference on macOS

Status: accepted, 2026-10-10.

Prisena supports **Prefer high refresh rate** in both development and release
builds. It is an application-wide Appearance setting persisted in the native
Application Settings Document and applied at the next application launch.
Every Workspace and Editor Window created during one process uses its frozen
startup choice. Its default is false: keep WebKit's system policy. Disabling
and relaunching restores that policy, not a hard-coded 60-Hz limit.

The owner explicitly requested release support after the debug-only native
experiment. WebKit currently exposes the needed feature through private
`WKPreferences` selectors. We accept that compatibility and distribution
trade-off for this opt-in macOS feature rather than continue requiring a
development launch variable. Only `PreferPageRenderingUpdatesNear60FPSEnabled`
is changed; no display preference, throttling rule, entitlement, Tauri
permission or Worker policy is broadened. Replace this adapter when a suitable
public API becomes available. This decision does not establish App Store,
signing or notarization acceptance.

The native adapter discovers the selectors and feature, reads back each
application, and attempts verified rollback on a failed change. A fresh,
unmodified `WKPreferences` supplies the system baseline, including for a new
Editor whose live preferences inherited an enabled owner's override. Missing
support or failure preserves the saved user intent and cannot prevent startup.
Per-WebView attempt fences reject work for a retired or replaced view.
Settings distinguishes the saved preference from its latest native policy
check. A saved choice different from the startup choice is `restartRequired`,
even for Windows created later in the same process. Returning the saved choice
to the startup value cancels that requirement. Observation sequences prevent
late same-revision results from regressing the displayed check. Neither an
applied policy nor measured rAF cadence promises delivered compositor frames
or a fixed refresh rate.

This adds the `nextLaunch` Effect Timing Class as a narrow exception to the
previous immediate-only Appearance domain. Native acceptance showed that live
feature readback succeeds while the old callback cadence persists: the minimal
page stayed at 60 rAF/s after enabling, and a Workbench with animation history
stayed near 240 after disabling. This matches the upstream scheduler and animation-rate cache behavior; the
installed WebKit binary was not instrumented internally. Cold startup with the saved choice reliably selected
the new cadence. We therefore freeze the choice before creating any page;
we do not reload the user's work, simulate visibility/display changes, or
insert animations to force a scheduler update. Other appearance settings
remain immediate. Revisit this boundary if WebKit provides a reliable live API.

The optional `appearance.highRefreshRate` key uses the existing local V5 and
portable V4 contracts. Absence, null and false mean the default; only true is
stored on commit. Old documents open without a migration write. Import, reset,
recovery and cross-window broadcast use the same settings authority; their
high-refresh changes take effect at the same next-launch boundary. The former `PRISENA_EXPERIMENTAL_HIGH_REFRESH` launch variable is retired.

Current contracts and acceptance live in [Application Settings](../APPLICATION_SETTINGS.md),
[Build](../BUILD.md#native-high-refresh) and [Local Acceptance](../LOCAL_ACCEPTANCE.md).
The relevant upstream sources are WebKit's
[private preferences header](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/API/Cocoa/WKPreferencesPrivate.h),
its [public-interface request](https://bugs.webkit.org/show_bug.cgi?id=294338),
and Apple's [public-API distribution requirement](https://developer.apple.com/app-store/review/guidelines/#software-requirements).

The implementation explanation is supported by upstream
[`RenderingUpdateScheduler`](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/page/RenderingUpdateScheduler.cpp),
[`ScriptedAnimationController`](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/dom/ScriptedAnimationController.cpp)
and [`FrameRateAligner`](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/animation/FrameRateAligner.cpp).
These current-main sources explain the observed behavior; they are not a claim
that the installed macOS WebKit is built from that exact revision.
