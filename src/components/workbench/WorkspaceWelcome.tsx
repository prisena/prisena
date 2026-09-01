import { useI18n } from "../../i18n";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuLabel,
} from "../overlays/DropdownMenu";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";
import { MenuChevronGlyph } from "../primitives/Glyphs";

/**
 * The empty-Editor welcome Module.
 *
 * Its interface exposes only the supported product commands. Command grouping,
 * local-target menu semantics, busy admission, and accessible labels stay
 * behind this seam instead of being rebuilt by the Workspace caller.
 */
export function WorkspaceWelcome({
  busy,
  onOpenFile,
  onOpenOrc,
  onOpenAvro,
  onOpenCsv,
  onOpenPaimonTable,
  onOpenIcebergTable,
  onOpenDeltaTable,
  onOpenHudiTable,
  onOpenWorkspaceRoot,
  onOpenConnection,
}: {
  busy: boolean;
  onOpenFile(): void;
  onOpenOrc(): void;
  onOpenAvro(): void;
  onOpenCsv(): void;
  onOpenPaimonTable(): void;
  onOpenIcebergTable(): void;
  onOpenDeltaTable(): void;
  onOpenHudiTable():void;
  onOpenWorkspaceRoot(): void;
  onOpenConnection(): void;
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
            onOpenOrc={onOpenOrc}
            onOpenAvro={onOpenAvro}
            onOpenCsv={onOpenCsv}
            onOpenPaimonTable={onOpenPaimonTable}
            onOpenIcebergTable={onOpenIcebergTable}
            onOpenDeltaTable={onOpenDeltaTable}
            onOpenHudiTable={onOpenHudiTable}
          />

          <OpenWorkspaceMenu
            busy={busy}
            onOpenFolder={onOpenWorkspaceRoot}
            onOpenConnection={onOpenConnection}
          />
        </div>
      </section>

      <p className="workspace-welcome__footnote">
        {t("workspace.welcomeFootnote")}
      </p>
    </div>
  );
}

/**
 * One Workspace command with two concrete adapters. The primary segment keeps
 * the native folder picker one click away; the trailing menu opens the same
 * Connection Quick Pick used by Explorer instead of introducing a second
 * Connection-management surface.
 */
function OpenWorkspaceMenu({
  busy,
  onOpenFolder,
  onOpenConnection,
}: {
  busy: boolean;
  onOpenFolder(): void;
  onOpenConnection(): void;
}) {
  const { t } = useI18n();
  return (
    <div
      className={cx(
        "open-source-menu",
        "workspace-welcome-command",
        "workspace-welcome-command--workspace",
        busy && "is-disabled",
      )}
      role="group"
      aria-label={t("workspace.welcomeFolderTitle")}
      aria-busy={busy}
    >
      <button
        type="button"
        className="workspace-welcome-command__primary"
        disabled={busy}
        onClick={onOpenFolder}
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
      </button>
      <DropdownMenu
        label={t("app.openWorkspaceMenu")}
        contentClassName="open-source-popover"
        trigger={(
          <button
            type="button"
            className="workspace-welcome-command__menu"
            aria-label={t("app.openWorkspaceMenu")}
            disabled={busy}
          >
            <MenuChevronGlyph className="menu-chevron" />
          </button>
        )}
      >
        <DropdownMenuLabel className="open-source-popover__heading">
          <strong>{t("workspace.welcomeFolderTitle")}</strong>
          <span>{t("workspace.openWorkspaceHint")}</span>
        </DropdownMenuLabel>
        <DropdownMenuItem disabled={busy} onSelect={onOpenFolder}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="folderOpen" />
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("workspace.localFolder")}</strong>
            <small>{t("workspace.localFolderHelp")}</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem
          disabled={busy}
          onSelect={() => window.setTimeout(onOpenConnection, 0)}
        >
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="connections" />
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("explorer.openFromConnection")}</strong>
            <small>{t("explorer.openFromConnectionHelp")}</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
      </DropdownMenu>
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
  onOpenOrc,
  onOpenAvro,
  onOpenCsv,
  onOpenPaimonTable,
  onOpenIcebergTable,
  onOpenDeltaTable,
  onOpenHudiTable,
}: {
  busy: boolean;
  onOpen(): void;
  onOpenOrc(): void;
  onOpenAvro(): void;
  onOpenCsv(): void;
  onOpenPaimonTable(): void;
  onOpenIcebergTable(): void;
  onOpenDeltaTable(): void;
  onOpenHudiTable():void;
}) {
  const { t } = useI18n();
  return (
    <div
      className={cx(
        "open-source-menu",
        "workspace-welcome-command",
        "workspace-welcome-command--target",
        busy && "is-disabled",
      )}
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
            <MenuChevronGlyph className="menu-chevron" />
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
        <DropdownMenuItem disabled={busy} onSelect={onOpenOrc}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="dataFile" />
          </span>
          <span className="open-source-popover__copy">
            <strong>Apache ORC file</strong>
            <small>.orc</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={busy} onSelect={onOpenAvro}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="dataFile" />
          </span>
          <span className="open-source-popover__copy">
            <strong>Apache Avro OCF</strong>
            <small>.avro</small>
          </span>
          <span className="open-source-popover__state is-available">{t("app.availableNow")}</span>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={busy} onSelect={onOpenCsv}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="dataFile" />
          </span>
          <span className="open-source-popover__copy"><strong>CSV standard v1</strong><small>.csv</small></span>
          <span className="open-source-popover__state is-available">{t("app.availableNow")}</span>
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
        <DropdownMenuItem disabled={busy} onSelect={onOpenIcebergTable}>
          <span className="open-source-popover__format-icon" aria-hidden="true">
            <WorkbenchIcon name="iceberg" />
          </span>
          <span className="open-source-popover__copy">
            <strong>{t("app.icebergTable")}</strong>
            <small>{t("app.icebergMetadata")}</small>
          </span>
          <span className="open-source-popover__state is-available">
            {t("app.availableNow")}
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={busy} onSelect={onOpenDeltaTable}>
          <span className="open-source-popover__format-icon" aria-hidden="true"><WorkbenchIcon name="delta" /></span>
          <span className="open-source-popover__copy"><strong>{t("app.deltaTable")}</strong><small>{t("app.deltaDirectory")}</small></span>
          <span className="open-source-popover__state is-available">{t("app.availableNow")}</span>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={busy} onSelect={onOpenHudiTable}><span className="open-source-popover__format-icon" aria-hidden="true"><WorkbenchIcon name="hudi"/></span><span className="open-source-popover__copy"><strong>{t("app.hudiTable")}</strong><small>{t("app.hudiDirectory")}</small></span><span className="open-source-popover__state is-available">{t("app.availableNow")}</span></DropdownMenuItem>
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
