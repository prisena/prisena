import type { ReactNode } from "react";
import type {
  ColumnChunk,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetPage,
  SchemaField,
} from "../types";
import {
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
} from "../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../workbench/previewScope";
import { findSchemaTrace } from "../workbench/schemaTrace";

export interface InspectionSessionOutlineLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  rowGroups: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  results: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  columnChunk(ordinal: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  snapshot: string;
  manifests: string;
  dataFile: string;
}

export interface InspectionSessionOutlineProps {
  session: InspectionSessionBinding;
  labels: InspectionSessionOutlineLabels;
  onNavigate(route: InspectionRoute): void;
  onFocusLeave?(): void;
  id?: string;
  className?: string;
}

/**
 * Projects only structural routes supported by the implemented File/Run Tab model.
 * The Outline owns neither navigation state nor inspection evidence.
 */
export function InspectionSessionOutline({
  session,
  labels,
  onNavigate,
  onFocusLeave,
  id,
  className,
}: InspectionSessionOutlineProps) {
  const route = session.route;
  const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
  const schemaTrace = currentSchemaTrace(session);
  const rowGroup = currentRowGroup(route);
  const column = currentColumnChunk(session);
  const parquetPage = currentParquetPage(session);
  const rootClassName = ["inspection-session-outline", className]
    .filter(Boolean)
    .join(" ");

  return (
    <nav
      id={id}
      className={rootClassName}
      aria-label={labels.ariaLabel}
      onBlurCapture={(event) => {
        const nextTarget = event.relatedTarget as Node | null;
        if (nextTarget && event.currentTarget.contains(nextTarget)) return;
        onFocusLeave?.();
      }}
    >
      <ul className="inspection-session-outline__list">
        {session.tab.kind === "file" && session.data.targetKind === "paimonTable" && (
          <PaimonOutlineBranch
            session={session}
            labels={labels}
            route={route}
            onNavigate={onNavigate}
          />
        )}
        {session.tab.kind === "file" && session.data.targetKind === "parquetFile" && (
          <>
            <li className="inspection-session-outline__branch">
              <RouteButton
                currentRoute={route}
                route={{ root: "file", file: parquetRoute({ page: "overview" }) }}
                label={labels.fileOverview}
                onNavigate={onNavigate}
              />
              <ul className="inspection-session-outline__list">
                <li className="inspection-session-outline__branch">
                  <RouteButton
                    currentRoute={route}
                    route={{ root: "file", file: parquetRoute({ page: "schema" }) }}
                    label={labels.schema}
                    onNavigate={onNavigate}
                  />
                  {schemaTrace.length > 0
                    ? renderSchemaTrace(schemaTrace, 0, route, onNavigate)
                    : null}
                </li>
                <li className="inspection-session-outline__branch">
                  <RouteButton
                    currentRoute={route}
                    route={{ root: "file", file: parquetRoute({ page: "row-groups" }) }}
                    label={labels.rowGroups}
                    onNavigate={onNavigate}
                  />
                  {rowGroup !== null ? (
                    <ul className="inspection-session-outline__list">
                      <li className="inspection-session-outline__branch">
                        <RouteButton
                          currentRoute={route}
                          route={{
                            root: "file",
                            file: parquetRoute({ page: "row-group", rowGroup }),
                          }}
                          label={labels.rowGroup(rowGroup)}
                          onNavigate={onNavigate}
                        />
                        {filePage
                          && (
                            filePage.page === "column-chunk"
                            || filePage.page === "page"
                          ) ? (
                            <ul className="inspection-session-outline__list">
                              <li className="inspection-session-outline__branch">
                                <RouteButton
                                  currentRoute={route}
                                  route={{
                                    root: "file",
                                    file: parquetRoute({
                                      page: "column-chunk",
                                      rowGroup,
                                      column: filePage.column,
                                    }),
                                  }}
                                  label={column?.path
                                    ?? labels.columnChunk(filePage.column)}
                                  onNavigate={onNavigate}
                                />
                                {filePage.page === "page" ? (
                                  <ul className="inspection-session-outline__list">
                                    <li>
                                      <RouteButton
                                        currentRoute={route}
                                        route={{
                                          root: "file",
                                          file: parquetRoute({
                                            page: "page",
                                            rowGroup,
                                            column: filePage.column,
                                            parquetPage: filePage.parquetPage,
                                          }),
                                        }}
                                        label={labels.page(
                                          filePage.parquetPage,
                                          parquetPage?.kind,
                                        )}
                                        onNavigate={onNavigate}
                                      />
                                    </li>
                                  </ul>
                                ) : null}
                              </li>
                            </ul>
                          ) : null}
                      </li>
                    </ul>
                  ) : null}
                </li>
              </ul>
            </li>
          </>
        )}
        {session.tab.kind === "file" && (
          <li>
            <RouteButton
              currentRoute={route}
              route={{ root: "query" }}
              label={labels.query}
              onNavigate={onNavigate}
            />
          </li>
        )}
        {session.tab.kind === "run" && (
          <li className="inspection-session-outline__branch">
            <span className="inspection-session-outline__group-label">
              {labels.run}
            </span>
            <ul className="inspection-session-outline__list">
              <li>
                <RouteButton
                  currentRoute={route}
                  route={{ root: "run", page: "summary" }}
                  label={labels.runSummary}
                  onNavigate={onNavigate}
                />
              </li>
              <li>
                <RouteButton
                  currentRoute={route}
                  route={{ root: "run", page: "plans" }}
                  label={labels.plans}
                  onNavigate={onNavigate}
                />
              </li>
              <li>
                <RouteButton
                  currentRoute={route}
                  route={{ root: "run", page: "results" }}
                  label={labels.results}
                  onNavigate={onNavigate}
                />
              </li>
              <li>
                <RouteButton
                  currentRoute={route}
                  route={{ root: "run", page: "arrow" }}
                  label={labels.arrow}
                  onNavigate={onNavigate}
                />
              </li>
            </ul>
          </li>
        )}
      </ul>
    </nav>
  );
}

function RouteButton({
  currentRoute,
  route,
  label,
  onNavigate,
}: {
  currentRoute: InspectionRoute;
  route: InspectionRoute;
  label: string;
  onNavigate(route: InspectionRoute): void;
}) {
  const current = sameRoute(currentRoute, route);
  return (
    <button
      type="button"
      className="inspection-session-outline__route"
      aria-current={current ? "location" : undefined}
      onClick={() => onNavigate(route)}
    >
      {label}
    </button>
  );
}

function renderSchemaTrace(
  trace: SchemaField[],
  index: number,
  currentRoute: InspectionRoute,
  onNavigate: (route: InspectionRoute) => void,
): ReactNode {
  const field = trace[index];
  if (!field) return null;
  const route: InspectionRoute = {
    root: "file",
    file: parquetRoute({ page: "schema-field", fieldId: field.id }),
  };
  return (
    <ul className="inspection-session-outline__list">
      <li className="inspection-session-outline__branch">
        <RouteButton
          currentRoute={currentRoute}
          route={route}
          label={field.name}
          onNavigate={onNavigate}
        />
        {renderSchemaTrace(trace, index + 1, currentRoute, onNavigate)}
      </li>
    </ul>
  );
}

/**
 * The Parquet levels of the data file the Route has reached, grafted into the
 * table's own outline. Each route keeps naming the manifest and entry it came
 * from, so navigating deeper stays a claim about this table's file rather than
 * quietly becoming one about a standalone file.
 */
function NestedParquetOutline({
  session,
  labels,
  route,
  dataFile,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  labels: InspectionSessionOutlineLabels;
  route: InspectionRoute;
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>;
  onNavigate(route: InspectionRoute): void;
}) {
  if (session.data.targetKind !== "paimonTable") return null;
  const nested = session.data.nested;
  if (!nested || dataFile.fileReference === null) return null;
  const within = dataFile.within;
  const level = (page: ParquetFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: page }),
  });
  const rowGroup = within
    && (
      within.page === "row-group"
      || within.page === "column-chunk"
      || within.page === "page"
    )
    ? within.rowGroup
    : null;
  const columnOrdinal = within
    && (within.page === "column-chunk" || within.page === "page")
    ? within.column
    : null;
  const column = columnOrdinal !== null
    ? nested.columnChunks[rowGroup ?? -1]?.items.find(
        (item) => item.ordinal === columnOrdinal,
      )
    : undefined;
  const parquetPage = within?.page === "page"
    ? nested.pages[parquetPageCollectionKey(within.rowGroup, within.column)]
      ?.items.find(
        (item) => item.ordinal === within.parquetPage,
      )
    : undefined;

  return (
    <ul className="inspection-session-outline__list">
      <li className="inspection-session-outline__branch">
        <RouteButton
          currentRoute={route}
          route={level({ page: "row-groups" })}
          label={labels.rowGroups}
          onNavigate={onNavigate}
        />
        {rowGroup !== null && (
          <ul className="inspection-session-outline__list">
            <li className="inspection-session-outline__branch">
              <RouteButton
                currentRoute={route}
                route={level({ page: "row-group", rowGroup })}
                label={labels.rowGroup(rowGroup)}
                onNavigate={onNavigate}
              />
              {columnOrdinal !== null && (
                <ul className="inspection-session-outline__list">
                  <li className="inspection-session-outline__branch">
                    <RouteButton
                      currentRoute={route}
                      route={level({
                        page: "column-chunk",
                        rowGroup,
                        column: columnOrdinal,
                      })}
                      label={column?.path ?? labels.columnChunk(columnOrdinal)}
                      onNavigate={onNavigate}
                    />
                    {within?.page === "page" && (
                      <ul className="inspection-session-outline__list">
                        <li>
                          <RouteButton
                            currentRoute={route}
                            route={level(within)}
                            label={labels.page(
                              within.parquetPage,
                              parquetPage?.kind,
                            )}
                            onNavigate={onNavigate}
                          />
                        </li>
                      </ul>
                    )}
                  </li>
                </ul>
              )}
            </li>
          </ul>
        )}
      </li>
    </ul>
  );
}

/**
 * The Paimon-native outline. It shows the levels the bound snapshot actually
 * has, and only descends to a manifest or data file the Route has reached,
 * because the outline reports where navigation can go rather than listing every
 * object the table contains.
 */
function PaimonOutlineBranch({
  session,
  labels,
  route,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  labels: InspectionSessionOutlineLabels;
  route: InspectionRoute;
  onNavigate(route: InspectionRoute): void;
}) {
  if (session.data.targetKind !== "paimonTable") return null;
  const data = session.data;
  const page: PaimonTableRoute | null = route.root === "file"
    && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  const hasSnapshot = data.overview?.snapshotId !== undefined;
  const manifest = page && (page.page === "manifest" || page.page === "data-file")
    ? page.manifest
    : null;
  const manifestLabel = manifest
    ? data.manifests?.items.find((item) => item.reference === manifest)?.fileName
      ?? manifest
    : null;
  const entryLabel = page?.page === "data-file"
    ? data.manifestEntries[page.manifest]?.items.find(
        (item) => item.ordinal === page.entry,
      )?.fileName ?? labels.dataFile
    : null;

  return (
    <li className="inspection-session-outline__branch">
      <RouteButton
        currentRoute={route}
        route={{ root: "file", file: paimonRoute({ page: "overview" }) }}
        label={labels.fileOverview}
        onNavigate={onNavigate}
      />
      <ul className="inspection-session-outline__list">
        {hasSnapshot && (
          <li className="inspection-session-outline__branch">
            <RouteButton
              currentRoute={route}
              route={{ root: "file", file: paimonRoute({ page: "snapshot" }) }}
              label={labels.snapshot}
              onNavigate={onNavigate}
            />
          </li>
        )}
        <li className="inspection-session-outline__branch">
          <RouteButton
            currentRoute={route}
            route={{ root: "file", file: paimonRoute({ page: "schema" }) }}
            label={labels.schema}
            onNavigate={onNavigate}
          />
        </li>
        {hasSnapshot && (
          <li className="inspection-session-outline__branch">
            <RouteButton
              currentRoute={route}
              route={{ root: "file", file: paimonRoute({ page: "manifests" }) }}
              label={labels.manifests}
              onNavigate={onNavigate}
            />
            {manifest && manifestLabel && (
              <ul className="inspection-session-outline__list">
                <li className="inspection-session-outline__branch">
                  <RouteButton
                    currentRoute={route}
                    route={{
                      root: "file",
                      file: paimonRoute({ page: "manifest", manifest }),
                    }}
                    label={manifestLabel}
                    onNavigate={onNavigate}
                  />
                  {page?.page === "data-file" && entryLabel && (
                    <ul className="inspection-session-outline__list">
                      <li className="inspection-session-outline__branch">
                        <RouteButton
                          currentRoute={route}
                          route={{
                            root: "file",
                            file: paimonRoute({ ...page, within: null }),
                          }}
                          label={entryLabel}
                          onNavigate={onNavigate}
                        />
                        <NestedParquetOutline
                          session={session}
                          labels={labels}
                          route={route}
                          dataFile={page}
                          onNavigate={onNavigate}
                        />
                      </li>
                    </ul>
                  )}
                </li>
              </ul>
            )}
          </li>
        )}
      </ul>
    </li>
  );
}

function currentSchemaTrace(session: InspectionSessionBinding): SchemaField[] {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") {
    return [];
  }
  const filePage = parquetRoutePage(route.file);
  if (!filePage || filePage.page !== "schema-field") return [];
  return findSchemaTrace(session.data.overview?.schema ?? [], filePage.fieldId)
    ?? [];
}

function currentRowGroup(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  const filePage = parquetRoutePage(route.file);
  return filePage
    && (
      filePage.page === "row-group"
      || filePage.page === "column-chunk"
      || filePage.page === "page"
    )
    ? filePage.rowGroup
    : null;
}

function currentColumnChunk(
  session: InspectionSessionBinding,
): ColumnChunk | null {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") {
    return null;
  }
  const filePage = parquetRoutePage(route.file);
  if (
    !filePage
    || (filePage.page !== "column-chunk" && filePage.page !== "page")
  ) return null;
  return session.data.columnChunks[filePage.rowGroup]?.items.find(
    (chunk) => chunk.ordinal === filePage.column,
  ) ?? null;
}

function currentParquetPage(
  session: InspectionSessionBinding,
): ParquetPage | null {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") {
    return null;
  }
  const filePage = parquetRoutePage(route.file);
  if (!filePage || filePage.page !== "page") return null;
  const collection = Object.values(session.data.pages).find(
    (page) => page.rowGroup === filePage.rowGroup
      && page.column === filePage.column,
  );
  return collection?.items.find(
    (page) => page.ordinal === filePage.parquetPage,
  ) ?? null;
}

function sameRoute(left: InspectionRoute, right: InspectionRoute): boolean {
  if (left.root !== right.root) return false;
  if (left.root === "query" && right.root === "query") return true;
  if (left.root === "run" && right.root === "run") {
    return left.page === right.page;
  }
  if (left.root !== "file" || right.root !== "file") return false;
  const leftPage = parquetRoutePage(left.file);
  const rightPage = parquetRoutePage(right.file);
  // Comparing two Paimon Table Routes is not implemented yet; treat them as
  // not confirmed equal rather than guessing.
  if (!leftPage || !rightPage) return false;
  return sameParquetPage(leftPage, rightPage);
}

function sameParquetPage(
  left: ParquetFileRoute,
  right: ParquetFileRoute,
): boolean {
  if (left.page !== right.page) return false;
  if (left.page === "schema-field" && right.page === "schema-field") {
    return left.fieldId === right.fieldId;
  }
  if (left.page === "row-group" && right.page === "row-group") {
    return left.rowGroup === right.rowGroup;
  }
  if (left.page === "column-chunk" && right.page === "column-chunk") {
    return left.rowGroup === right.rowGroup
      && left.column === right.column;
  }
  if (left.page === "page" && right.page === "page") {
    return left.rowGroup === right.rowGroup
      && left.column === right.column
      && left.parquetPage === right.parquetPage;
  }
  return true;
}
