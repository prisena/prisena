import { validateGenerationRequest } from "../../api/generatorDecode";
import { catalogDefaultQuery } from "../../queryCatalog";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import {
  validateBlockRenderers,
  type DocumentBlockRenderer,
} from "../../components/document/documentBlockRenderer";
import type { DocumentOverview, DocumentSessionView } from "../../types";
import type { AnyFormatGeneratorContribution } from "../generator/types";
import { documentColumnHints, DOCUMENT_BOUNDS, resolveDocumentPage } from "./documentModel";
import type { CompiledPlugin, PluginCapabilities, PluginDeclaration } from "./pluginCapabilities";
import {
  FormatFrontendError,
  type DocumentQueryContribution,
  type FormatFrontendModule,
} from "./types";

/**
 * The one plugin authoring model (ADR-0155 decision 5).
 *
 * Every plugin is presented through its Inspection Document: the Worker
 * returns the document at Open, projects deferred pages and outline listings
 * and reads `rows` windows; the Workbench draws all of it with one renderer.
 * A plugin's optional frontend module contributes only what the blocks cannot
 * say and what only it knows: renderers of its own `custom` block kinds, and
 * its SQL defaults.
 */
export interface DocumentPluginFrontend {
  /** Renderers of this plugin's `custom` block kinds, `<formatId>.<name>`. */
  readonly blockRenderers?: Readonly<Record<string, DocumentBlockRenderer>>;
  /** SQL defaults and completion; without it, the generic defaults apply. */
  readonly query?: DocumentQueryContribution;
}

/** The first draft of a document Session's Query without plugin defaults. */
export const DOCUMENT_DEFAULT_QUERY = "SELECT * FROM data LIMIT 100";

/**
 * Field names a Session has stated so far: the Query table's columns its Open
 * published (struct members as `parent.member`), its `rows` blocks' column
 * hints, those of the pages it projected, and the columns of the windows this
 * Tab read.
 */
export function documentCompletionFields(view: DocumentSessionView): readonly string[] {
  if (view.overview.queryCatalog) return [];
  const names = new Set(view.overview.queryColumns ?? []);
  for (const column of documentColumnHints(view.overview.document)) names.add(column.id);
  for (const pageId of Object.keys(view.pages)) {
    const page = resolveDocumentPage(view, pageId)?.page;
    for (const block of page?.blocks ?? []) {
      if (block.type === "rows") for (const column of block.columnsHint ?? []) names.add(column.id);
    }
  }
  for (const rows of Object.values(view.rows)) {
    for (const column of rows.data?.columns ?? []) names.add(column.name);
  }
  for (const column of view.preview?.rows.data?.columns ?? []) names.add(column.name);
  return [...names].slice(0, DOCUMENT_BOUNDS.columnsHint);
}

const GENERIC_QUERY: DocumentQueryContribution = Object.freeze({
  defaultQuery: (overview: DocumentOverview) => overview.queryCatalog ? catalogDefaultQuery(overview.queryCatalog) : DOCUMENT_DEFAULT_QUERY,
  queryCompletionFields: documentCompletionFields,
});

/**
 * Register one compiled plugin from its generated declaration, its optional
 * frontend module and, when it declares Generate, its Generator options.
 */
export function defineDocumentPlugin(
  declaration: PluginDeclaration,
  frontend: DocumentPluginFrontend = {},
  generator?: AnyFormatGeneratorContribution,
): CompiledPlugin {
  if (!declaration.functionIds.some((id) => id === `${declaration.formatId}.open`)) {
    throw new FormatFrontendError("incompleteModuleOwnership", `${declaration.pluginId} declares no Open`);
  }
  const blockRenderers = Object.freeze({ ...(frontend.blockRenderers ?? {}) });
  validateBlockRenderers(declaration.formatId, blockRenderers);
  const declaresQuery = declaration.capabilities.includes("query");
  const declaresGenerate = declaration.capabilities.includes("generate");
  if (declaresGenerate !== (generator !== undefined)) {
    throw new FormatFrontendError(
      "incompleteModuleOwnership",
      `${declaration.pluginId} Generate declaration and Generator options disagree`,
    );
  }
  const contributions: PluginCapabilities = generator === undefined ? {} : {
    generate: Object.freeze({
      decode: validateGenerationRequest,
      render: DeferredGenerationTabPage,
      options: generator,
    }),
  };
  const queryFunctionId = declaresQuery
    ? declaration.functionIds.find((id) => id === `${declaration.formatId}.query`)
    : undefined;
  const module: FormatFrontendModule = Object.freeze({
    descriptor: Object.freeze({
      pluginId: declaration.pluginId,
      providerId: declaration.providerId,
      capabilities: declaration.capabilities,
      targetKind: declaration.targetKind,
      formatId: declaration.formatId,
      functionIds: declaration.functionIds,
      ...(queryFunctionId === undefined ? {} : { queryFunctionId }),
    }),
    pluginContributions: Object.freeze(contributions),
    blockRenderers,
    ...(declaresQuery ? { query: frontend.query ?? GENERIC_QUERY } : {}),
  });
  return Object.freeze({ declaration: Object.freeze(declaration), frontend: module, contributions });
}
