import { useI18n } from "../../i18n";
import { openingTargetLabel } from "../../workbench/openAttemptPresentation";
import type { WorkspaceTabBinding } from "../../types";

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * A generation Tab is titled by the folder it creates: that name is the one
 * thing the reader chose, and it is what they will look for in Finder.
 */
export function workbenchTabTitle(
  tab: WorkspaceTabBinding,
  t: Translate,
): string {
  if (tab.kind === "opening") return tab.target.sourceName ?? t(openingTargetLabel(tab.target));
  if (tab.kind === "generation") return tab.snapshot.directoryName;
  return tab.kind === "file"
    ? tab.sourceName
    : t("workspace.runTabTitle", { runId: runDisplayId(tab.runId) });
}

function runDisplayId(runId: string): string {
  return runId.replace(/^run\s*[·:#-]?\s*/i, "") || runId;
}

/** The source hint is display evidence only; it never identifies a Session. */
export function workbenchTabSourcePath(tab: WorkspaceTabBinding): string | null {
  if (tab.kind === "opening") return tab.target.sourcePath;
  if (tab.kind === "generation") return tab.snapshot.destinationDisplayPath;
  return tab.sourcePath;
}

/**
 * Disambiguate equal visible titles within one Pane, leaving Session ordinals
 * and immutable Run titles alone. Equal paths do not gain a redundant label.
 * Each suffix is sliced from its display path, without parsing/decoding a URL
 * or normalizing evidence (including case, repeated slashes and Unicode).
 */
export function workbenchTabContexts(
  tabs: readonly WorkspaceTabBinding[],
  t: Translate,
): ReadonlyMap<string, string> {
  const groups = new Map<string, { tabId: string; source: string; context: string }[]>();
  for (const tab of tabs) {
    const source = workbenchTabSourcePath(tab);
    if (!source) continue;
    const title = workbenchTabTitle(tab, t);
    const group = groups.get(title) ?? [];
    group.push({
      tabId: tab.tabId,
      source,
      // A Run is named by its ID, so its source's filename is necessary too.
      context: tab.kind === "run" ? source : parentDisplayPath(source),
    });
    groups.set(title, group);
  }

  const contexts = new Map<string, string>();
  for (const group of groups.values()) {
    if (new Set(group.map(({ source }) => source)).size < 2) continue;
    const candidates = group.map((entry) => ({
      ...entry,
      // A display name need not equal the path's last segment. If two such
      // names share a parent, keep the source's filename as the differentiator.
      context: !entry.context || group.some((other) => (
        other.source !== entry.source && other.context === entry.context
      )) ? entry.source : entry.context,
    }));
    for (const entry of candidates) {
      const others = candidates.filter((other) => other.source !== entry.source);
      const suffix = pathSuffixes(entry.context).find((candidate) => (
        !others.some((other) => (
          other.context === candidate || other.context.endsWith(`/${candidate}`)
        ))
      )) ?? entry.context;
      contexts.set(entry.tabId, suffix);
    }
  }
  return contexts;
}

function parentDisplayPath(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash === 0 ? "/" : slash < 0 ? "" : path.slice(0, slash);
}

function pathSuffixes(path: string): string[] {
  // Keep a scheme intact if it is needed to distinguish a remote location.
  const scheme = /^[A-Za-z][A-Za-z0-9+.-]*:\/\//.exec(path);
  const firstSlash = scheme ? scheme[0].length - 1 : 0;
  const suffixes: string[] = [];
  for (let index = path.length - 1; index >= firstSlash; index--) {
    if (path[index] === "/" && index + 1 < path.length && path[index + 1] !== "/") {
      suffixes.push(path.slice(index + 1));
    }
  }
  suffixes.push(path);
  return suffixes;
}
