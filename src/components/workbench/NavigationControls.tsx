import { useEffect, useRef } from "react";
import { useI18n } from "../../i18n";
import {
  decideNavigationInput,
  navigationKeyboardDirection,
  navigationPointerDirection,
  type NavigationDirection,
  type NavigationInputSource,
  type NavigationInputState,
} from "../../workbench/navigationInput";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

export interface NavigationControlsProps {
  backLabel: string | null;
  forwardLabel: string | null;
  onNavigate(direction: NavigationDirection, source: NavigationInputSource): void;
}

/** One instance in each Window's App Chrome; no listeners are installed per Pane. */
export function NavigationControls(props: NavigationControlsProps) {
  const { t } = useI18n();
  const current = useRef(props);
  current.current = props;
  useEffect(() => installNavigationControlsInput(
    document,
    () => ({
      backAvailable: current.current.backLabel !== null,
      forwardAvailable: current.current.forwardLabel !== null,
    }),
    (direction, source) => current.current.onNavigate(direction, source),
  ), []);

  const back = props.backLabel === null
    ? t("navigation.back")
    : t("navigation.backTo", { target: props.backLabel });
  const forward = props.forwardLabel === null
    ? t("navigation.forward")
    : t("navigation.forwardTo", { target: props.forwardLabel });
  return (
    <div className="workbench-navigation-controls" role="group" aria-label={t("navigation.history")}>
      <button
        type="button"
        disabled={props.backLabel === null}
        title={back}
        aria-label={back}
        aria-keyshortcuts="Control+-"
        onClick={(event) => props.onNavigate("back", event.detail === 0 ? "keyboard" : "pointer")}
      >
        <WorkbenchIcon name="arrowLeft" />
      </button>
      <button
        type="button"
        disabled={props.forwardLabel === null}
        title={forward}
        aria-label={forward}
        aria-keyshortcuts="Control+Shift+-"
        onClick={(event) => props.onNavigate("forward", event.detail === 0 ? "keyboard" : "pointer")}
      >
        <WorkbenchIcon name="arrowRight" />
      </button>
    </div>
  );
}

type AvailableTargets = Pick<NavigationInputState, "backAvailable" | "forwardAvailable">;

/**
 * The existing Radix Popover seam emits role=dialog, Dropdown/Context Menu
 * emits role=menu. Settings explicitly declares aria-modal=false and is not a
 * modal block. Closed/hidden surfaces and native File-menu shortcuts are not
 * treated as navigation input.
 */
function navigationOverlayOpen(owner: Document): boolean {
  return [...owner.querySelectorAll(
    '[role="dialog"]:not([aria-modal="false"]), [role="alertdialog"], [role="menu"], dialog[open]',
  )].some((surface) => (
    !surface.closest('[hidden], [aria-hidden="true"], [data-state="closed"]')
    && surface.getClientRects().length > 0
  ));
}

/** Window adapter kept explicit so event ownership and cleanup can be verified. */
export function installNavigationControlsInput(
  owner: Document,
  availableTargets: () => AvailableTargets,
  onNavigate: NavigationControlsProps["onNavigate"],
): () => void {
  const view = owner.defaultView;
  if (!view) return () => undefined;
  let composing = false;
  let sidePressBlocked = false;
  const state = (): NavigationInputState => ({
    ...availableTargets(),
    composing,
    overlayOpen: navigationOverlayOpen(owner),
  });
  const onKeyDown = (event: KeyboardEvent) => {
    if (navigationKeyboardDirection(event) === null) return;
    const decision = decideNavigationInput({ source: "keyboard", event }, state());
    if (decision.preventDefault) event.preventDefault();
    if (decision.navigate) onNavigate(decision.navigate, "keyboard");
  };
  // Radix may dismiss a popover during pointerdown, before mousedown reaches
  // this Window listener. Remember who owned the press before dismissal.
  const captureSidePress = (event: MouseEvent) => {
    if (navigationPointerDirection(event.button) === null) return;
    const blocked = composing || navigationOverlayOpen(owner);
    sidePressBlocked = event.type === "pointerdown" ? blocked : sidePressBlocked || blocked;
  };
  const onMouseButton = (event: MouseEvent) => {
    if (navigationPointerDirection(event.button) === null) return;
    if (event.type !== "mousedown" && event.type !== "mouseup" && event.type !== "auxclick") return;
    const decision = decideNavigationInput(
      { source: "pointer", event, phase: event.type },
      { ...state(), overlayOpen: sidePressBlocked || navigationOverlayOpen(owner) },
    );
    if (event.type === "mouseup") sidePressBlocked = false;
    if (decision.preventDefault) event.preventDefault();
    if (decision.navigate) onNavigate(decision.navigate, "pointer");
  };
  const beginComposition = () => { composing = true; };
  const endComposition = () => { composing = false; };
  const resetInput = () => { composing = false; sidePressBlocked = false; };

  // Bubble after focused editors and React handlers, which may prevent the
  // event. Do not exclude editable targets: SQL input supports these shortcuts.
  view.addEventListener("keydown", onKeyDown);
  view.addEventListener("pointerdown", captureSidePress, true);
  view.addEventListener("mousedown", captureSidePress, true);
  view.addEventListener("mousedown", onMouseButton, { passive: false });
  view.addEventListener("mouseup", onMouseButton, { passive: false });
  view.addEventListener("auxclick", onMouseButton, { passive: false });
  view.addEventListener("compositionstart", beginComposition, true);
  view.addEventListener("compositionend", endComposition, true);
  view.addEventListener("blur", resetInput);
  return () => {
    view.removeEventListener("keydown", onKeyDown);
    view.removeEventListener("pointerdown", captureSidePress, true);
    view.removeEventListener("mousedown", captureSidePress, true);
    view.removeEventListener("mousedown", onMouseButton);
    view.removeEventListener("mouseup", onMouseButton);
    view.removeEventListener("auxclick", onMouseButton);
    view.removeEventListener("compositionstart", beginComposition, true);
    view.removeEventListener("compositionend", endComposition, true);
    view.removeEventListener("blur", resetInput);
  };
}
