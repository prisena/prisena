import { useI18n } from "../../i18n";
import { WorkbenchIcon, type WorkbenchIconName } from "./WorkbenchIcon";
import { cx } from "../../shared/classNames";

/**
 * The controls an account card carries that are not `DataActionButton`.
 *
 * `DataActionButton` owns the three operations that read a source — Preview,
 * Introspect, Run. Everything else had been an untyped `.ghost-button` with a
 * caller-written label, eleven of them across four formats, which is how the
 * same control came to look like a retry in one card and a navigation in the
 * next. The kind is what a reader is actually being offered, and it decides
 * the icon, the weight, and whether the control may spend accent.
 *
 * That last one is the reason this is a type rather than a class. Accent is
 * reserved for focus, selection, the primary action, and drag feedback, and
 * `.ghost-button` spent it at rest on all eleven. Only `retry` is ever the
 * primary action: it appears on a card whose reading failed, where re-asking
 * is the one thing the reader came to do. A way back, a way to load more
 * retained evidence, and a way to open a subject elsewhere are all ordinary
 * controls, and they read as ordinary ones.
 */
export type AccountActionKind =
  /** Re-ask for a read that failed. The primary action on a failed card. */
  | "retry"
  /** Return to the subject this page is a child of. */
  | "back"
  /** Load further retained evidence into this page. */
  | "reveal"
  /** Open this subject as its own Tab. */
  | "openTab";

const PRESENTATION: Record<AccountActionKind, {
  icon: WorkbenchIconName;
  /** Only the primary action on a failed reading may spend accent. */
  primary: boolean;
}> = {
  retry: { icon: "refresh", primary: true },
  back: { icon: "chevron", primary: false },
  reveal: { icon: "evidence", primary: false },
  openTab: { icon: "duplicate", primary: false },
};

export function AccountAction({
  kind,
  label,
  title,
  disabled = false,
  pressed,
  onInvoke,
}: {
  kind: AccountActionKind;
  /** The visible text and the accessible name. Subjects differ; kinds do not. */
  label: string;
  title?: string;
  disabled?: boolean;
  /** For a control that toggles what the page is showing. */
  pressed?: boolean;
  onInvoke(): void;
}) {
  const { t } = useI18n();
  const presentation = PRESENTATION[kind];
  return (
    <button
      type="button"
      className={cx(
        "account-action",
        `is-${kind}`,
        presentation.primary && "is-primary",
      )}
      data-account-action={kind}
      aria-label={label}
      aria-pressed={pressed}
      title={title ?? label}
      disabled={disabled}
      onClick={onInvoke}
    >
      <span className="account-action__icon" aria-hidden="true">
        <WorkbenchIcon name={presentation.icon} />
      </span>
      <span className="account-action__label">{label}</span>
      {/* A control that has lost its label to a narrow card still has to say
        * what it is, and its kind is the honest short form. */}
      <span className="visually-hidden">{t(KIND_KEY[kind])}</span>
    </button>
  );
}

const KIND_KEY = {
  retry: "accountAction.retry",
  back: "accountAction.back",
  reveal: "accountAction.reveal",
  openTab: "accountAction.openTab",
} as const;
