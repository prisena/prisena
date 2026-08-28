import { useMemo, useState, type CSSProperties, type ReactNode } from "react";
import { PrototypeBaseline, useSurfaceTone } from "../harness/PrototypeHarness";
import {
  ALL_CURRENT_NODES,
  ROLES,
  ROLE_ORDER,
  StructureGlyph,
} from "../data-format-icons/DataFormatIconsPrototype";
import { TARGETS, TargetMark } from "../product-document-icons/ProductDocumentIconsPrototype";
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
// ADR-0076 decided the language: a Target Icon carries weight and owns its fill;
// a Structure Glyph is neutral line art. That is why the structure section
// renders monochrome by default and the target section does not — the sheet
// shows the decision, not a menu.

type Size = 12 | 16 | 24 | 32;
const SIZES: readonly Size[] = [12, 16, 24, 32];

function Row({ id, name, detail, children }: { id: string; name: string; detail?: string; children: ReactNode }) {
  return (
    <li className="ms-item">
      <span className="ms-mark">{children}</span>
      <span className="ms-copy">
        <strong>{name}</strong>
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
  count,
  children,
}: {
  eyebrow: string;
  title: string;
  note: string;
  count: number;
  children: ReactNode;
}) {
  return (
    <section className="ms-section">
      <header>
        <span>{eyebrow}</span>
        <h2>{title}</h2>
        <p>{note}</p>
        <b>{count} marks</b>
      </header>
      {children}
    </section>
  );
}

function Sheet(): ReactNode {
  const { tone, setTone } = useSurfaceTone();
  const [size, setSize] = useState<Size>(16);
  const [colourOff, setColourOff] = useState(false);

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

  const total =
    TARGETS.length +
    ALL_CURRENT_NODES.length +
    Object.keys(TYPE_META).length +
    Object.keys(ENCODING_META).length +
    Object.keys(CODEC_META).length;

  return (
    <div className={`ms-sheet${colourOff ? " is-colourless" : ""}`}>
      <header className="ms-page-head">
        <span>Semantic Mark System · complete sheet</span>
        <h1>Every mark, once</h1>
        <p>
          The whole vocabulary on one page, drawn by the prototypes that authored it. Approve or
          reject them as a set — a mark that only works next to its own siblings has not been
          checked. ADR-0076 already decided the language: targets carry weight and own their fill,
          structure is neutral line art.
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
          <span className="ms-total">{total} marks total</span>
        </div>
      </header>

      <Section
        eyebrow="Product Identity · owns its fill"
        title="Target identity"
        note="Weighted: a filled block with the class silhouette knocked out. Colours are candidate seeds, not decisions — the colour topology work still owns the values."
        count={TARGETS.length}
      >
        <h3 className="ms-sub">Current — shipping today</h3>
        <ul className="ms-grid">
          {current.map((t) => (
            <Row key={t.id} id={t.id} name={t.name} detail={`${t.classLabel} · ${t.mnemonic}`}>
              <TargetMark target={t} profile={16} displaySize={size} family="tile" showMnemonic={false} />
            </Row>
          ))}
        </ul>
        <h3 className="ms-sub">Roster — not yet supported</h3>
        <ul className="ms-grid">
          {future.map((t) => (
            <Row key={t.id} id={t.id} name={t.name} detail={`${t.classLabel} · ${t.mnemonic}`}>
              <TargetMark target={t} profile={16} displaySize={size} family="tile" showMnemonic={false} />
            </Row>
          ))}
        </ul>
      </Section>

      <Section
        eyebrow="Structure Role · spends no hue"
        title="Structure — Native Kind silhouettes"
        note="Grouped by the Structure Role that owns the meaning. Native Kind owns the silhouette and the visible term; the role no longer resolves to a rendered colour in a tree row."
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
        eyebrow="Still open · not decided by ADR-0076"
        title="Storage semantics"
        note="These live in the schema table, not the tree, so ADR-0076 did not reach them. Three namespaces, three silhouette families: a value core, a flow motif, a compression clamp."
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
