import { measureUiAction } from "../../performance/uiActionPerformance";
import { isMessageKey, useI18n, type MessageKey } from "../../i18n";
import type { FormatId } from "../../formats/frontend";
import {
  formatHintKey,
  formatLabelKey,
  openableFormatManifests,
} from "../../formats/frontend/targetPresentation";
import { Spinner } from "../primitives/Spinner";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { formatIcon } from "../primitives/targetKindIcon";

/**
 * The empty-Editor welcome Module, composed as the Code-OSS 1.132 Getting
 * Started page (ADR-0094): a product header, a "Start" column of link rows,
 * one keybinding row, a "Supported targets" column, and a centred footnote.
 *
 * Its interface exposes only the supported product commands. Command order,
 * busy admission, and accessible labels stay behind this seam instead of being
 * rebuilt by the Workspace caller.
 */
export function WorkspaceWelcome({
  busy,
  onOpenFormat,
  onOpenWorkspaceRoot,
  onOpenConnection,
}: {
  busy: boolean;
  onOpenFormat(formatId: FormatId): void;
  onOpenWorkspaceRoot(): void;
  onOpenConnection(): void;
}) {
  const { t } = useI18n();

  /**
   * Every locally supported target, in the order the Open commands offer them:
   * one row per format a selected plugin presents, read from its manifest. A
   * row is one link plus the hint that says what will be bound, so the page
   * never claims a format the kernel cannot open.
   */
  const openable = openableFormatManifests();
  const targets: readonly TargetRow[] = openable.flatMap((manifest) => {
    const label = formatLabelKey(manifest.formatId);
    const hint = formatHintKey(manifest.formatId);
    return label === null || hint === null ? [] : [{
      formatId: manifest.formatId,
      icon: formatIcon(manifest.formatId),
      label,
      hint,
    }];
  });
  const primary = openable.flatMap((manifest) => {
    const start = manifest.open.start;
    return start !== null && isMessageKey(start.label) && isMessageKey(start.help)
      ? [{ formatId: manifest.formatId, icon: formatIcon(manifest.formatId), label: start.label, help: start.help }]
      : [];
  })[0] ?? null;

  return (
    <div className="workspace-empty-column workspace-welcome">
      <div className="workspace-welcome__container">
        <header className="workspace-welcome__header">
          <h1>{t("app.title")}</h1>
          <p className="workspace-welcome__subtitle">
            {t("workspace.welcomeTitle")}
          </p>
          <p className="workspace-welcome__description">
            {t("workspace.welcomeMessage")}
          </p>
        </header>

        <section
          className="workspace-welcome__column workspace-welcome__column--left"
          aria-label={t("workspace.welcomeStart")}
        >
          <h2 className="workspace-welcome__category-title">
            {t("workspace.welcomeStart")}
          </h2>
          <ul className="workspace-welcome__list" aria-busy={busy}>
            {primary && <li>
              <WelcomeLink
                busy={busy}
                icon={primary.icon}
                pending={busy}
                label={t(primary.label)}
                help={t(primary.help)}
                onOpen={() => onOpenFormat(primary.formatId)}
              />
            </li>}
            <li>
              <WelcomeLink
                busy={busy}
                icon="folderOpen"
                label={t("workspace.openFolder")}
                help={t("workspace.openFolderHelp")}
                onOpen={onOpenWorkspaceRoot}
              />
            </li>
            <li>
              <WelcomeLink
                busy={busy}
                icon="connections"
                label={t("workspace.openFromConnection")}
                help={t("storageBrowser.copy.openConnectionHelp")}
                // The Connection Quick Pick is another overlay; opening it from
                // inside this click hands it a focus target that is about to
                // move. Deferring one turn lets this activation settle first.
                onOpen={() => window.setTimeout(onOpenConnection, 0)}
              />
            </li>
          </ul>
          <dl className="workspace-welcome__shortcuts">
            <dt>{t("workspace.welcomeQuickAccess")}</dt>
            <dd>
              <kbd>⌘</kbd>
              <kbd>P</kbd>
            </dd>
          </dl>
        </section>

        <section
          className="workspace-welcome__column workspace-welcome__column--right"
          aria-label={t("workspace.welcomeTargets")}
        >
          <h2 className="workspace-welcome__category-title">
            {t("workspace.welcomeTargets")}
          </h2>
          <ul className="workspace-welcome__list" aria-busy={busy}>
            {targets.map((target) => (
              <li key={target.formatId}>
                <WelcomeLink
                  busy={busy}
                  icon={target.icon}
                  label={t(target.label)}
                  help={t(target.hint)}
                  onOpen={() => onOpenFormat(target.formatId)}
                />
                <span className="workspace-welcome__path">{t(target.hint)}</span>
              </li>
            ))}
          </ul>
        </section>

        <p className="workspace-welcome__footnote">
          {t("workspace.welcomeFootnote")}
        </p>
      </div>
    </div>
  );
}

interface TargetRow {
  formatId: FormatId;
  icon: WorkbenchIconName;
  label: MessageKey;
  hint: MessageKey;
}

/**
 * One Getting Started link row: a codicon, a label, and the help sentence as
 * its tooltip. `pending` is reserved for the one row that owns the current
 * Open Attempt, so a busy page still says which command it is waiting on
 * instead of spinning everywhere at once.
 */
function WelcomeLink({
  busy,
  icon,
  label,
  help,
  pending = false,
  onOpen,
}: {
  busy: boolean;
  icon: WorkbenchIconName;
  label: string;
  help: string;
  pending?: boolean;
  onOpen(): void;
}) {
  return (
    <button
      type="button"
      className="workspace-welcome__link"
      title={help}
      disabled={busy}
      onClick={(event) => measureUiAction("open",event.nativeEvent,onOpen)}
    >
      {pending ? <Spinner /> : <WorkbenchIcon name={icon} />}
      <span>{label}</span>
    </button>
  );
}
