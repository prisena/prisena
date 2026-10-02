/**
 * Synthetic architecture probe. No Worker is called and no source evidence is fabricated.
 * Uses production validators, Workspace reducer and Document key function unchanged.
 * Converted after the repair: a passing run confirms that the two historical
 * defect scenarios are fenced. The formal regressions live in tests/.
 * Run from the repo: bun docs/research/plugin-architecture-claude-block-identity-probe-20261002.ts
 */
import { strict as assert } from 'node:assert';
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from '../../src/workbench/workspaceReducer';
import { documentRowsKey } from '../../src/workbench/documentState';
import {
  decodeDocumentPage,
  decodeOpenDocument,
} from '../../src/formats/frontend/documentModel';
import { csvDocument, recordedRows } from '../../tests/documentFixtures';
import type { DocumentRowsWindow } from '../../src/types';
import type { InspectorWorkspaceAction } from '../../src/workbench/workspaceReducer';

const pageId = 'synthetic-page';
const rowBlock = (scope: string) => ({
  type: 'rows', title: `Synthetic rows ${scope}`, tool: 'none',
  operation: { functionId: 'csv.preview', request: { syntheticScope: scope } },
});
const pageBefore = {
  id: pageId, title: 'Synthetic page', breadcrumbs: [], blocks: [rowBlock('A'), rowBlock('B')],
};
const before = decodeOpenDocument({
  ...(csvDocument.open as object),
  document: {
    schemaVersion: 'prisena-inspection-document-v1', title: 'Synthetic document',
    outline: [], pages: [pageBefore],
  },
}, { targetKind: 'csvFile', sourceAccess: { kind: 'local' } });
const after = decodeDocumentPage({
  schemaVersion: 'prisena-document-page-v1',
  page: { ...pageBefore, blocks: [rowBlock('B'), rowBlock('A')] },
}, pageId, before.document);
// Real decoded recording supplies a well-shaped Arrow rows window. The note
// labels its role in this synthetic experiment; it is not a Worker observation.
const aResult: DocumentRowsWindow = {
  ...recordedRows(csvDocument, { functionId: 'csv.preview', request: {} }),
  notes: ['SYNTHETIC TEST RESPONSE FOR A'],
};
const keyA = documentRowsKey(pageId, 0);

function run(timing: 'settled-before-replacement' | 'settled-after-replacement') {
  let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: 'session/opened', placement: 'current',
    session: { overview: before, openedAt: '2026-10-02T00:00:00Z' },
  });
  const sessionId = before.sessionId;
  const tabId = Object.keys(state.tabs).find(id => state.tabs[id]?.kind === 'file')!;
  assert.ok(tabId);
  const dispatch = (action: InspectorWorkspaceAction) => { state = inspectorWorkspaceReducer(state, action); };
  dispatch({ type: 'document/rows-started', sessionId, tabId, key: keyA, requestId: 'rows-A', offset: 0, limit: 50 });
  if (timing === 'settled-before-replacement') {
    dispatch({ type: 'document/rows-loaded', sessionId, tabId, key: keyA, requestId: 'rows-A', data: aResult });
  }
  dispatch({ type: 'document/page-started', sessionId, pageId, requestId: 'replace-page' });
  dispatch({ type: 'document/page-loaded', sessionId, pageId, requestId: 'replace-page', page: after });
  if (timing === 'settled-after-replacement') {
    const tab = state.tabs[tabId]!;
    assert.ok(tab.kind === 'file' && tab.rows[keyA] === undefined, 'page replacement fences pending A');
    dispatch({ type: 'document/rows-loaded', sessionId, tabId, key: keyA, requestId: 'rows-A', data: aResult });
  }
  const currentPage = state.sessions[sessionId]!.document.pages[pageId]!.page!;
  const firstBlock = currentPage.blocks[0]!;
  const secondBlock = currentPage.blocks[1]!;
  assert.equal(firstBlock.type, 'rows');
  assert.equal(secondBlock.type, 'rows');
  assert.ok(firstBlock.type === 'rows' && secondBlock.type === 'rows');
  assert.equal(firstBlock.operation.request.syntheticScope, 'B');
  const tab = state.tabs[tabId]!;
  assert.ok(tab.kind === 'file');
  // Exactly the lookup used by DocumentRenderer.tsx:298.
  const renderedB = tab.rows[documentRowsKey(currentPage.id, 0)]?.data;
  const renderedA = tab.rows[documentRowsKey(currentPage.id, 1)]?.data;
  assert.equal(renderedB, undefined, 'B must not receive the rows returned for A');
  assert.equal(renderedA, undefined, 'a moved block starts with no positional rows slot');
  console.log(JSON.stringify({ timing, acceptedByProductionDocumentValidators: true,
    firstBlockScope: firstBlock.operation.request.syntheticScope,
    firstBlockRowsNote: renderedB?.notes[0], movedARows: renderedA ?? null,
    reproduced: false, fenced: true }));
}
run('settled-before-replacement');
run('settled-after-replacement');
