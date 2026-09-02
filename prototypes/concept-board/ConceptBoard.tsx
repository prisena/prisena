import { useMemo, type ReactNode } from "react";
import { PrototypeBaseline, useSurfaceTone } from "../harness/PrototypeHarness";
import { ALL_CURRENT_NODES, ROLES, ROLE_ORDER, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";
import { TARGETS } from "../product-document-icons/ProductDocumentIconsPrototype";
import { CODEC_META, CodecCore, ENCODING_META, EncodingCore, TYPE_META, TypeCore } from "../storage-semantic-glyphs/StorageSemanticGlyphsPrototype";
import { DecidedTargetMark } from "../mark-sheet/decidedTargetMark";
import { deriveTargetColour } from "../mark-sheet/deriveTargetColour";

// The grammar, not the inventory.
//
// `mark-sheet` already shows all 110 marks at once, and it answers "is this set
// complete and does anything collide". It cannot answer the question a person
// actually asks first, which is what the language *is* — what each layer spends,
// what it deliberately does not, and why a row of them reads the way it does.
//
// So this page states each rule and puts the evidence for it directly beside the
// sentence, at the size the product renders. Nothing here is a new decision;
// every claim is one of ADR-0087 through 0092 with its specimens attached.

const SURFACE = { dark: "#191a1b", light: "#fafafd" } as const;
const PROFILE_SIZES = [12, 16, 24, 32] as const;

/** A believable Parquet schema table, typed off the meta records it reads. */
const SCHEMA_ROWS: ReadonlyArray<{
  col: string;
  type: keyof typeof TYPE_META;
  encoding: keyof typeof ENCODING_META;
  codec: keyof typeof CODEC_META;
}> = [
  { col: "customer_id", type: "number", encoding: "dictionary", codec: "zstd" },
  { col: "ordered_at", type: "temporal", encoding: "delta", codec: "zstd" },
  { col: "payload", type: "binary", encoding: "plain", codec: "snappy" },
  { col: "is_paid", type: "boolean", encoding: "rle", codec: "snappy" },
];

/**
 * The storage cores are SVG children, not standalone marks.
 *
 * `TypeCore` and its siblings return the geometry that goes inside an <svg>,
 * which is why every other surface wraps them. Rendered bare they become
 * unknown HTML elements — React says so, and the layout goes with them. The
 * namespace token is set here rather than inherited, because storage spends one
 * colour per namespace and that is the whole of its colour budget.
 */
function StorageMark({
  core,
  family,
  size,
}: {
  core: "type" | "encoding" | "codec";
  family: string;
  size: number;
}): ReactNode {
  const { tone } = useSurfaceTone();
  const meta =
    core === "type"
      ? TYPE_META[family as keyof typeof TYPE_META]
      : core === "encoding"
        ? ENCODING_META[family as keyof typeof ENCODING_META]
        : CODEC_META[family as keyof typeof CODEC_META];
  return (
    <svg
      className="cb-storage"
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      aria-hidden="true"
      focusable="false"
    >
      <g
        fill="none"
        stroke={tone === "light" ? meta.light : meta.dark}
        strokeWidth={size <= 12 ? 1.3 : size >= 32 ? 1.45 : 1.25}
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        {core === "type" && <TypeCore family={family as keyof typeof TYPE_META} size={size} />}
        {core === "encoding" && <EncodingCore family={family as keyof typeof ENCODING_META} size={size} />}
        {core === "codec" && <CodecCore family={family as keyof typeof CODEC_META} size={size} />}
      </g>
    </svg>
  );
}

function Rule({ n, title, children, proof }: { n: string; title: string; children: ReactNode; proof: ReactNode }): ReactNode {
  return (
    <article className="cb-rule">
      <div className="cb-rule-text">
        <span className="cb-rule-n">{n}</span>
        <h3>{title}</h3>
        <p>{children}</p>
      </div>
      <div className="cb-rule-proof">{proof}</div>
    </article>
  );
}

function Board(): ReactNode {
  const { tone } = useSurfaceTone();
  const surface = SURFACE[tone];
  const colour = (seed: string) => deriveTargetColour(seed, surface, 4.5);

  const shipping = TARGETS.filter((t) => t.support === "current");
  const roster = TARGETS.filter((t) => t.support === "future");

  // Which nodes draw each silhouette, so the sharing rule can show its own work.
  const byGlyph = useMemo(() => {
    const m = new Map<string, typeof ALL_CURRENT_NODES>();
    for (const n of ALL_CURRENT_NODES) m.set(n.glyphId, [...(m.get(n.glyphId) ?? []), n] as typeof ALL_CURRENT_NODES);
    return m;
  }, []);
  const shared = useMemo(
    () => [...byGlyph.entries()].filter(([, ns]) => ns.length > 1).sort((a, b) => b[1].length - a[1].length),
    [byGlyph],
  );
  const glyphCount = byGlyph.size;

  // One format's whole node set, to show the constraint that replaced
  // one-drawing-per-node.
  const hudi = ALL_CURRENT_NODES.filter((n) => n.format === "hudi");
  const parquet = ALL_CURRENT_NODES.filter((n) => n.format === "parquet");

  return (
    <div className="cb">
      <header className="cb-head">
        <span>Semantic marks · the grammar</span>
        <h1>Three layers, and what each is allowed to spend</h1>
        <p>
          Every mark in the product belongs to exactly one of three namespaces, and the whole design
          is the rule about what each may use to tell things apart. Identity may spend colour and
          letters. Structure may spend neither and has only its outline. Storage has not been
          decided — the earlier claim here, that it spends one shared token per namespace, was a
          proposal written as though it were settled, and the prototype in fact proposes a colour
          per family. What makes a row readable is that the layers do not compete for one channel,
          and the third layer has not yet been told which channel is its.
        </p>
      </header>

      <section className="cb-layers">
        {[
          {
            key: "target",
            ns: "target.*",
            title: "Identity",
            n: `${TARGETS.length} marks`,
            spends: "Its own hue, derived per surface, and two letters inside a frame.",
            withholds: "Nothing — this is the one layer that is meant to be loud.",
            specimen: (
              <span className="cb-strip">
                {shipping.slice(0, 5).map((t) => (
                  <DecidedTargetMark key={t.id} mnemonic={t.mnemonic} fill={colour(t.candidateColor)} size={24} />
                ))}
              </span>
            ),
          },
          {
            key: "structure",
            ns: "structure.*",
            title: "Structure",
            n: `${ALL_CURRENT_NODES.length} nodes · ${glyphCount} silhouettes`,
            spends: "Outline only. The silhouette and the exact native term are the whole identity.",
            withholds: "Colour. A tree row full of these stays quiet under the one coloured mark above it.",
            specimen: (
              <span className="cb-strip">
                {parquet.slice(1, 6).map((n) => (
                  <StructureGlyph key={n.id} node={n} size={24} monochrome />
                ))}
              </span>
            ),
          },
          {
            key: "storage",
            ns: "storage.*",
            title: "Storage semantics",
            n: "29 marks · not settled",
            spends: "Undecided. The prototype proposes a colour per family — 7, 8 and 14 — and its own README says the split stays provisional until the global colours are locked.",
            withholds: "Nothing yet, which is the point: this is the one namespace whose budget has never been settled.",
            specimen: (
              <span className="cb-strip">
                <StorageMark core="type" family="number" size={24} />
                <StorageMark core="type" family="temporal" size={24} />
                <StorageMark core="encoding" family="dictionary" size={24} />
                <StorageMark core="encoding" family="rle" size={24} />
                <StorageMark core="codec" family="zstd" size={24} />
              </span>
            ),
          },
        ].map((l) => (
          <div className={`cb-layer is-${l.key}`} key={l.key}>
            <header>
              <code>{l.ns}</code>
              <strong>{l.title}</strong>
              <small>{l.n}</small>
            </header>
            {l.specimen}
            <dl>
              <dt>spends</dt>
              <dd>{l.spends}</dd>
              <dt>withholds</dt>
              <dd>{l.withholds}</dd>
            </dl>
          </div>
        ))}
      </section>

      <section className="cb-section">
        <h2>How a row reads</h2>
        <p className="cb-lede">
          The three layers meet on one screen and never in one mark. Identity sits once at the top,
          in colour. Structure runs down the tree in neutral line. Storage waits in the schema table,
          where it describes values rather than objects.
        </p>
        <div className="cb-compose">
          <div className="cb-tree">
            <div className="cb-tree-head">
              <DecidedTargetMark mnemonic="PQ" fill={colour(TARGETS[0].candidateColor)} size={16} />
              <strong>orders_2026.parquet</strong>
              <em>identity · once, in colour</em>
            </div>
            {parquet.slice(0, 7).map((n) => (
              <div className="cb-tree-row" key={n.id} style={{ paddingLeft: 14 + n.depth * 15 }}>
                <StructureGlyph node={n} size={16} monochrome />
                <span className="cb-term">{n.term}</span>
                <span className="cb-native">{n.nativeKind}</span>
              </div>
            ))}
            <p className="cb-note">structure · neutral, all the way down</p>
          </div>
          <div className="cb-schema">
            <div className="cb-schema-head">
              <span>column</span>
              <span>type</span>
              <span>encoding</span>
              <span>codec</span>
            </div>
            {SCHEMA_ROWS.map((r) => (
              <div className="cb-schema-row" key={r.col}>
                <span className="cb-col">{r.col}</span>
                <span><StorageMark core="type" family={r.type} size={14} /> {TYPE_META[r.type].label}</span>
                <span><StorageMark core="encoding" family={r.encoding} size={14} /> {ENCODING_META[r.encoding].label}</span>
                <span><StorageMark core="codec" family={r.codec} size={14} /> {CODEC_META[r.codec].label}</span>
              </div>
            ))}
            <p className="cb-note">storage · one token per namespace, in the table</p>
          </div>
        </div>
      </section>

      <section className="cb-section">
        <h2>Five rules, and the evidence for each</h2>

        <Rule
          n="01"
          title="Identity has weight; structure is quiet"
          proof={
            <span className="cb-proof-row">
              <span className="cb-proof-cell">
                <DecidedTargetMark mnemonic="PQ" fill={colour(TARGETS[0].candidateColor)} size={16} />
                <i>target</i>
              </span>
              <span className="cb-proof-cell">
                <span className="cb-proof-inline">
                  {parquet.slice(1, 5).map((n) => (
                    <StructureGlyph key={n.id} node={n} size={16} monochrome />
                  ))}
                </span>
                <i>structure</i>
              </span>
            </span>
          }
        >
          The format is one fact per open file and the reader needs it once; the structure is
          hundreds of rows and the reader scans it. So identity takes the enclosure and the hue, and
          structure takes neither — <b>ADR-0088</b>. Hue was measured off the structure marks, not
          merely reduced: a Structure Role no longer resolves to a colour in a tree row at all.
        </Rule>

        <Rule
          n="02"
          title="The mnemonic lives inside the icon, and the frame goes at 12px"
          proof={
            <span className="cb-proof-row">
              {PROFILE_SIZES.map((s) => (
                <span className="cb-proof-cell" key={s}>
                  <DecidedTargetMark mnemonic="OR" fill={colour(TARGETS[1].candidateColor)} size={s} />
                  <i>{s}px</i>
                </span>
              ))}
            </span>
          }
        >
          Colour alone does not separate fourteen formats, so each carries two letters —{" "}
          <b>ADR-0089</b>. The container is a frame rather than a filled block, because a column of
          filled blocks is louder than a tree can carry. At the compact size the frame is dropped and
          the letters stand bare: measured cap height forces a choice between the container and the
          second letter, and the second letter wins.
        </Rule>

        <Rule
          n="03"
          title="A concept gets one silhouette, whichever format owns it"
          proof={
            <span className="cb-shared">
              {shared.slice(0, 4).map(([g, ns]) => (
                <span className="cb-shared-row" key={g}>
                  <StructureGlyph node={ns[0]} size={16} monochrome />
                  <code>{g.replace(/^(local|codicon):/, "")}</code>
                  <i>{[...new Set(ns.map((n) => n.format))].join(" · ")}</i>
                </span>
              ))}
            </span>
          }
        >
          An Iceberg Snapshot is a Paimon Snapshot; the format is already carried by the icon above
          it — <b>ADR-0092</b>. Sharing took the three new formats from 23 drawings to 7 and kept the
          silhouette space at {glyphCount} rather than 66. {shared.length} silhouettes now serve more
          than one node.
        </Rule>

        <Rule
          n="04"
          title="…but no two node kinds of one format may share"
          proof={
            <span className="cb-proof-grid">
              {hudi.map((n) => (
                <span className="cb-proof-cell" key={n.id}>
                  <StructureGlyph node={n} size={16} monochrome />
                  <i>{n.nativeKind.split(".")[1]}</i>
                </span>
              ))}
            </span>
          }
        >
          Sharing across formats is free because nodes from two formats are never siblings — a
          Parquet tree holds only Parquet nodes. Within one format they stand side by side, so all{" "}
          {hudi.length} Hudi kinds are distinct, and every pair of the {glyphCount} silhouettes
          clears 25% apart at presentation size.
        </Rule>

        <Rule
          n="05"
          title="Each namespace declares its own Render Profile set"
          proof={
            <span className="cb-profiles">
              <span className="cb-proof-row">
                {PROFILE_SIZES.map((s) => (
                  <span className="cb-proof-cell" key={s}>
                    <DecidedTargetMark mnemonic="AV" fill={colour(TARGETS[2].candidateColor)} size={s} />
                  </span>
                ))}
                <i>identity · 2 profiles</i>
              </span>
              <span className="cb-proof-row">
                {PROFILE_SIZES.map((s) => (
                  <span className="cb-proof-cell" key={s}>
                    <StructureGlyph node={parquet[1]} size={s} monochrome />
                  </span>
                ))}
                <i>structure · 1</i>
              </span>
              <span className="cb-proof-row">
                {PROFILE_SIZES.map((s) => (
                  <span className="cb-proof-cell" key={s}>
                    <StorageMark core="codec" family="zstd" size={s} />
                  </span>
                ))}
                <i>storage · 4</i>
              </span>
            </span>
          }
        >
          <b>ADR-0087</b> forbids implicit scaling, so every profile costs another drawing of every
          mark. <b>ADR-0090</b> therefore sets the count per namespace by measurement rather than by
          taste: identity changes construction at 12px and nowhere else, structure changes nowhere,
          and storage cores branch on size three times. Two, one and four — 187 renditions rather
          than a uniform 344.
        </Rule>
      </section>

      <section className="cb-section">
        <h2>Where each layer stands</h2>
        <div className="cb-status">
          <div>
            <strong>{shipping.length}</strong>
            <span>formats shipping, each with an authored mnemonic and a derived colour</span>
            <span className="cb-chips">
              {shipping.map((t) => (
                <DecidedTargetMark key={t.id} mnemonic={t.mnemonic} fill={colour(t.candidateColor)} size={16} />
              ))}
            </span>
          </div>
          <div>
            <strong>{roster.length}</strong>
            <span>on the roster, drawn but not reachable</span>
            <span className="cb-chips">
              {roster.map((t) => (
                <DecidedTargetMark key={t.id} mnemonic={t.mnemonic} fill={colour(t.candidateColor)} size={16} />
              ))}
            </span>
          </div>
          <div>
            <strong>{ROLE_ORDER.length + 1}</strong>
            <span>Structure Roles, including the one for a kind the vocabulary does not name</span>
            <span className="cb-chips cb-roles">
              {[...ROLE_ORDER, "other" as const].map((r) => (
                <i key={r}>{ROLES[r].label}</i>
              ))}
            </span>
          </div>
        </div>
        <p className="cb-lede cb-caveat">
          None of this is in the product yet. The app still draws document outlines for the file
          formats, a square for Paimon and a hexagon for Iceberg, and there is no compiled registry —
          the marks live here, in the prototypes, and ADR-0092 says so in as many words.
        </p>
      </section>
    </div>
  );
}

export function ConceptBoardPrototype(): ReactNode {
  return (
    <PrototypeBaseline defaultTone="dark">
      <Board />
    </PrototypeBaseline>
  );
}
