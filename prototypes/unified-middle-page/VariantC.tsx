// PROTOTYPE / THROWAWAY. Variant C — Account Grid.
// No prescribed reading order: a slim identity bar, then every claim and every
// section becomes one uniform account card in a dense auto-fill grid. A card
// header toggles the card to full-width focus; a drill still swaps the page.
// Built for expert scanning — the grid IS the page.

import { useState } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import type { InspectionCase, PageNode, Section } from "./evidenceModel";
import {
  BoundaryStrip,
  CoverageChip,
  ProvenanceChip,
  SectionBodyView,
  toneClass,
} from "./evidenceVocabulary";

/**
 * Card honesty law (EVALUATION.md / ADR-0075): rendered rows ⊆ declared
 * coverage, with the difference always counted on screen. Unfocused
 * collection cards therefore show whole rows plus a counted cut row — never
 * a blind pixel clamp — and only short-form bodies take the capped fade.
 */
const PREVIEW_ROWS = 3;

function AccountCard({
  section,
  focused,
  onToggleFocus,
  onDrill,
}: {
  section: Section;
  focused: boolean;
  onToggleFocus(): void;
  onDrill(pageId: string): void;
}) {
  const body = section.body;
  const hiddenRows =
    body.kind === "collection" && !focused
      ? Math.max(0, body.rows.length - PREVIEW_ROWS)
      : 0;
  const shownBody =
    body.kind === "collection" && hiddenRows > 0
      ? { ...body, rows: body.rows.slice(0, PREVIEW_ROWS) }
      : body;
  const capped = !focused && body.kind !== "collection";
  return (
    <article className={`ump-c-card ${toneClass(section.tone)}${focused ? " is-focused" : ""}`}>
      <button type="button" className="ump-c-card__header" onClick={onToggleFocus}>
        <span className="ump-c-card__icon" aria-hidden="true">
          <WorkbenchIcon name={section.icon} />
        </span>
        <span className="ump-c-card__title">{section.title}</span>
        <CoverageChip coverage={section.coverage} />
        <span className="ump-c-card__focus" aria-hidden="true">
          <WorkbenchIcon name={focused ? "restore" : "maximize"} />
        </span>
      </button>
      <div className={`ump-c-card__body${capped ? " is-capped" : ""}`}>
        <SectionBodyView body={shownBody} onDrill={onDrill} dense={!focused} />
        {hiddenRows > 0 ? (
          <button type="button" className="ump-c-card__cut" onClick={onToggleFocus}>
            +{hiddenRows} more retained in this window — focus to view
          </button>
        ) : null}
      </div>
      <footer className="ump-c-card__footer">
        <ProvenanceChip provenance={section.provenance} />
        {section.question ? <span className="ump-c-card__question">{section.question}</span> : null}
      </footer>
    </article>
  );
}

export function VariantC({
  kase,
  page,
  onDrill,
}: {
  kase: InspectionCase;
  page: PageNode;
  onDrill(pageId: string): void;
}) {
  const [focusedId, setFocusedId] = useState<string | null>(null);

  return (
    <div className="ump-variant ump-variant-c">
      <header className={`ump-c-bar ${toneClass(page.tone)}`}>
        <span className="ump-c-bar__emblem" aria-hidden="true">
          <WorkbenchIcon name={page.icon} />
        </span>
        <span className="ump-identity__eyebrow">{page.kindLabel}</span>
        <h1 className="ump-c-bar__name">{page.name}</h1>
        {page.address ? <span className="ump-c-bar__address">{page.address}</span> : null}
      </header>

      <div className="ump-c-grid">
        {/* Claims are a full-width band, not track peers of section cards
            (audit IS4): short claim cells and tall account cards must not
            share grid row sizing. */}
        <div className="ump-c-claims-band" role="list">
          {page.claims.map((claim) => {
            const cell = (
              <>
                <span className={`ump-c-claim__icon ${toneClass(claim.tone)}`} aria-hidden="true">
                  <WorkbenchIcon name={claim.icon} />
                </span>
                <span className="ump-c-claim__label">{claim.label}</span>
                <strong className="ump-c-claim__value">{claim.value}</strong>
                {claim.of ? <span className="ump-c-claim__of">{claim.of}</span> : null}
              </>
            );
            return claim.drill ? (
              <button
                key={claim.id}
                type="button"
                role="listitem"
                className={`ump-c-claim is-drill ${toneClass(claim.tone)}`}
                onClick={() => onDrill(claim.drill!)}
              >
                {cell}
              </button>
            ) : (
              <div key={claim.id} role="listitem" className={`ump-c-claim ${toneClass(claim.tone)}`}>
                {cell}
              </div>
            );
          })}
        </div>

        {page.sections.map((section) => (
          <AccountCard
            key={section.id}
            section={section}
            focused={focusedId === section.id}
            onToggleFocus={() =>
              setFocusedId((current) => (current === section.id ? null : section.id))
            }
            onDrill={onDrill}
          />
        ))}

        {page.children?.length ? (
          <article className="ump-c-card ump-c-card--children ump-tone-file">
            <div className="ump-c-card__header is-static">
              <span className="ump-c-card__icon" aria-hidden="true">
                <WorkbenchIcon name="outline" />
              </span>
              <span className="ump-c-card__title">{page.childrenLabel ?? "Retained children"}</span>
            </div>
            <div className="ump-c-card__body">
              <ul className="ump-c-children">
                {page.children.map((childId) => {
                  const child = kase.pages[childId];
                  if (!child) return null;
                  return (
                    <li key={childId}>
                      <button
                        type="button"
                        className={toneClass(child.tone)}
                        onClick={() => onDrill(childId)}
                      >
                        <WorkbenchIcon name={child.icon} />
                        <span>{child.name}</span>
                        <em>{child.kindLabel}</em>
                        <WorkbenchIcon name="chevron" />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          </article>
        ) : null}
      </div>

      <BoundaryStrip page={page} />
    </div>
  );
}
