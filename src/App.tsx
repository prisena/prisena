import { useCallback, useMemo, useState } from "react";
import { inspectorApi, isTauri } from "./api";
import { makeMockColumnChunks, mockOverview, mockQueryResult, mockRowGroups } from "./mockData";
import type {
  ColumnChunk,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  SectionKey,
} from "./types";
import { ErrorBanner } from "./components/InspectorViews";
import { InspectorWorkbench } from "./components/InspectorWorkbench";

const PAGE_SIZE = 100;
const COLUMN_PAGE_SIZE = 100;
const browser = !isTauri();
const initialMockChunks = makeMockColumnChunks(0);

const initialData: InspectorData = {
  overview: browser ? mockOverview : null,
  rowGroups: browser ? mockRowGroups.slice(0, PAGE_SIZE) : [],
  rowGroupOffset: 0,
  rowGroupLimit: PAGE_SIZE,
  rowGroupTotal: browser ? mockRowGroups.length : 0,
  columnChunks: browser
    ? {
        0: {
          offset: 0,
          limit: COLUMN_PAGE_SIZE,
          total: initialMockChunks.length,
          items: initialMockChunks.slice(0, COLUMN_PAGE_SIZE),
        },
      }
    : {},
  query: browser ? mockQueryResult : null,
};

export function App() {
  const [data, setData] = useState<InspectorData>(initialData);
  const [ui, setUi] = useState<InspectorUiState>({
    activeSection: "overview",
    selectedRowGroup: browser ? 0 : null,
    selectedColumn: null,
    busy: null,
    error: null,
  });

  const fail = useCallback((error: unknown) => {
    setUi((current) => ({
      ...current,
      busy: null,
      error: error instanceof Error ? error.message : String(error),
    }));
  }, []);

  const loadRowGroupPage = useCallback(async (offset: number) => {
    setUi((current) => ({ ...current, busy: "row-groups", error: null }));
    try {
      const page = await inspectorApi.getRowGroups(offset, PAGE_SIZE);
      setData((current) => ({
        ...current,
        rowGroups: page.items,
        rowGroupOffset: page.offset,
        rowGroupLimit: page.limit,
        rowGroupTotal: page.total,
      }));
      setUi((current) => ({ ...current, busy: null }));
    } catch (error) {
      fail(error);
    }
  }, [fail]);

  const loadColumnChunkPage = useCallback(async (rowGroup: number, offset: number) => {
    setUi((current) => ({
      ...current,
      selectedRowGroup: rowGroup,
      selectedColumn: null,
      busy: "columns",
      error: null,
    }));
    try {
      const page = await inspectorApi.getColumnChunks(rowGroup, offset, COLUMN_PAGE_SIZE);
      setData((current) => ({
        ...current,
        columnChunks: { ...current.columnChunks, [rowGroup]: page },
      }));
      setUi((current) => ({ ...current, busy: null }));
    } catch (error) {
      fail(error);
    }
  }, [fail]);

  const selectRowGroup = useCallback(async (ordinal: number) => {
    setUi((current) => ({ ...current, selectedRowGroup: ordinal, selectedColumn: null, error: null }));
    if (data.columnChunks[ordinal]) return;
    await loadColumnChunkPage(ordinal, 0);
  }, [data.columnChunks, loadColumnChunkPage]);

  const actions = useMemo<InspectorActions>(() => ({
    async pickFile() {
      setUi((current) => ({ ...current, busy: "opening", error: null }));
      try {
        const picked = await inspectorApi.pickParquet();
        if (picked.canceled || !picked.file) {
          setUi((current) => ({ ...current, busy: null }));
          return;
        }
        const page = await inspectorApi.getRowGroups(0, PAGE_SIZE);
        const firstOrdinal = page.items[0]?.ordinal;
        const chunks = firstOrdinal === undefined
          ? null
          : await inspectorApi.getColumnChunks(firstOrdinal, 0, COLUMN_PAGE_SIZE);
        setData({
          overview: picked.file,
          rowGroups: page.items,
          rowGroupOffset: page.offset,
          rowGroupLimit: page.limit,
          rowGroupTotal: page.total,
          columnChunks: chunks && firstOrdinal !== undefined ? { [firstOrdinal]: chunks } : {},
          query: null,
        });
        setUi({
          activeSection: "overview",
          selectedRowGroup: firstOrdinal ?? null,
          selectedColumn: null,
          busy: null,
          error: null,
        });
      } catch (error) {
        fail(error);
      }
    },
    selectSection(section: SectionKey) {
      setUi((current) => ({ ...current, activeSection: section }));
    },
    loadRowGroupPage,
    selectRowGroup,
    loadColumnChunkPage,
    selectColumn(column: ColumnChunk) {
      setUi((current) => ({ ...current, selectedColumn: column }));
    },
    async runQuery(sql: string) {
      setUi((current) => ({ ...current, busy: "query", error: null }));
      try {
        const query = await inspectorApi.runQuery(sql);
        setData((current) => ({ ...current, query }));
        setUi((current) => ({ ...current, busy: null, activeSection: "plan" }));
      } catch (error) {
        fail(error);
      }
    },
  }), [fail, loadColumnChunkPage, loadRowGroupPage, selectRowGroup]);

  return (
    <div className="prototype-root">
      <InspectorWorkbench data={data} ui={ui} actions={actions} />
      <ErrorBanner error={ui.error} onDismiss={() => setUi((current) => ({ ...current, error: null }))} />
    </div>
  );
}
