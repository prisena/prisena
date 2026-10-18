import { useI18n } from "../../../i18n";
import { RUN_VIEW_SEARCH_ATTRIBUTE } from "../../workbench/queryCommandInput";
import { SearchGlyph } from "../../primitives/Glyphs";
import { WorkbenchIcon } from "../../primitives/WorkbenchIcon";

const SEARCH_MARKER = { [RUN_VIEW_SEARCH_ATTRIBUTE]: "" };

/**
 * One Profile view's own search (#655 Q4). It is the view's search for the
 * Run page's ⌘F and `/` (#658 Q4), so it carries the Run-view search marker;
 * Escape empties it.
 */
export function ProfileSearchField({ value, onChange, placeholder, ariaLabel, controls }: {
  value: string;
  onChange(value: string): void;
  placeholder: string;
  ariaLabel: string;
  /** The list the search narrows. */
  controls: string;
}) {
  const { t } = useI18n();
  return (
    <div className="profile-search" role="search">
      <SearchGlyph />
      <input
        type="search"
        {...SEARCH_MARKER}
        value={value}
        placeholder={placeholder}
        aria-label={ariaLabel}
        aria-controls={controls}
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && value !== "") {
            event.preventDefault();
            onChange("");
          }
        }}
      />
      {value !== "" && (
        <button type="button" className="profile-icon-button" aria-label={t("profile.searchClear")} title={t("profile.searchClear")}
          onClick={() => onChange("")}>
          <WorkbenchIcon name="close" />
        </button>
      )}
    </div>
  );
}
