// PROTOTYPE / THROWAWAY. Variant A — Evidence Spine.
// One continuous scroll column with a fixed reading order: identity band →
// claim strip → evidence sections (uniform shell, coverage + provenance always
// in the header) → boundary strip. Navigation always leaves the page: a drill
// swaps in the child page and the breadcrumb grows.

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

export function VariantA({
  kase,
  page,
  onDrill,
}: {
  kase: InspectionCase;
  page: PageNode;
  onDrill(pageId: string): void;
}) {
  return (
    <div className="ump-variant ump-variant-a">
      <header className={`ump-identity ${toneClass(page.tone)}`}>
        <span className="ump-identity__emblem" aria-hidden="true">
          <WorkbenchIcon name={page.icon} />
        </span>
        <div className="ump-identity__text">
          <span className="ump-identity__eyebrow">{page.kindLabel}</span>
          <h1 className="ump-identity__name">{page.name}</h1>
          {page.address ? <span className="ump-identity__address">{page.address}</span> : null}
        </div>
      </header>

      <ClaimStrip claims={page.claims} onDrill={onDrill} />

      {page.sections.map((section) => (
        <section key={section.id} className={`ump-a-section ${toneClass(section.tone)}`}>
          <header className="ump-a-section__header">
            <span className="ump-a-section__icon" aria-hidden="true">
              <WorkbenchIcon name={section.icon} />
            </span>
            <h2 className="ump-a-section__title">{section.title}</h2>
            {section.question ? (
              <span className="ump-a-section__question">{section.question}</span>
            ) : null}
            <span className="ump-a-section__chips">
              <CoverageChip coverage={section.coverage} />
              <ProvenanceChip provenance={section.provenance} />
            </span>
          </header>
          <div className="ump-a-section__body">
            <SectionBodyView body={section.body} onDrill={onDrill} />
          </div>
        </section>
      ))}

      {page.children?.length ? (
        <nav className="ump-a-children" aria-label="Retained children">
          <span className="ump-a-children__label">{page.childrenLabel ?? "Retained children"}</span>
          {page.children.map((childId) => {
            const child = kase.pages[childId];
            if (!child) return null;
            return (
              <button
                key={childId}
                type="button"
                className={`ump-a-children__link ${toneClass(child.tone)}`}
                onClick={() => onDrill(childId)}
              >
                <WorkbenchIcon name={child.icon} />
                <span>{child.name}</span>
                <WorkbenchIcon name="chevron" />
              </button>
            );
          })}
        </nav>
      ) : null}

      <BoundaryStrip page={page} />
    </div>
  );
}
