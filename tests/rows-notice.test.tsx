import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { RowsNotice } from "../src/components/workbench/RowsNotice";
import { transitionFileDataToolPresentation } from "../src/components/workbench/FileDataToolPresentation";

describe("RowsNotice", () => {
  for (const title of ["Logical table rows", "Physical File Rows"]) {
    test(`retains ${title} and a labelled restore affordance after dismissal`, () => {
      const props = {
        title,
        description: "The row semantics explanation.",
        dismissLabel: `Dismiss ${title} explanation`,
        restoreLabel: `Show ${title} explanation`,
        onToggle: () => {},
      };
      const expanded = renderToStaticMarkup(<RowsNotice {...props} />);
      const collapsed = renderToStaticMarkup(<RowsNotice {...props} dismissed />);
      expect(expanded).toContain('class="rows-notice" role="note"');
      expect(expanded).toContain(`>${title}</strong>`);
      expect(expanded).toContain(props.description);
      expect(expanded).toContain('aria-expanded="true"');
      expect(collapsed).toContain(`>${title}</strong>`);
      expect(collapsed).not.toContain(props.description);
      expect(collapsed).toContain(`aria-label="${props.restoreLabel}"`);
      expect(collapsed).toContain('aria-expanded="false"');
      expect(collapsed).toContain("codicon-chevron-right");
    });
  }

  test("keeps the explanation visible when its host cannot restore it", () => {
    const markup = renderToStaticMarkup(<RowsNotice title="Physical File Rows"
      description="Stored records before table-level merge." dismissed
      dismissLabel="Dismiss explanation" restoreLabel="Show explanation" />);
    expect(markup).toContain("Stored records before table-level merge.");
    expect(markup).not.toContain("<button");
  });

  test("retains independent logical and physical dismissal preferences", () => {
    const initial = {
      metadataVisible: true, metadataColumnsVisible: true, metadataWidth: 280,
      physicalRowsNoticeDismissed: false, logicalRowsNoticeDismissed: false,
    };
    const logicalDismissed = transitionFileDataToolPresentation(initial, {
      type: "logical-rows-notice.dismissed.set", dismissed: true,
    });
    expect(logicalDismissed.physicalRowsNoticeDismissed).toBe(false);
    const bothDismissed = transitionFileDataToolPresentation(logicalDismissed, {
      type: "physical-rows-notice.dismissed.set", dismissed: true,
    });
    const logicalRestored = transitionFileDataToolPresentation(bothDismissed, {
      type: "logical-rows-notice.dismissed.set", dismissed: false,
    });
    expect(logicalRestored.logicalRowsNoticeDismissed).toBe(false);
    expect(logicalRestored.physicalRowsNoticeDismissed).toBe(true);
  });
});
