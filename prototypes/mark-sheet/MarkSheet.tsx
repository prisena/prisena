import { useMemo, useState, type CSSProperties, type ReactNode } from "react";
import { PrototypeBaseline, useSurfaceTone } from "../harness/PrototypeHarness";
import {
  ALL_CURRENT_NODES,
  ROLES,
  ROLE_ORDER,
  StructureGlyph,
} from "../data-format-icons/DataFormatIconsPrototype";
import { TARGETS } from "../product-document-icons/ProductDocumentIconsPrototype";
import { DecidedTargetMark } from "./decidedTargetMark";
import { deriveTargetColour } from "./deriveTargetColour";
import {
  CODEC_META,
  CodecCore,
  ENCODING_META,
  EncodingCore,
  TYPE_META,
  TypeCore,
} from "../storage-semantic-glyphs/StorageSemanticGlyphsPrototype";

// Every mark the Semantic Mark System needs, on one sheet, at one size, so the
// set can be signed off as a set. The geometry is imported from the prototypes
// that authored it rather than transcribed, so what is approved here is exactly
// what those spikes drew.
//
// ADR-0095 and ADR-0096 decided the language: a Target Icon is a framed
// two-letter mnemonic that owns its colour, a Structure Glyph is neutral line
// art, and the two are told apart by enclosure rather than weight. That is why
// the structure section renders monochrome by default and the target section
// does not — the sheet shows the decision, not a menu.

// The real sidebar surfaces from src/styles/tokens.css. The mnemonic is knocked
// out in whichever one the mark is sitting on, so both are needed here.
const SURFACE = { dark: "#191a1b", light: "#fafafd" } as const;

type Size = 12 | 16 | 24 | 32;
const SIZES: readonly Size[] = [12, 16, 24, 32];

/**
 * One mark as it actually ships: the glyph and the exact term it is locked to,
 * at the product's own 13px row type and 5px gap.
 *
 * The earlier version of this sheet set names in its own 12px semibold, which
 * made the marks look like a chart of specimens rather than the pairings the
 * product renders. That mattered more once ADR-0095 took hue away from Structure
 * Role: with colour gone from the tree, the adjacent text carries more of the
 * identity than it used to, so a sheet that hides the text is checking the wrong
 * thing. `docs/research/data-format-and-structure-icons.md` states the rule the
 * lockup makes visible — the icon expresses node kind, the text carries the
 * exact term, and colour may reinforce a category but never replace its label.
 */
function Row({ id, name, detail, children }: { id: string; name: string; detail?: string; children: ReactNode }) {
  return (
    <li className="ms-item">
      <span className="ms-lockup">
        <span className="ms-mark">{children}</span>
        <span className="ms-term">{name}</span>
      </span>
      <span className="ms-copy">
        <code>{id}</code>
        {detail ? <small>{detail}</small> : null}
      </span>
    </li>
  );
}

function StorageMark({
  domain,
  family,
  size,
  meta,
}: {
  domain: "type" | "encoding" | "codec";
  family: string;
  size: Size;
  meta: { label: string; dark: string; light: string };
}) {
  const { tone } = useSurfaceTone();
  const stroke = tone === "light" ? meta.light : meta.dark;
  return (
    <svg
      className="ms-storage-glyph"
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      style={{ "--ms-stroke": stroke } as CSSProperties}
      aria-hidden="true"
      focusable="false"
    >
      <g>
        {domain === "type" && <TypeCore family={family as never} size={size} />}
        {domain === "encoding" && <EncodingCore family={family as never} size={size} />}
        {domain === "codec" && <CodecCore family={family as never} size={size} />}
      </g>
    </svg>
  );
}

function Section({
  eyebrow,
  title,
  note,
  textRule,
  count,
  children,
}: {
  eyebrow: string;
  title: string;
  note: string;
  /** What the mark is locked to in text, and whether it may ever appear alone. */
  textRule: string;
  count: number;
  children: ReactNode;
}) {
  return (
    <section className="ms-section">
      <header>
        <span>{eyebrow}</span>
        <h2>{title}</h2>
        <p>{note}</p>
        <p className="ms-text-rule">
          <b>Text</b> {textRule}
        </p>
        <b className="ms-count">{count} marks</b>
      </header>
      {children}
    </section>
  );
}

function Sheet(): ReactNode {
  const { tone, setTone } = useSurfaceTone();
  const [size, setSize] = useState<Size>(16);
  const [colourOff, setColourOff] = useState(false);
  const [textOff, setTextOff] = useState(false);

  const current = useMemo(() => TARGETS.filter((t) => t.support === "current"), []);
  const future = useMemo(() => TARGETS.filter((t) => t.support !== "current"), []);
  const byRole = useMemo(
    () =>
      ROLE_ORDER.map((role) => ({
        role,
        meta: ROLES[role],
        nodes: ALL_CURRENT_NODES.filter((n) => n.role === role),
      })).filter((g) => g.nodes.length > 0),
    [],
  );
  const orphaned = useMemo(
    () => ALL_CURRENT_NODES.filter((n) => !ROLE_ORDER.includes(n.role as never)),
    [],
  );

  // Roles the fixtures have no specimen for. `other` is the only one, and it is
  // deliberately unspecimened: it means "a Native Kind outside the vocabulary",
  // so inventing a fixture for it would make the atlas's "0 current unknown
  // fallbacks" claim false. It still needs an authored rendition — ADR-0094
  // forbids a mark that resolves by falling through — so the sheet shows it here
  // rather than leaving the set one mark short of complete.
  const unspecimened = useMemo(
    () =>
      ROLE_ORDER.filter((role) => !ALL_CURRENT_NODES.some((n) => n.role === role))
        .concat(ALL_CURRENT_NODES.some((n) => n.role === "other") ? [] : (["other"] as never[]))
        .map((role) => ({
          role,
          meta: ROLES[role],
          node: {
            id: `synthetic.${role}`,
            format: "parquet",
            role,
            nativeKind: `structure.role.${role}`,
            term: ROLES[role].label,
            detail: ROLES[role].description,
            glyphId: `local:role-${role}`,
            depth: 0,
            placement: "retained-object",
            evidence: "complete",
          } as (typeof ALL_CURRENT_NODES)[number],
        })),
    [],
  );

  const total =
    TARGETS.length +
    ALL_CURRENT_NODES.length +
    1 + // structure.role.other, authored but deliberately unspecimened

    Object.keys(TYPE_META).length +
    Object.keys(ENCODING_META).length +
    Object.keys(CODEC_META).length;

  return (
    <div className={`ms-sheet${colourOff ? " is-colourless" : ""}${textOff ? " is-textless" : ""}`}>
      <header className="ms-page-head">
        <span>Semantic Mark System · complete sheet</span>
        <h1>Every mark, once</h1>
        <p>
          The whole vocabulary on one page, drawn by the prototypes that authored it. Approve or
          reject them as a set — a mark that only works next to its own siblings has not been
          checked. The language is decided: a target is its two-letter mnemonic inside a frame,
          structure is neutral line art, and the two tiers are told apart by enclosure rather than
          by weight.
        </p>
        <div className="ms-controls">
          <span>Surface</span>
          <button type="button" aria-pressed={tone === "light"} onClick={() => setTone(tone === "light" ? "dark" : "light")}>
            Light
          </button>
          <span>Size</span>
          {SIZES.map((s) => (
            <button key={s} type="button" aria-pressed={size === s} onClick={() => setSize(s)}>
              {s}px
            </button>
          ))}
          <span>Strip</span>
          <button type="button" aria-pressed={colourOff} onClick={() => setColourOff((v) => !v)}>
            Colour
          </button>
          <button type="button" aria-pressed={textOff} onClick={() => setTextOff((v) => !v)}>
            Text
          </button>
          <span className="ms-total">{total} marks total</span>
        </div>
      </header>

      <Section
        eyebrow="Product Identity · owns its colour"
        title="Target identity"
        note="A framed two-letter mnemonic. The letters carry identity because hue alone does not separate the formats, and the container is an outline rather than a fill so a column of them stays quiet in a dense tree. The frame is dropped at 12px, where measured cap height forces a choice between the container and the second letter. Both frame and letters take one derived value per tone, held to 4.5:1 because a thin stroke has far less area than a fill."
        textRule="Always locked to the canonical project name, or to the file name in a tree row. The mnemonic inside the mark is not that label — it is a compact identity cue, and the format research still makes the visible name mandatory while the trademark research requires the canonical form wherever text identifies the target."
        count={TARGETS.length}
      >
        <h3 className="ms-sub">Current — shipping today</h3>
        <ul className="ms-grid">
          {current.map((t) => (
            <Row key={t.id} id={t.id} name={t.name} detail={`${t.classLabel} · ${t.mnemonic}`}>
              <DecidedTargetMark
                mnemonic={t.mnemonic}
                fill={deriveTargetColour(t.candidateColor, SURFACE[tone], 4.5)}
                size={size}
              />
            </Row>
          ))}
        </ul>
        <h3 className="ms-sub">Roster — not yet supported</h3>
        <ul className="ms-grid">
          {future.map((t) => (
            <Row key={t.id} id={t.id} name={t.name} detail={`${t.classLabel} · ${t.mnemonic}`}>
              <DecidedTargetMark
                mnemonic={t.mnemonic}
                fill={deriveTargetColour(t.candidateColor, SURFACE[tone], 4.5)}
                size={size}
              />
            </Row>
          ))}
        </ul>
      </Section>

      <Section
        eyebrow="Structure Role · spends no hue"
        title="Structure — Native Kind silhouettes"
        note="Grouped by the Structure Role that owns the meaning. Native Kind owns the silhouette and the visible term; the role no longer resolves to a rendered colour in a tree row."
        textRule="Locked to the exact native term shown here — “Row Group 0”, not “group”. ADR-0095 took hue off these marks, so silhouette and term together are the whole identity. Press Text to see what forty-three silhouettes carry on their own."
        count={ALL_CURRENT_NODES.length}
      >
        {byRole.map((group) => (
          <div key={group.role} className="ms-role">
            <h3 className="ms-sub">
              {group.meta.label} <code>{group.meta.semanticId}</code>
            </h3>
            <ul className="ms-grid">
              {group.nodes.map((node) => (
                <Row key={node.id} id={node.nativeKind} name={node.term} detail={node.detail}>
                  <StructureGlyph node={node} size={size} monochrome />
                </Row>
              ))}
            </ul>
          </div>
        ))}
        {unspecimened.map((entry) => (
          <div key={entry.role} className="ms-role">
            <h3 className="ms-sub">
              {entry.meta.label} <code>{entry.meta.semanticId}</code>
            </h3>
            <ul className="ms-grid">
              <Row
                id={entry.node.nativeKind}
                name={entry.meta.label}
                detail="No specimen by design — the vocabulary's own gap"
              >
                <StructureGlyph node={entry.node} size={size} monochrome />
              </Row>
            </ul>
          </div>
        ))}
        {orphaned.length > 0 && (
          <div className="ms-role">
            <h3 className="ms-sub">Unordered roles</h3>
            <ul className="ms-grid">
              {orphaned.map((node) => (
                <Row key={node.id} id={node.nativeKind} name={node.term} detail={node.role}>
                  <StructureGlyph node={node} size={size} monochrome />
                </Row>
              ))}
            </ul>
          </div>
        )}
      </Section>

      <Section
        eyebrow="Still open · not decided by ADR-0095"
        title="Storage semantics"
        note="These live in the schema table, not the tree, so ADR-0095 did not reach them. Three namespaces, three silhouette families: a value core, a flow motif, a compression clamp."
        textRule="Locked to the exact source token, which is the evidence itself — INT32, Timestamp { unit: MICROS }, ZSTD. The family label shown here is orientation; the prototype’s own rule is that the exact token stays visible beside the mark."
        count={Object.keys(TYPE_META).length + Object.keys(ENCODING_META).length + Object.keys(CODEC_META).length}
      >
        <h3 className="ms-sub">Data Type <code>storage.data-type.*</code></h3>
        <ul className="ms-grid">
          {Object.entries(TYPE_META).map(([family, meta]) => (
            <Row key={family} id={`storage.data-type.${family}`} name={meta.label}>
              <StorageMark domain="type" family={family} size={size} meta={meta} />
            </Row>
          ))}
        </ul>
        <h3 className="ms-sub">Value Encoding <code>storage.value-encoding.*</code></h3>
        <ul className="ms-grid">
          {Object.entries(ENCODING_META).map(([family, meta]) => (
            <Row key={family} id={`storage.value-encoding.${family}`} name={meta.label}>
              <StorageMark domain="encoding" family={family} size={size} meta={meta} />
            </Row>
          ))}
        </ul>
        <h3 className="ms-sub">Compression Codec <code>storage.compression-codec.*</code></h3>
        <ul className="ms-grid">
          {Object.entries(CODEC_META).map(([family, meta]) => (
            <Row key={family} id={`storage.compression-codec.${family}`} name={meta.label}>
              <StorageMark domain="codec" family={family} size={size} meta={meta} />
            </Row>
          ))}
        </ul>
      </Section>
    </div>
  );
}

export function MarkSheetPrototype(): ReactNode {
  return (
    <PrototypeBaseline defaultTone="dark">
      <Sheet />
    </PrototypeBaseline>
  );
}
