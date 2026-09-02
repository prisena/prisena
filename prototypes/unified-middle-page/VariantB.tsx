// PROTOTYPE / THROWAWAY. Variant B — Containment Navigator.
// The physical containment tree is the page's primary structure: a persistent
// left rail derived from the data's recursive hierarchy, with a detail canvas
// on the right. Navigation never leaves the page — a drill selects a tree
// node; the canvas shows the selected node's identity, claims, and sections.

import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import type { InspectionCase, PageNode } from "./evidenceModel";
import {
  BoundaryStrip,
  ClaimStrip,
  CoverageChip,
  ProvenanceChip,
  SectionBodyView,
  toneClass,
} from "./evidenceVocabulary";

function TreeNode({
  kase,
  nodeId,
  depth,
  activeId,
  onSelect,
}: {
  kase: InspectionCase;
  nodeId: string;
  depth: number;
  activeId: string;
  onSelect(pageId: string): void;
}) {
  const node = kase.pages[nodeId];
  if (!node) return null;
  return (
    <li role="none">
      <button
        type="button"
        role="treeitem"
        aria-selected={nodeId === activeId}
        className={`ump-b-tree__item ${toneClass(node.tone)}${nodeId === activeId ? " is-active" : ""}`}
        style={{ paddingInlineStart: `${10 + depth * 14}px` }}
        onClick={() => onSelect(nodeId)}
      >
        <WorkbenchIcon name={node.icon} />
        <span className="ump-b-tree__name">{node.name}</span>
        <span className="ump-b-tree__kind">{node.kindLabel}</span>
      </button>
      {node.children?.length ? (
        <>
          {node.childrenLabel ? (
            <div
              className="ump-b-tree__group"
              style={{ paddingInlineStart: `${24 + depth * 14}px` }}
            >
              {node.childrenLabel}
            </div>
          ) : null}
          <ul role="group">
            {node.children.map((childId) => (
              <TreeNode
                key={childId}
                kase={kase}
                nodeId={childId}
                depth={depth + 1}
                activeId={activeId}
                onSelect={onSelect}
              />
            ))}
          </ul>
        </>
      ) : null}
    </li>
  );
}

export function VariantB({
  kase,
  page,
  onDrill,
}: {
  kase: InspectionCase;
  page: PageNode;
  onDrill(pageId: string): void;
}) {
  return (
    <div className="ump-variant ump-variant-b">
      <nav className="ump-b-tree" aria-label="Containment tree">
        <div className="ump-b-tree__header">
          <WorkbenchIcon name="outline" />
          <span>Containment</span>
        </div>
        <ul role="tree">
          <TreeNode
            kase={kase}
            nodeId={kase.rootId}
            depth={0}
            activeId={page.id}
            onSelect={onDrill}
          />
        </ul>
        <p className="ump-b-tree__note">
          Only retained evidence appears here. Bounds are stated, never implied.
        </p>
      </nav>

      <div className="ump-b-canvas">
        <header className={`ump-b-identity ${toneClass(page.tone)}`}>
          <span className="ump-b-identity__emblem" aria-hidden="true">
            <WorkbenchIcon name={page.icon} />
          </span>
          <div className="ump-b-identity__text">
            <span className="ump-identity__eyebrow">{page.kindLabel}</span>
            <h1 className="ump-identity__name">{page.name}</h1>
          </div>
          {page.address ? <span className="ump-b-identity__address">{page.address}</span> : null}
        </header>

        <ClaimStrip claims={page.claims} onDrill={onDrill} compact />

        <div className="ump-b-sections">
          {page.sections.map((section) => (
            <section key={section.id} className={`ump-b-section ${toneClass(section.tone)}`}>
              <header className="ump-b-section__header">
                <span className="ump-b-section__icon" aria-hidden="true">
                  <WorkbenchIcon name={section.icon} />
                </span>
                <h2 className="ump-b-section__title">{section.title}</h2>
                <span className="ump-b-section__chips">
                  <CoverageChip coverage={section.coverage} />
                  <ProvenanceChip provenance={section.provenance} />
                </span>
              </header>
              <div className="ump-b-section__body">
                <SectionBodyView body={section.body} onDrill={onDrill} dense />
              </div>
            </section>
          ))}
        </div>

        <BoundaryStrip page={page} />
      </div>
    </div>
  );
}
