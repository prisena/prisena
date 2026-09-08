import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { RowsNotice } from "../src/components/workbench/RowsNotice";
import { transitionFileDataToolPresentation } from "../src/components/workbench/FileDataToolPresentation";

describe("RowsNotice", () => {
  for (const title of ["Logical table rows", "Physical File Rows"]) {
    test(`removes the complete ${title} explanation after dismissal`, () => {
      const props = {
        title,
        description: "The row semantics explanation.",
        dismissLabel: `Dismiss ${title} explanation`,
        onDismiss: () => {},
      };
      const expanded = renderToStaticMarkup(<RowsNotice {...props} />);
      const dismissed = renderToStaticMarkup(<RowsNotice {...props} dismissed />);
      expect(expanded).toContain('class="rows-notice" role="note"');
      expect(expanded).toContain(`>${title}</strong>`);
      expect(expanded).toContain(props.description);
      expect(expanded).toContain(`aria-label="${props.dismissLabel}"`);
      expect(dismissed).toBe("");
    });
  }

  test("honors dismissal without leaving a restore control", () => {
    const markup = renderToStaticMarkup(<RowsNotice title="Physical File Rows"
      description="Stored records before table-level merge." dismissed
      dismissLabel="Dismiss explanation" />);
    expect(markup).toBe("");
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
