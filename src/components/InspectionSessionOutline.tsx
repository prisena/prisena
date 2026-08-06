import type { ReactNode } from "react";
import type {
  ColumnChunk,
  InspectionRoute,
  InspectionSessionBinding,
  ParquetPage,
  SchemaField,
} from "../types";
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
        {session.tab.kind === "file" && (
          <>
            <li className="inspection-session-outline__branch">
              <RouteButton
                currentRoute={route}
                route={{ root: "file", file: { page: "overview" } }}
                label={labels.fileOverview}
                onNavigate={onNavigate}
              />
              <ul className="inspection-session-outline__list">
                <li className="inspection-session-outline__branch">
                  <RouteButton
                    currentRoute={route}
                    route={{ root: "file", file: { page: "schema" } }}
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
                    route={{ root: "file", file: { page: "row-groups" } }}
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
                            file: { page: "row-group", rowGroup },
                          }}
                          label={labels.rowGroup(rowGroup)}
                          onNavigate={onNavigate}
                        />
                        {route.root === "file"
                          && (
                            route.file.page === "column-chunk"
                            || route.file.page === "page"
                          ) ? (
                            <ul className="inspection-session-outline__list">
                              <li className="inspection-session-outline__branch">
                                <RouteButton
                                  currentRoute={route}
                                  route={{
                                    root: "file",
                                    file: {
                                      page: "column-chunk",
                                      rowGroup,
                                      column: route.file.column,
                                    },
                                  }}
                                  label={column?.path
                                    ?? labels.columnChunk(route.file.column)}
                                  onNavigate={onNavigate}
                                />
                                {route.file.page === "page" ? (
                                  <ul className="inspection-session-outline__list">
                                    <li>
                                      <RouteButton
                                        currentRoute={route}
                                        route={{
                                          root: "file",
                                          file: {
                                            page: "page",
                                            rowGroup,
                                            column: route.file.column,
                                            parquetPage: route.file.parquetPage,
                                          },
                                        }}
                                        label={labels.page(
                                          route.file.parquetPage,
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
            <li>
              <RouteButton
                currentRoute={route}
                route={{ root: "query" }}
                label={labels.query}
                onNavigate={onNavigate}
              />
            </li>
          </>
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
    file: { page: "schema-field", fieldId: field.id },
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

function currentSchemaTrace(session: InspectionSessionBinding): SchemaField[] {
  const route = session.route;
  if (route.root !== "file" || route.file.page !== "schema-field") return [];
  return findSchemaTrace(session.data.overview?.schema ?? [], route.file.fieldId)
    ?? [];
}

function currentRowGroup(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  return route.file.page === "row-group"
    || route.file.page === "column-chunk"
    || route.file.page === "page"
    ? route.file.rowGroup
    : null;
}

function currentColumnChunk(
  session: InspectionSessionBinding,
): ColumnChunk | null {
  const route = session.route;
  if (
    route.root !== "file"
    || (
      route.file.page !== "column-chunk"
      && route.file.page !== "page"
    )
  ) return null;
  const fileRoute = route.file;
  return session.data.columnChunks[fileRoute.rowGroup]?.items.find(
    (chunk) => chunk.ordinal === fileRoute.column,
  ) ?? null;
}

function currentParquetPage(
  session: InspectionSessionBinding,
): ParquetPage | null {
  const route = session.route;
  if (route.root !== "file" || route.file.page !== "page") return null;
  const fileRoute = route.file;
  const collection = Object.values(session.data.pages).find(
    (page) => page.rowGroup === fileRoute.rowGroup
      && page.column === fileRoute.column,
  );
  return collection?.items.find(
    (page) => page.ordinal === fileRoute.parquetPage,
  ) ?? null;
}

function sameRoute(left: InspectionRoute, right: InspectionRoute): boolean {
  if (left.root !== right.root) return false;
  if (left.root === "query" && right.root === "query") return true;
  if (left.root === "run" && right.root === "run") {
    return left.page === right.page;
  }
  if (left.root !== "file" || right.root !== "file") return false;
  if (left.file.page !== right.file.page) return false;
  if (left.file.page === "schema-field" && right.file.page === "schema-field") {
    return left.file.fieldId === right.file.fieldId;
  }
  if (left.file.page === "row-group" && right.file.page === "row-group") {
    return left.file.rowGroup === right.file.rowGroup;
  }
  if (
    left.file.page === "column-chunk"
    && right.file.page === "column-chunk"
  ) {
    return left.file.rowGroup === right.file.rowGroup
      && left.file.column === right.file.column;
  }
  if (left.file.page === "page" && right.file.page === "page") {
    return left.file.rowGroup === right.file.rowGroup
      && left.file.column === right.file.column
      && left.file.parquetPage === right.file.parquetPage;
  }
  return true;
}
