import { useI18n } from "../../i18n";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuLabel,
} from "../overlays/DropdownMenu";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/**
 * The empty-Editor welcome Module.
 *
 * Its interface exposes only the three product commands. Command grouping,
 * local-target menu semantics, busy admission, and accessible labels stay
 * behind this seam instead of being rebuilt by the Workspace caller.
 */
export function WorkspaceWelcome({
  busy,
  onOpenFile,
  onOpenPaimonTable,
  onOpenWorkspaceRoot,
}: {
  busy: boolean;
  onOpenFile(): void;
  onOpenPaimonTable(): void;
  onOpenWorkspaceRoot(): void;
}) {
  const { t } = useI18n();
  return (
    <div className="workspace-empty-column workspace-welcome">
      <div className="workspace-welcome__hero">
        <span className="workspace-welcome__mark" aria-hidden="true">
          <WorkbenchIcon name="parquet" />
        </span>
        <div>
          <span className="eyebrow">{t("workspace.welcomeKicker")}</span>
          <h1>{t("workspace.welcomeTitle")}</h1>
          <p>{t("workspace.welcomeMessage")}</p>
        </div>
      </div>

      <section
        className="workspace-welcome__start"
        aria-label={t("workspace.welcomeStart")}
      >
        <h2>{t("workspace.welcomeStart")}</h2>
        <div className="workspace-welcome__commands">
          <OpenSourceMenu
            busy={busy}
            onOpen={onOpenFile}
            onOpenPaimonTable={onOpenPaimonTable}
          />

          <button
            className={`workspace-welcome-command workspace-welcome-command--folder${busy ? " is-disabled" : ""}`}
            type="button"
            aria-busy={busy}
            disabled={busy}
            onClick={onOpenWorkspaceRoot}
          >
            <span className="workspace-welcome-command__icon" aria-hidden="true">
              <WorkbenchIcon name="folderOpen" />
            </span>
            <span className="workspace-welcome-command__copy">
              <strong>{t("workspace.welcomeFolderTitle")}</strong>
              <small>{t("workspace.welcomeFolderHelp")}</small>
            </span>
            <span className="workspace-welcome-command__action-label">
              {t("workspace.openFolder")}
            </span>
            <span className="workspace-welcome-command__trailing" aria-hidden="true">
              <WorkbenchIcon name="chevron" />
            </span>
          </button>
        </div>
      </section>

      <p className="workspace-welcome__footnote">
        {t("workspace.welcomeFootnote")}
      </p>
    </div>
  );
}

/**
 * Private local-target command implementation for the Welcome Module.
 *
 * The primary segment opens a Parquet file; the Radix-backed trailing segment
 * retains keyboard access to every supported local target kind.
 */
function OpenSourceMenu({
  busy,
  onOpen,
  onOpenPaimonTable,
}: {
  busy: boolean;
  onOpen(): void;
  onOpenPaimonTable(): void;
}) {
  const { t } = useI18n();
  return (
    <div
      className={`open-source-menu workspace-welcome-command workspace-welcome-command--target${busy ? " is-disabled" : ""}`}
      role="group"
      aria-label={t("workspace.welcomeTargetTitle")}
      aria-busy={busy}
    >
      <button
        type="button"
        className="workspace-welcome-command__primary"
        disabled={busy}
        onClick={onOpen}
      >
        <span className="workspace-welcome-command__icon" aria-hidden="true">
          {busy ? <Spinner /> : <WorkbenchIcon name="parquet" />}
        </span>
        <span className="workspace-welcome-command__copy">
          <strong>{t("workspace.welcomeTargetTitle")}</strong>
          <small>{t("workspace.welcomeTargetHelp")}</small>
        </span>
        <span className="workspace-welcome-command__action-label">
          {t("workspace.openFile")}
        </span>
      </button>
      <DropdownMenu
        label={t("app.openSourceMenu")}
        contentClassName="open-source-popover"
        trigger={(
          <button
            type="button"
            className="workspace-welcome-command__menu"
            aria-label={t("app.openSourceMenu")}
            disabled={busy}
          >
            <MenuChevronGlyph />
          </button>
        )}
      >
        <DropdownMenuLabel className="open-source-popover__heading">
          <strong>{t("app.openLocalFile")}</strong>
          <span>{t("app.openLocalFileHint")}</span>
        </DropdownMenuLabel>
        <DropdownMenuItem disabled={busy} onSelect={onOpen}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="parquet" />
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("app.parquetFile")}</strong>
            <small>{t("app.parquetExtensions")}</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={busy} onSelect={onOpenPaimonTable}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="paimon" />
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("app.paimonTable")}</strong>
            <small>{t("app.paimonDirectory")}</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem className="open-source-popover__future" disabled>
          <span
            className="open-source-popover__format-icon is-future"
            aria-hidden="true"
          >
            ＋
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("app.otherFormats")}</strong>
            <small>{t("app.futureAdapters")}</small>
          </span>
          <span className="open-source-popover__state">{t("app.planned")}</span>
        </DropdownMenuItem>
      </DropdownMenu>
    </div>
  );
}

function MenuChevronGlyph() {
  return (
    <svg className="menu-chevron" viewBox="0 0 16 16" aria-hidden="true">
      <path d="m4.5 6.5 3.5 3 3.5-3" />
    </svg>
  );
}
