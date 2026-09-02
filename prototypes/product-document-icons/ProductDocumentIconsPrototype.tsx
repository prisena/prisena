import {
  useId,
  useMemo,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness, useSurfaceTone } from "../harness/PrototypeHarness";

type VariantKey = "A" | "B" | "C";
type SurfaceTone = "dark" | "light";
type TargetClass = "file" | "table-lake" | "platform" | "database" | "engine" | "kv-store";
type SupportState = "current" | "future";
type TargetFamily = "fan" | "native" | "tile";
type MarkState = "idle" | "selected" | "muted" | "disabled";
type TargetProfile = 12 | 16 | 24 | 32;
type DocumentProfile = 16 | 32 | 128 | 256 | 512;
type TargetId =
  | "target.apache-parquet"
  | "target.apache-orc"
  | "target.apache-avro"
  | "target.csv"
  | "target.apache-paimon"
  | "target.apache-iceberg"
  | "target.apache-hudi"
  | "target.delta-lake"
  | "target.lancedb"
  | "target.vortex"
  | "target.nimble"
  | "target.velox"
  | "target.leveldb"
  | "target.rocksdb";

interface FinderDocumentIdentity {
  readonly id: string;
  readonly label: string;
  readonly extensions: readonly string[];
  readonly sampleName: string;
}

interface TargetIdentity {
  readonly id: TargetId;
  readonly name: string;
  readonly shortName: string;
  readonly mnemonic: string;
  readonly targetClass: TargetClass;
  readonly classLabel: string;
  readonly classification: string;
  readonly support: SupportState;
  readonly sourceSeed: string | null;
  readonly sourcePalette?: readonly string[];
  readonly candidateColor: string;
  readonly seedSource: "observed-reference-seed" | "prisena-authored";
  readonly sourceNote: string;
  readonly finderDocument?: FinderDocumentIdentity;
}

export const TARGETS: readonly TargetIdentity[] = [
  {
    id: "target.apache-parquet",
    name: "Apache Parquet",
    shortName: "Parquet",
    mnemonic: "PQ",
    targetClass: "file",
    classLabel: "file",
    classification: "column-oriented data file format",
    support: "current",
    sourceSeed: "#55ACEE",
    candidateColor: "#55ACEE",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
    finderDocument: {
      id: "document.apache-parquet",
      label: "Apache Parquet document",
      extensions: [".parquet", ".pq"],
      sampleName: "orders.parquet",
    },
  },
  {
    id: "target.apache-orc",
    name: "Apache ORC",
    shortName: "ORC",
    mnemonic: "OR",
    targetClass: "file",
    classLabel: "file",
    classification: "self-describing columnar file format",
    support: "current",
    sourceSeed: "#63D14E",
    candidateColor: "#63D14E",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
    finderDocument: {
      id: "document.apache-orc",
      label: "Apache ORC document",
      extensions: [".orc"],
      sampleName: "events.orc",
    },
  },
  {
    id: "target.apache-avro",
    name: "Apache Avro",
    shortName: "Avro",
    mnemonic: "AV",
    targetClass: "file",
    classLabel: "file",
    classification: "serialization system / OCF",
    support: "current",
    sourceSeed: "#000094",
    candidateColor: "#000094",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
    finderDocument: {
      id: "document.apache-avro-ocf",
      label: "Apache Avro OCF document",
      extensions: [".avro"],
      sampleName: "telemetry.avro",
    },
  },
  {
    id: "target.csv",
    name: "CSV",
    shortName: "CSV",
    mnemonic: "CS",
    targetClass: "file",
    classLabel: "file",
    classification: "text interchange format",
    support: "current",
    sourceSeed: null,
    candidateColor: "#B35C32",
    seedSource: "prisena-authored",
    sourceNote: "no upstream project color; Prisena-authored candidate",
    finderDocument: {
      id: "document.csv",
      label: "CSV document",
      extensions: [".csv"],
      sampleName: "customers.csv",
    },
  },
  {
    id: "target.apache-paimon",
    name: "Apache Paimon",
    shortName: "Paimon",
    mnemonic: "PM",
    targetClass: "table-lake",
    classLabel: "table / lake",
    classification: "lake format",
    support: "current",
    sourceSeed: "#0666FF",
    candidateColor: "#0666FF",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
  },
  {
    id: "target.apache-iceberg",
    name: "Apache Iceberg",
    shortName: "Iceberg",
    mnemonic: "IB",
    targetClass: "table-lake",
    classLabel: "table",
    classification: "open table format",
    support: "current",
    sourceSeed: "#68C1EA",
    candidateColor: "#68C1EA",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
  },
  {
    id: "target.apache-hudi",
    name: "Apache Hudi",
    shortName: "Hudi",
    mnemonic: "HU",
    targetClass: "platform",
    classLabel: "platform",
    classification: "lakehouse platform",
    support: "current",
    sourceSeed: "#06376D",
    candidateColor: "#06376D",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
  },
  {
    id: "target.delta-lake",
    name: "Delta Lake",
    shortName: "Delta Lake",
    mnemonic: "DL",
    targetClass: "table-lake",
    classLabel: "table",
    classification: "storage framework / table format",
    support: "current",
    sourceSeed: "#00ADD4",
    candidateColor: "#00ADD4",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
  },
  {
    id: "target.lancedb",
    name: "LanceDB",
    shortName: "LanceDB",
    mnemonic: "LA",
    targetClass: "database",
    classLabel: "database",
    classification: "embedded multimodal retrieval library / database",
    support: "future",
    sourceSeed: "#645FFF",
    candidateColor: "#645FFF",
    seedSource: "observed-reference-seed",
    sourceNote: "alpha-bearing source pixels; hue reference only",
  },
  {
    id: "target.vortex",
    name: "Vortex",
    shortName: "Vortex",
    mnemonic: "VX",
    targetClass: "file",
    classLabel: "file / toolkit",
    classification: "columnar file format / toolkit",
    support: "future",
    sourceSeed: null,
    candidateColor: "#7B4FC9",
    seedSource: "prisena-authored",
    sourceNote: "upstream mark is monochrome; Prisena-authored candidate",
  },
  {
    id: "target.nimble",
    name: "Nimble",
    shortName: "Nimble",
    mnemonic: "NM",
    targetClass: "file",
    classLabel: "file",
    classification: "columnar file format",
    support: "future",
    sourceSeed: null,
    candidateColor: "#C74678",
    seedSource: "prisena-authored",
    sourceNote: "no located upstream project color; Prisena-authored candidate",
  },
  {
    id: "target.velox",
    name: "Velox",
    shortName: "Velox",
    mnemonic: "VL",
    targetClass: "engine",
    classLabel: "engine",
    classification: "execution engine library",
    support: "future",
    sourceSeed: "#3569C4",
    candidateColor: "#3569C4",
    seedSource: "observed-reference-seed",
    sourceNote: "observed first-party reference seed",
  },
  {
    id: "target.leveldb",
    name: "LevelDB",
    shortName: "LevelDB",
    mnemonic: "LD",
    targetClass: "kv-store",
    classLabel: "key-value store",
    classification: "embedded ordered key-value store",
    support: "future",
    sourceSeed: null,
    candidateColor: "#667A3E",
    seedSource: "prisena-authored",
    sourceNote: "no located upstream project color; Prisena-authored candidate",
  },
  {
    id: "target.rocksdb",
    name: "RocksDB",
    shortName: "RocksDB",
    mnemonic: "RK",
    targetClass: "kv-store",
    classLabel: "key-value store",
    classification: "embeddable persistent key-value store / log-structured database engine",
    support: "future",
    sourceSeed: "#FFBE00",
    sourcePalette: ["#FFBE00", "#0F2647"],
    candidateColor: "#FFBE00",
    seedSource: "observed-reference-seed",
    sourceNote: "two observed reference candidates; amber used here",
  },
];

const TARGET_PROFILES = [12, 16, 24, 32] as const satisfies readonly TargetProfile[];
const DOCUMENT_PROFILES = [16, 32, 128, 256, 512] as const satisfies readonly DocumentProfile[];
const TARGET_CLASSES = ["file", "table-lake", "platform", "database", "engine", "kv-store"] as const;
const FINDER_TARGETS = TARGETS.filter((target) => target.finderDocument !== undefined);
const ZERO_DOCUMENT_TARGETS = TARGETS.filter((target) => target.finderDocument === undefined);
const EXPECTED_DOCUMENT_IDS = ["document.apache-parquet", "document.apache-orc", "document.apache-avro-ocf", "document.csv"] as const;
const EXPECTED_EXTENSIONS = [".parquet", ".pq", ".orc", ".avro", ".csv"] as const;
const ACTUAL_DOCUMENT_IDS = FINDER_TARGETS.map((target) => target.finderDocument?.id);
const ACTUAL_EXTENSIONS = FINDER_TARGETS.flatMap((target) => target.finderDocument?.extensions ?? []);
const TARGET_ID_COUNT = new Set(TARGETS.map((target) => target.id)).size;
const TARGET_CLASS_COUNT = new Set(TARGETS.map((target) => target.targetClass)).size;
const CURRENT_TARGET_COUNT = TARGETS.filter((target) => target.support === "current").length;
const FUTURE_TARGET_COUNT = TARGETS.filter((target) => target.support === "future").length;
const NULL_SOURCE_SEED_COUNT = TARGETS.filter((target) => target.sourceSeed === null).length;
const FINDER_EXTENSION_COUNT = FINDER_TARGETS.flatMap((target) => target.finderDocument?.extensions ?? []).length;

if (
  TARGETS.length !== 14
  || TARGET_ID_COUNT !== 14
  || TARGET_CLASS_COUNT !== 6
  // Iceberg, Delta and Hudi moved from roster to shipping when they landed on
  // main, so this is 8 and 6 rather than 5 and 9. The guard is meant to be
  // edited when the product changes and to fire when it changes by accident,
  // which is what it just did.
  || CURRENT_TARGET_COUNT !== 8
  || FUTURE_TARGET_COUNT !== 6
  || NULL_SOURCE_SEED_COUNT !== 4
  || FINDER_TARGETS.length !== 4
  || FINDER_EXTENSION_COUNT !== 5
  || ZERO_DOCUMENT_TARGETS.length !== 10
  || EXPECTED_DOCUMENT_IDS.some((id) => !ACTUAL_DOCUMENT_IDS.includes(id))
  || EXPECTED_EXTENSIONS.some((extension) => !ACTUAL_EXTENSIONS.includes(extension))
) throw new Error("Product/Document identity fixture contract drift");

const VARIANTS: readonly PrototypeVariant<VariantKey>[] = [
  {
    key: "A",
    name: "Fanned Family",
    stance: "Recommended · related rhythm, separate assets",
  },
  {
    key: "B",
    name: "Native Sheet",
    stance: "Finder-first optical and association atlas",
  },
  {
    key: "C",
    name: "Identity Tiles",
    stance: "Stronger identity, deliberate collision stress",
  },
];

function targetById(id: TargetId): TargetIdentity {
  const target = TARGETS.find((candidate) => candidate.id === id);
  if (!target) throw new Error(`Unknown typed Target identity: ${id}`);
  return target;
}

function ClassSilhouette({ targetClass }: { targetClass: TargetClass }): ReactNode {
  switch (targetClass) {
    case "file":
      return (
        <g className="pdi-class-shape">
          <rect x="7" y="8" width="18" height="4.5" rx="1.5" />
          <rect x="9" y="14" width="16" height="4.5" rx="1.5" />
          <rect x="11" y="20" width="14" height="4.5" rx="1.5" />
          <path d="M10 10.25h9M12 16.25h9M14 22.25h7" />
        </g>
      );
    case "table-lake":
      return (
        <g className="pdi-class-shape">
          <path d="m7.5 11.3 8.5-4.4 8.5 4.4-8.5 4.4zM7.5 15.3l8.5 4.4 8.5-4.4M7.5 19.4l8.5 4.4 8.5-4.4" />
        </g>
      );
    case "platform":
      return (
        <g className="pdi-class-shape">
          <rect x="7" y="7" width="7" height="7" rx="1.5" />
          <rect x="18" y="7" width="7" height="7" rx="1.5" />
          <rect x="12.5" y="19" width="7" height="7" rx="1.5" />
          <path d="M14 10.5h4M10.5 14v3l5.5 2 5.5-2v-3" />
        </g>
      );
    case "database":
      return (
        <g className="pdi-class-shape">
          <ellipse cx="16" cy="9.5" rx="8.5" ry="3.2" />
          <path d="M7.5 9.5v12.8c0 1.8 3.8 3.2 8.5 3.2s8.5-1.4 8.5-3.2V9.5M7.5 15.8c0 1.8 3.8 3.2 8.5 3.2s8.5-1.4 8.5-3.2" />
        </g>
      );
    case "engine":
      return (
        <g className="pdi-class-shape">
          <path d="M7 11h4l2-3h6l2 3h4v10h-4l-2 3h-6l-2-3H7z" />
          <path d="m13 12 6 4-6 4z" />
        </g>
      );
    case "kv-store":
      return (
        <g className="pdi-class-shape">
          <rect x="7" y="7" width="18" height="5" rx="1.5" />
          <rect x="7" y="14" width="18" height="5" rx="1.5" />
          <rect x="7" y="21" width="18" height="5" rx="1.5" />
          <path d="M10 9.5h1M10 16.5h1M10 23.5h1M15 9.5h6M15 16.5h6M15 23.5h6" />
        </g>
      );
  }
}

/**
 * Ink for geometry drawn directly on a seed fill.
 *
 * The tile family cut its class silhouette in white on every seed, so RocksDB
 * amber, ORC green, Iceberg cyan and Parquet blue printed a ~1.7:1 cutout — the
 * exact specimens the collision board bills as proof that shape owns the class.
 * Switching at the luminance where a dark ink overtakes white keeps that claim
 * honest without touching the seed itself.
 */
function seedInk(hex: string): { ink: string; shade: string } {
  const value = Number.parseInt(hex.slice(1), 16);
  const channel = (shift: number) => {
    const srgb = ((value >> shift) & 255) / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  };
  const luminance = 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0);
  return luminance > 0.21
    ? { ink: "#17202b", shade: "rgba(255,255,255,.5)" }
    : { ink: "#fff", shade: "rgba(0,0,0,.26)" };
}

export function TargetMark({
  target,
  profile,
  displaySize,
  family,
  showMnemonic = true,
  state = "idle",
}: {
  target: TargetIdentity;
  profile: TargetProfile;
  displaySize?: number;
  family: TargetFamily;
  showMnemonic?: boolean;
  state?: MarkState;
}) {
  const onSeed = seedInk(target.candidateColor);
  const style = {
    "--pdi-mark-size": `${displaySize ?? profile}px`,
    "--pdi-seed": target.candidateColor,
    "--pdi-on-seed": onSeed.ink,
    "--pdi-on-seed-shade": onSeed.shade,
  } as CSSProperties;

  return (
    <span
      className={`pdi-target-mark is-${family} is-${state}`}
      style={style}
      role="img"
      aria-label={`${target.name} ${target.classLabel} Target Mark candidate, ${profile} pixel profile${displaySize && displaySize !== profile ? `, magnified to ${displaySize} pixels for review` : ""}`}
      data-profile={profile}
    >
      <svg viewBox="0 0 32 32" aria-hidden="true" focusable="false">
        {family === "fan" ? (
          <g className="pdi-fan-rhythm">
            <rect x="4.8" y="6.5" width="17" height="18" rx="4" transform="rotate(-9 13.3 15.5)" />
            <rect x="8.8" y="7.5" width="17" height="18" rx="4" transform="rotate(-3 17.3 16.5)" />
            <rect x="11" y="11" width="16" height="14.5" rx="3.5" />
          </g>
        ) : null}
        {family === "native" ? <rect className="pdi-native-frame" x="4.5" y="4.5" width="23" height="23" rx="6" /> : null}
        {family === "tile" ? <rect className="pdi-tile-body" x="3" y="3" width="26" height="26" rx="6.2" /> : null}
        <ClassSilhouette targetClass={target.targetClass} />
      </svg>
      {showMnemonic ? <span className="pdi-mark-mnemonic" aria-hidden="true">{target.mnemonic}</span> : null}
    </span>
  );
}

function DocumentIcon({
  target,
  size,
  family,
}: {
  target: TargetIdentity;
  size: DocumentProfile;
  family: "fan" | "native" | "tile";
}) {
  const uid = `pdi-sheet-${useId().replace(/:/g, "")}`;
  const identity = target.finderDocument;
  if (identity === undefined) return null;
  const displaySize = size <= 32 ? size : size === 128 ? 80 : size === 256 ? 104 : 132;
  const style = {
    "--pdi-document-size": `${displaySize}px`,
    "--pdi-seed": target.candidateColor,
  } as CSSProperties;

  return (
    <span
      className={`pdi-document-icon is-${family}`}
      style={style}
      role="img"
      aria-label={`${identity.label} icon candidate for ${identity.extensions.join(" and ")}, ${size} point profile`}
      data-profile={size}
    >
      <svg viewBox="0 0 96 112" aria-hidden="true" focusable="false">
        <defs>
          <linearGradient id={uid} x1="0" y1="0" x2="0.85" y2="1">
            <stop offset="0" stopColor="#ffffff" />
            <stop offset="1" stopColor="#dfe4ea" />
          </linearGradient>
        </defs>
        <path className="pdi-document-shadow" d="M15 5h47l20 20v75a7 7 0 0 1-7 7H15a7 7 0 0 1-7-7V12a7 7 0 0 1 7-7Z" />
        <path className="pdi-document-sheet" d="M15 3h47l20 20v75a7 7 0 0 1-7 7H15a7 7 0 0 1-7-7V10a7 7 0 0 1 7-7Z" fill={`url(#${uid})`} />
        <path className="pdi-document-fold" d="M62 3v15a6 6 0 0 0 6 6h14" />
        {family === "fan" && size >= 32 ? (
          <g className="pdi-document-fan">
            {size >= 128 ? <path d="m20 48 39-9 3 11-39 9z" /> : null}
            {size >= 128 ? <path d="m24 54 39-4 1 12-39 4z" /> : null}
            <rect x="27" y="61" width="39" height="13" rx="3" />
          </g>
        ) : null}
        {family === "native" && size >= 32 ? (
          <g className="pdi-document-native-detail">
            <rect x="19" y="42" width="53" height="34" rx="5" />
            {size >= 128 ? <path d="M25 51h28M25 59h39M25 67h33" /> : null}
          </g>
        ) : null}
        {family === "tile" && size >= 32 ? (
          <g className="pdi-document-tile-detail">
            <rect x="21" y="42" width="49" height="38" rx="9" />
            {size >= 128 ? <path d="M30 54h31M30 63h24M30 72h31" /> : null}
          </g>
        ) : null}
        {/* SVG rx takes one length, so the old four-value shorthand resolved to 0 and squared off the two bottom corners the sheet path rounds away. */}
        <path className="pdi-document-accent" d="M8 90h74v8a7 7 0 0 1-7 7H15a7 7 0 0 1-7-7Z" />
      </svg>
      <span className="pdi-document-mnemonic" aria-hidden="true">{target.mnemonic}</span>
    </span>
  );
}

function StatusBadge({ status }: { status: SupportState }) {
  return <span className={`pdi-status-badge is-${status}`}>{status === "current" ? "Current target" : "Future catalog"}</span>;
}

function SeedBadge({ target }: { target: TargetIdentity }) {
  const sourcePalette = target.sourcePalette ?? (target.sourceSeed ? [target.sourceSeed] : []);
  return (
    <span className="pdi-seed-badge">
      <i style={{ background: target.candidateColor }} aria-hidden="true" />
      candidate {target.candidateColor} · source {sourcePalette.length > 0 ? sourcePalette.join(" + ") : "none"} · {target.seedSource}
    </span>
  );
}

function ToneControl({ tone, onChange }: { tone: SurfaceTone; onChange(tone: SurfaceTone): void }) {
  return (
    <div className="pdi-segmented" role="group" aria-label="Preview appearance">
      {(["dark", "light"] as const).map((item) => (
        <button
          key={item}
          type="button"
          className={tone === item ? "is-active" : undefined}
          aria-pressed={tone === item}
          aria-label={`Use ${item} preview appearance`}
          onClick={() => onChange(item)}
        >
          {item === "dark" ? "Dark" : "Light"}
        </button>
      ))}
    </div>
  );
}

function VariantIntro({ id, kicker, title, description }: { id: string; kicker: string; title: string; description: string }) {
  return (
    <header className="pdi-variant-intro">
      <div>
        <span>{kicker}</span>
        <h2 id={id}>{title}</h2>
      </div>
      <p>{description}</p>
    </header>
  );
}

function StateReadout({ state }: { state: unknown }) {
  return (
    <section className="pdi-state-readout" aria-label="Complete in-memory prototype state">
      <header>
        <strong>Full state</strong>
        <span>in memory · resets on reload</span>
      </header>
      <pre>{JSON.stringify(state, null, 2)}</pre>
    </section>
  );
}

function FamilyRelationship({ selected, tone }: { selected: TargetIdentity; tone: SurfaceTone }) {
  return (
    <aside className="pdi-family-relationship" aria-label="App Icon, Target Mark, and Document Icon relationship">
      <div className="pdi-family-node is-app">
        <img
          src={`/docs/assets/icon-concepts/prisena-ocean-glass-${tone}.png`}
          width="116"
          height="116"
          alt="Accepted Prisena ocean-glass App Icon concept, shown only as context"
        />
        <strong>App Icon</strong>
        <span>accepted concept preview; never embedded downstream</span>
        <code>src-tauri/AppIcon.icon/</code>
      </div>
      <div className="pdi-family-join" aria-hidden="true">
        <i />
        <span>rhythm only</span>
        <i />
      </div>
      <div className="pdi-family-node">
        <TargetMark target={selected} profile={32} displaySize={56} family="fan" />
        <strong>Target Mark</strong>
        <span>three-beat fan + class silhouette</span>
        <code>{selected.id}</code>
      </div>
      <div className="pdi-family-join" aria-hidden="true">
        <i />
        <span>identity only</span>
        <i />
      </div>
      <div className="pdi-family-node">
        {selected.finderDocument ? (
          <DocumentIcon target={selected} size={32} family="fan" />
        ) : (
          <div className="pdi-zero-document">0</div>
        )}
        <strong>Finder Document</strong>
        <span>{selected.finderDocument ? "native sheet; separate optical master" : "no Document identity or association"}</span>
        <code>{selected.finderDocument?.id ?? "none"}</code>
      </div>
    </aside>
  );
}

const TRIAD_FAMILIES = [
  { family: "fan", label: "A · fan", note: "three-beat plates" },
  { family: "native", label: "B · native", note: "outline frame" },
  { family: "tile", label: "C · tile", note: "filled tile" },
] as const;

/**
 * The three candidate families on one target, at one profile, in one viewport.
 *
 * `family` used to be partitioned by variant — fan only in A, native only in B,
 * tile only in C — so the central three-way choice rested on memory across three
 * separately scrolling pages. This strip appears in every variant so the
 * comparison is direct; the variant pages remain the argument for each family.
 */
function FamilyTriad({ target, profile }: { target: TargetIdentity; profile: TargetProfile }) {
  return (
    <section className="pdi-family-triad" aria-label={`Fan, native, and tile Target Mark candidates for ${target.name} at the ${profile} pixel profile`}>
      <header>
        <strong>Three candidate families, one target</strong>
        <span>{target.name} · {profile}px true size beside a 44px review magnification</span>
      </header>
      <div>
        {TRIAD_FAMILIES.map((entry) => (
          <article key={entry.family}>
            <div>
              <TargetMark target={target} profile={profile} family={entry.family} />
              <TargetMark target={target} profile={profile} displaySize={44} family={entry.family} />
            </div>
            <strong>{entry.label}</strong>
            <small>{entry.note}</small>
          </article>
        ))}
      </div>
    </section>
  );
}

function VariantA() {
  const { tone, setTone } = useSurfaceTone();
  const [selectedId, setSelectedId] = useState<TargetId>(TARGETS[0].id);
  const [catalogMode, setCatalogMode] = useState<"all" | "current">("all");
  const selected = targetById(selectedId);
  const visibleTargets = catalogMode === "current" ? TARGETS.filter((target) => target.support === "current") : TARGETS;
  const selectCatalogMode = (mode: "all" | "current") => {
    setCatalogMode(mode);
    if (mode === "current" && selected.support !== "current") setSelectedId(TARGETS[0].id);
  };

  const state = {
    variant: "A",
    tone,
    catalogMode,
    selectedTarget: selected,
    catalog: {
      targets: TARGETS.length,
      currentTargets: TARGETS.filter((target) => target.support === "current").length,
      futureTargets: TARGETS.filter((target) => target.support === "future").length,
      finderDocumentIdentities: FINDER_TARGETS.length,
      finderExtensions: FINDER_TARGETS.flatMap((target) => target.finderDocument?.extensions ?? []).length,
      zeroDocumentTargets: ZERO_DOCUMENT_TARGETS.length,
    },
    assetBoundary: ["app-icon", "target-mark", "finder-document-icon"],
  };

  return (
    <section className="pdi-variant" aria-labelledby="pdi-variant-a-title">
      <VariantIntro
        id="pdi-variant-a-title"
        kicker="A · recommended"
        title="Fanned Family"
        description="Keep the accepted App Icon whole. Borrow only its three-beat cadence for category-aware Target Marks, then use a separate native sheet for the four real Finder Document identities."
      />
      <div className="pdi-a-toolbar">
        <div className="pdi-segmented" role="group" aria-label="Target catalog scope">
          {(["all", "current"] as const).map((mode) => (
            <button
              key={mode}
              type="button"
              className={catalogMode === mode ? "is-active" : undefined}
              aria-pressed={catalogMode === mode}
              aria-label={mode === "all" ? "Show all fourteen catalog targets" : "Show five current targets"}
              onClick={() => selectCatalogMode(mode)}
            >
              {mode === "all" ? "All 14" : "Current 5"}
            </button>
          ))}
        </div>
        <div className="pdi-boundary-proof" aria-label="Finder association boundary">
          <strong>4</strong> Document identities <span>/</span> <strong>5</strong> extensions <span>/</span> <strong>10</strong> zero-Document targets
        </div>
        <ToneControl tone={tone} onChange={setTone} />
      </div>

      <div className={`pdi-workbench is-${tone}`}>
        <header className="pdi-workbench-titlebar">
          <div aria-hidden="true"><i /><i /><i /></div>
          <strong>Prisena — Semantic Mark Workbench</strong>
          <span>Prototype fixture</span>
        </header>
        <div className="pdi-workbench-body">
          <aside className="pdi-target-explorer" aria-label="Target catalog explorer">
            <header>
              <span>EXPLORER · TARGETS</span>
              <small>{visibleTargets.length}</small>
            </header>
            <div className="pdi-explorer-group">INSPECTION TARGETS</div>
            {visibleTargets.map((target) => (
              <button
                key={target.id}
                type="button"
                className={target.id === selected.id ? "is-active" : undefined}
                aria-pressed={target.id === selected.id}
                aria-label={`Select ${target.name}`}
                onClick={() => setSelectedId(target.id)}
              >
                <TargetMark target={target} profile={16} family="fan" />
                <span>
                  <strong>{target.name}</strong>
                  <small>{target.classification}</small>
                </span>
                <i className={`pdi-support-dot is-${target.support}`} aria-hidden="true" />
              </button>
            ))}
            <footer>
              <span className="pdi-support-dot is-current" aria-hidden="true" /> current
              <span className="pdi-support-dot is-future" aria-hidden="true" /> future
              <small>color never encodes support</small>
            </footer>
          </aside>

          <section className="pdi-target-editor" aria-label="Selected target identity detail">
            <header className="pdi-editor-tab">
              <TargetMark target={selected} profile={16} family="fan" />
              <strong>{selected.name}</strong>
              <span>Identity</span>
            </header>
            <nav className="pdi-breadcrumb" aria-label="Identity breadcrumb">
              <span>Targets</span><i aria-hidden="true">›</i><span>{selected.classLabel}</span><i aria-hidden="true">›</i><strong>{selected.name}</strong>
            </nav>
            <div className="pdi-editor-scroll">
              <section className="pdi-target-hero" aria-label={`${selected.name} identity candidate`}>
                <TargetMark target={selected} profile={32} displaySize={64} family="fan" />
                <div>
                  <span className="pdi-eyebrow">{selected.id}</span>
                  <h3>{selected.name}</h3>
                  <div className="pdi-badge-row"><span className="pdi-class-badge">{selected.classLabel}</span><StatusBadge status={selected.support} /></div>
                </div>
                <SeedBadge target={selected} />
              </section>

              <section className="pdi-profile-strip" aria-label="Target Mark compact and presentation profiles">
                <header>
                  <strong>Target Mark optical profiles</strong>
                  <span>caller-owned mnemonic · distinct class silhouette</span>
                </header>
                <div>
                  {TARGET_PROFILES.map((size) => (
                    <div key={size}>
                      <TargetMark target={selected} profile={size} family="fan" />
                      <span>{size}px</span>
                      <small>{size <= 16 ? "compact" : "presentation"}</small>
                    </div>
                  ))}
                </div>
              </section>

              <FamilyRelationship selected={selected} tone={tone} />
              <FamilyTriad target={selected} profile={16} />

              <section className="pdi-contract-grid" aria-label="Identity contract boundaries">
                <article>
                  <span>Product identity</span>
                  <strong>{selected.candidateColor}</strong>
                  <p>Candidate {selected.candidateColor}; {selected.sourceNote}. It encodes no support state.</p>
                </article>
                <article>
                  <span>Target class</span>
                  <strong>{selected.classLabel}</strong>
                  <p>Six Prisena-authored silhouettes remain distinguishable without labels.</p>
                </article>
                <article>
                  <span>Support state</span>
                  <strong>{selected.support}</strong>
                  <p>A separate text badge and neutral dot; never a Product Identity Color.</p>
                </article>
                <article>
                  <span>Finder association</span>
                  <strong>{selected.finderDocument ? selected.finderDocument.extensions.join(" · ") : "none"}</strong>
                  <p>{selected.finderDocument ? "One admitted Document identity." : "Zero Document Icon and zero association."}</p>
                </article>
              </section>
            </div>
          </section>

          <aside className="pdi-finder-context" aria-label="Finder document association preview">
            <header>
              <span>FINDER CONTEXT</span>
              <strong>4 identities</strong>
            </header>
            <section className="pdi-selected-document" aria-label="Selected target Document Icon result">
              {selected.finderDocument ? (
                <>
                  <DocumentIcon target={selected} size={128} family="fan" />
                  <strong>{selected.finderDocument.label}</strong>
                  <span>{selected.finderDocument.extensions.join(" · ")}</span>
                  <small>native sheet · separate optical master</small>
                </>
              ) : (
                <>
                  <div className="pdi-empty-sheet" aria-hidden="true">∅</div>
                  <strong>0 Document Icons</strong>
                  <span>0 associations</span>
                  <small>{selected.name} is not a Finder file identity.</small>
                </>
              )}
            </section>
            <section className="pdi-finder-window" aria-label="Four admitted Finder documents">
              <header>
                <span>Data Samples</span>
                <small>4 items</small>
              </header>
              {FINDER_TARGETS.map((target) => (
                <div key={target.id}>
                  <DocumentIcon target={target} size={32} family="fan" />
                  <span>
                    <strong>{target.finderDocument?.sampleName}</strong>
                    <small>{target.finderDocument?.extensions.join(", ")}</small>
                  </span>
                </div>
              ))}
            </section>
            <div className="pdi-finder-note">
              <strong>Paimon stays honest</strong>
              <p>Current Target Mark, zero Finder Document identity. The same boundary applies to every directory, database, engine, platform, and key-value store.</p>
            </div>
          </aside>
        </div>
        <footer><span>Target identity candidate · no native association changed</span><span>{selected.shortName} · {selected.targetClass}</span></footer>
      </div>
      <StateReadout state={state} />
    </section>
  );
}

function VariantB() {
  const { tone, setTone } = useSurfaceTone();
  const [selectedId, setSelectedId] = useState<TargetId>(FINDER_TARGETS[0].id);
  const [showMnemonic, setShowMnemonic] = useState(true);
  const selected = targetById(selectedId);

  const state = {
    variant: "B",
    tone,
    selectedDocumentTarget: selected,
    showCallerMnemonic: showMnemonic,
    documentProfiles: DOCUMENT_PROFILES,
    targetProfiles: TARGET_PROFILES,
    associationContract: FINDER_TARGETS.map((target) => ({
      targetId: target.id,
      documentId: target.finderDocument?.id,
      extensions: target.finderDocument?.extensions,
    })),
    zeroDocumentTargetIds: ZERO_DOCUMENT_TARGETS.map((target) => target.id),
  };

  return (
    <section className="pdi-variant" aria-labelledby="pdi-variant-b-title">
      <VariantIntro
        id="pdi-variant-b-title"
        kicker="B · Finder first"
        title="Native Sheet"
        description="Start from macOS document behavior and separately tune every sheet size. Target Marks become restrained class outlines, making the association boundary unusually clear but weakening the visual family link."
      />
      <div className="pdi-b-toolbar">
        <div className="pdi-document-tabs" role="group" aria-label="Finder Document identity">
          {FINDER_TARGETS.map((target) => (
            <button
              key={target.id}
              type="button"
              className={selected.id === target.id ? "is-active" : undefined}
              aria-pressed={selected.id === target.id}
              aria-label={`Inspect ${target.finderDocument?.label}`}
              onClick={() => setSelectedId(target.id)}
            >
              <DocumentIcon target={target} size={32} family="native" />
              <span>{target.finderDocument?.label}</span>
            </button>
          ))}
        </div>
        <div className="pdi-b-toolbar-actions">
          <button
            type="button"
            className={showMnemonic ? "is-active" : undefined}
            aria-pressed={showMnemonic}
            aria-label={showMnemonic ? "Hide caller-owned target mnemonics" : "Show caller-owned target mnemonics"}
            onClick={() => setShowMnemonic((value) => !value)}
          >
            {showMnemonic ? "Mnemonics on" : "Mnemonics off"}
          </button>
          <ToneControl tone={tone} onChange={setTone} />
        </div>
      </div>

      <div className={`pdi-native-atlas is-${tone}`}>
        <aside className="pdi-association-manifest" aria-label="Finder association manifest">
          <header>
            <span>ASSOCIATION MANIFEST</span>
            <strong>4 / 14</strong>
          </header>
          <div className="pdi-count-stack">
            <div><strong>4</strong><span>Document identities</span></div>
            <div><strong>5</strong><span>file extensions</span></div>
            <div><strong>10</strong><span>zero associations</span></div>
          </div>
          <section aria-label="Admitted Document identities">
            <h3>Admitted</h3>
            {FINDER_TARGETS.map((target) => (
              <button
                key={target.id}
                type="button"
                className={selected.id === target.id ? "is-active" : undefined}
                aria-pressed={selected.id === target.id}
                aria-label={`Select ${target.finderDocument?.label} association`}
                onClick={() => setSelectedId(target.id)}
              >
                <DocumentIcon target={target} size={32} family="native" />
                <span><strong>{target.finderDocument?.label}</strong><small>{target.finderDocument?.extensions.join(" · ")}</small></span>
              </button>
            ))}
          </section>
          <section className="pdi-zero-list" aria-label="Targets with zero Finder Document identity">
            <h3>Explicit zero</h3>
            {ZERO_DOCUMENT_TARGETS.map((target) => (
              <div key={target.id}>
                <TargetMark target={target} profile={16} family="native" showMnemonic={false} />
                <span><strong>{target.name}</strong><small>{target.classLabel}</small></span>
                <b>0</b>
              </div>
            ))}
          </section>
        </aside>

        <section className="pdi-document-optical" aria-label="macOS Document Icon optical atlas">
          <header>
            <div>
              <span>DOCUMENT PROFILE CANDIDATE SLOTS</span>
              <h3>{selected.finderDocument?.label}</h3>
            </div>
            <div className="pdi-badge-row"><span className="pdi-class-badge">native sheet</span><SeedBadge target={selected} /></div>
          </header>
          <div className="pdi-document-ladder">
            {DOCUMENT_PROFILES.map((size) => (
              <div key={size} className={`is-size-${size}`}>
                <div className="pdi-checkerboard"><DocumentIcon target={selected} size={size} family="native" /></div>
                <strong>{size}pt</strong>
                <span>{size <= 32 ? "compact candidate slot" : size <= 128 ? "standard candidate slot" : "large candidate slot"} · {size * 2}px @2x</span>
              </div>
            ))}
          </div>
          <section className="pdi-document-monochrome" aria-label="All four Document identities at 16 and 512 point in monochrome">
            <header><strong>Four-identity monochrome proof</strong><span>smallest + largest profile · identity survives without Product color</span></header>
            <div>
              {FINDER_TARGETS.map((target) => (
                <article key={target.id}>
                  <div><span><DocumentIcon target={target} size={16} family="native" /></span><span><DocumentIcon target={target} size={512} family="native" /></span></div>
                  <strong>{target.mnemonic} · {target.finderDocument?.label}</strong>
                  <small>{target.finderDocument?.id}</small>
                </article>
              ))}
            </div>
          </section>
          <div className="pdi-sheet-anatomy">
            <article><i>01</i><div><strong>Native sheet</strong><p>Neutral body and fold preserve the macOS document read before identity color.</p></div></article>
            <article><i>02</i><div><strong>Identity rail</strong><p>Provisional target seed appears as a bounded accent, never as support state.</p></div></article>
            <article><i>03</i><div><strong>Caller lettering</strong><p>HTML in this prototype. Production lettering requires authored outlines plus caller-owned names.</p></div></article>
          </div>
          <FamilyTriad target={selected} profile={16} />
        </section>

        <aside className="pdi-optical-notes" aria-label="Native Sheet option tradeoffs">
          <header>NATIVE SHEET REVIEW</header>
          <section>
            <span className="pdi-review-label is-win">Strength</span>
            <h3>Finder semantics lead</h3>
            <p>At every size, this first reads as a macOS document and only then as a specific target.</p>
          </section>
          <section>
            <span className="pdi-review-label is-win">Strength</span>
            <h3>Association truth is obvious</h3>
            <p>Ten targets visibly produce zero sheet artwork, including current Apache Paimon.</p>
          </section>
          <section>
            <span className="pdi-review-label is-cost">Tradeoff</span>
            <h3>Weaker Prisena family</h3>
            <p>Restrained outline Target Marks have less kinship with the fanned App Icon than option A.</p>
          </section>
          <section className="pdi-palette-warning">
            <strong>Palette remains provisional</strong>
            <p>#213 owns contrast correction, Light/Dark topology, and collision resolution.</p>
          </section>
        </aside>

        <section className="pdi-target-optical-matrix" aria-label="All target compact optical profiles">
          <header>
            <div><strong>All 14 Target Marks</strong><span>six class silhouettes · status stays outside the mark</span></div>
            <div>{TARGET_PROFILES.map((size) => <span key={size}>{size}px</span>)}</div>
          </header>
          <div>
            {TARGETS.map((target) => (
              <div className="pdi-target-matrix-row" key={target.id}>
                <div><strong>{target.name}</strong><small>{target.id} · {target.classification}</small></div>
                {TARGET_PROFILES.map((size) => (
                  <span key={size}><TargetMark target={target} profile={size} family="native" showMnemonic={showMnemonic} /></span>
                ))}
                <StatusBadge status={target.support} />
              </div>
            ))}
          </div>
        </section>
      </div>
      <StateReadout state={state} />
    </section>
  );
}

const COLLISION_GROUPS = [
  {
    id: "blue-cyan",
    label: "Blue / cyan pressure",
    note: "Reference ancestry clusters; class geometry must carry more than hue.",
    targetIds: ["target.apache-parquet", "target.apache-avro", "target.apache-paimon", "target.apache-iceberg", "target.apache-hudi", "target.delta-lake", "target.velox"],
  },
  {
    id: "deep-vivid",
    label: "Deep / vivid identity",
    note: "Violet LanceDB and Prisena-authored Vortex remain separate without copied logos.",
    targetIds: ["target.lancedb", "target.vortex"],
  },
  {
    id: "authored-warm",
    label: "Prisena-authored / warm",
    note: "No upstream palette exists for CSV, Nimble, or LevelDB; amber is only a RocksDB seed.",
    targetIds: ["target.csv", "target.nimble", "target.leveldb", "target.rocksdb"],
  },
  {
    id: "green-isolation",
    label: "Green isolation",
    note: "ORC is the only green seed in this fixture; shape still owns the file class.",
    targetIds: ["target.apache-orc"],
  },
] as const;

const MNEMONIC_PRESSURE = [
  ["target.delta-lake", "target.leveldb"],
  ["target.lancedb", "target.leveldb", "target.delta-lake"],
  ["target.velox", "target.vortex"],
  ["target.apache-paimon", "target.nimble"],
  ["target.apache-avro", "target.vortex", "target.velox"],
] as const;

const CLASS_PRESSURE = [
  {
    label: "file ×6",
    targetIds: ["target.apache-parquet", "target.apache-orc", "target.apache-avro", "target.csv", "target.vortex", "target.nimble"],
  },
  {
    label: "table/lake ×3",
    targetIds: ["target.apache-paimon", "target.apache-iceberg", "target.delta-lake"],
  },
  {
    label: "kv-store ×2",
    targetIds: ["target.leveldb", "target.rocksdb"],
  },
] as const;

function VariantC() {
  const { tone, setTone } = useSurfaceTone();
  const [labelsHidden, setLabelsHidden] = useState(true);
  const [profile, setProfile] = useState<TargetProfile>(24);
  const [markState, setMarkState] = useState<MarkState>("idle");
  const [colorMode, setColorMode] = useState<"identity" | "monochrome">("identity");
  const [classFilter, setClassFilter] = useState<"all" | TargetClass>("all");

  const visibleGroups = useMemo(
    () => COLLISION_GROUPS.map((group) => ({
      ...group,
      targets: group.targetIds.map(targetById).filter((target) => classFilter === "all" || target.targetClass === classFilter),
    })).filter((group) => group.targets.length > 0),
    [classFilter],
  );
  const visibleTargets = visibleGroups.flatMap((group) => group.targets);

  const state = {
    variant: "C",
    tone,
    labelsHidden,
    profile,
    markState,
    colorMode,
    classFilter,
    visibleTargetIds: visibleTargets.map((target) => target.id),
    collisionGroups: visibleGroups.map((group) => ({ id: group.id, targetIds: group.targets.map((target) => target.id) })),
    finderBoundary: { documentIdentities: 4, extensions: 5, zeroDocumentTargets: 10 },
  };

  return (
    <section className="pdi-variant" aria-labelledby="pdi-variant-c-title">
      <VariantIntro
        id="pdi-variant-c-title"
        kicker="C · stress candidate"
        title="Identity Tiles"
        description="Give Product Identity Color a much stronger tile and ask the uncomfortable question: does scanability improve enough to justify the app-badge resemblance and dependence on an unresolved palette?"
      />
      <div className="pdi-c-toolbar">
        <div className="pdi-segmented" role="group" aria-label="Visible label mode">
          {([true, false] as const).map((hidden) => (
            <button
              key={String(hidden)}
              type="button"
              className={labelsHidden === hidden ? "is-active" : undefined}
              aria-pressed={labelsHidden === hidden}
              aria-label={hidden ? "Hide external target labels while retaining mnemonics" : "Show external target labels and retain mnemonics"}
              onClick={() => setLabelsHidden(hidden)}
            >
              {hidden ? "Labels hidden" : "Labels shown"}
            </button>
          ))}
        </div>
        <label className="pdi-select-control">
          <span>Class filter</span>
          <select value={classFilter} onChange={(event) => setClassFilter(event.target.value as "all" | TargetClass)} aria-label="Filter targets by class">
            <option value="all">All six classes</option>
            {TARGET_CLASSES.map((targetClass) => <option key={targetClass} value={targetClass}>{targetClass}</option>)}
          </select>
        </label>
        <div className="pdi-segmented" role="group" aria-label="Target Mark profile size">
          {TARGET_PROFILES.map((size) => (
            <button key={size} type="button" className={profile === size ? "is-active" : undefined} aria-pressed={profile === size} aria-label={`Use ${size} pixel Target Mark profile`} onClick={() => setProfile(size)}>{size}</button>
          ))}
        </div>
        <div className="pdi-segmented" role="group" aria-label="Target Mark visual state">
          {(["idle", "selected", "muted", "disabled"] as const).map((state) => (
            <button key={state} type="button" className={markState === state ? "is-active" : undefined} aria-pressed={markState === state} aria-label={`Show ${state} Target Mark state`} onClick={() => setMarkState(state)}>{state}</button>
          ))}
        </div>
        <div className="pdi-segmented" role="group" aria-label="Target Mark color mode">
          {(["identity", "monochrome"] as const).map((mode) => (
            <button key={mode} type="button" className={colorMode === mode ? "is-active" : undefined} aria-pressed={colorMode === mode} aria-label={`Use ${mode} Target Mark color mode`} onClick={() => setColorMode(mode)}>{mode}</button>
          ))}
        </div>
        <ToneControl tone={tone} onChange={setTone} />
      </div>

      <div className={`pdi-tile-lab is-${tone} is-${colorMode}`}>
        <section className="pdi-tile-board" aria-label="Label-hidden Product Identity collision board">
          <header>
            <div>
              <span>COLLISION BOARD</span>
              <strong>{visibleTargets.length} / 14 marks · {profile}px · {markState} · {colorMode}</strong>
            </div>
            <div className="pdi-hidden-proof">
              <i aria-hidden="true" />
              {labelsHidden ? "External labels removed; HTML mnemonics and canonical accessible names retained" : "Caller labels and HTML mnemonics visible"}
            </div>
          </header>
          <div className="pdi-collision-groups">
            {visibleGroups.map((group) => (
              <section key={group.id} aria-label={`${group.label} collision group`}>
                <header><strong>{group.label}</strong><span>{group.note}</span></header>
                <div>
                  {group.targets.map((target) => (
                    <article className={`pdi-tile-card is-${markState}`} key={target.id} aria-label={`${target.name} ${target.classLabel} collision specimen`}>
                      <div className="pdi-tile-stage">
                        <TargetMark target={target} profile={profile} family="tile" showMnemonic state={markState} />
                      </div>
                      {labelsHidden ? (
                        <span className="pdi-label-mask" aria-hidden="true"><i /><i /></span>
                      ) : (
                        <span className="pdi-visible-name"><strong>{target.name}</strong><small>{target.classLabel}</small></span>
                      )}
                      <span className={`pdi-state-pin is-${target.support}`}>{target.support === "current" ? "current" : "future"}</span>
                    </article>
                  ))}
                </div>
              </section>
            ))}
          </div>
          <section className="pdi-mnemonic-pressure" aria-label="Mnemonic collision pressure groups">
            <header><strong>Mnemonic pressure</strong><span>same initials stay distinguishable through exact two-letter caller text plus class silhouette</span></header>
            <div>
              {MNEMONIC_PRESSURE.map((ids) => (
                <article key={ids.join("-")}>
                  {ids.map((id) => {
                    const target = targetById(id);
                    return <TargetMark key={id} target={target} profile={profile} family="tile" showMnemonic state={markState} />;
                  })}
                  <span>{ids.map((id) => targetById(id).mnemonic).join(" / ")}</span>
                </article>
              ))}
            </div>
          </section>
          <section className="pdi-class-pressure" aria-label="Same-silhouette target pressure groups">
            <header><strong>Same-silhouette pressure</strong><span>class remains shared; exact HTML mnemonic carries identity within the class</span></header>
            <div>
              {CLASS_PRESSURE.map((group) => (
                <article key={group.label}>
                  <strong>{group.label}</strong>
                  <div>{group.targetIds.map((id) => <TargetMark key={id} target={targetById(id)} profile={16} family="tile" showMnemonic state={markState} />)}</div>
                  <span>{group.targetIds.map((id) => targetById(id).mnemonic).join(" / ")}</span>
                </article>
              ))}
            </div>
          </section>
          <section className="pdi-status-counterexamples" aria-label="Product identity and operational status color counterexamples">
            <header><strong>Status color counterexamples</strong><span>state composes beside the immutable Product Identity mark</span></header>
            <div>
              <article>
                <div><TargetMark target={targetById("target.apache-orc")} profile={24} family="tile" showMnemonic /><span className="pdi-status-token is-success" aria-hidden="true">✓</span></div>
                <span><strong>ORC green ≠ success</strong><small>The separate success token never recolors or merges with the ORC mark.</small></span>
              </article>
              <article>
                <div><TargetMark target={targetById("target.rocksdb")} profile={24} family="tile" showMnemonic /><span className="pdi-status-token is-warning" aria-hidden="true">!</span></div>
                <span><strong>RocksDB amber ≠ warning</strong><small>The separate warning token never recolors or merges with the RocksDB mark.</small></span>
              </article>
            </div>
          </section>
          {visibleTargets[0] ? <FamilyTriad target={visibleTargets[0]} profile={profile} /> : null}
        </section>

        <aside className="pdi-tile-tradeoffs" aria-label="Identity Tile option tradeoffs">
          <header>IDENTITY TILE REVIEW</header>
          <section>
            <span className="pdi-review-label is-win">Wins</span>
            <h3>Fast color acquisition</h3>
            <p>The large bounded field is easier to locate in a dense tree than either thin outline option.</p>
          </section>
          <section>
            <span className="pdi-review-label is-win">Wins</span>
            <h3>Six class cutouts survive</h3>
            <p>File, table/lake, platform, database, engine, and key-value store retain different geometry with labels hidden.</p>
          </section>
          <section>
            <span className="pdi-review-label is-cost">Costs</span>
            <h3>App-badge gravity</h3>
            <p>A filled rounded tile reads closer to an application badge, weakening the three-asset boundary.</p>
          </section>
          <section>
            <span className="pdi-review-label is-cost">Costs</span>
            <h3>Palette dependence</h3>
            <p>The blue/cyan cluster remains overly dependent on colors that #213 has not accepted.</p>
          </section>
          <section className="pdi-verdict-card">
            <span>Candidate verdict</span>
            <strong>Useful stress control, not recommended family</strong>
            <p>Keep the collision lessons; reject the tile as the default Target Mark container.</p>
          </section>
        </aside>

        <section className="pdi-tile-boundary" aria-label="Target Mark and Finder Document boundary">
          <header><strong>A tile is never an association</strong><span>availability stays outside Product Identity Color</span></header>
          <div>
            <article><strong>4</strong><span>Finder Document identities</span><small>Parquet · ORC · Avro · CSV</small></article>
            <article><strong>5</strong><span>current extension tags</span><small>.parquet · .pq · .orc · .avro · .csv</small></article>
            <article><strong>10</strong><span>zero-Document targets</span><small>including current Apache Paimon</small></article>
            <article><strong>14</strong><span>Target catalog identities</span><small>5 current · 9 future, separately badged</small></article>
          </div>
        </section>
      </div>
      <StateReadout state={state} />
    </section>
  );
}

export function ProductDocumentIconsPrototype(): ReactNode {
  return (
    <PrototypeHarness variants={VARIANTS} defaultTone="dark" switcherClassName="pdi-prototype-switcher">
      {(variantKey) => (
        <main className="pdi-prototype">
          <header className="pdi-prototype-header">
            <div>
              <span>THROWAWAY UI PROTOTYPE · ISSUE #207</span>
              <h1>Product Identity &amp; Finder Document Icons</h1>
              <p>Three separate asset classes, fourteen typed Targets, four honest Finder identities.</p>
            </div>
            <div className="pdi-header-contract" aria-label="Prototype contract summary">
              <strong>No copied logos · no fake associations · no normative palette</strong>
              <span><b>14</b> Target identities</span>
              <span><b>6</b> class silhouettes</span>
              <span><b>4</b> Finder Documents</span>
            </div>
          </header>

          {variantKey === "A" ? <VariantA /> : null}
          {variantKey === "B" ? <VariantB /> : null}
          {variantKey === "C" ? <VariantC /> : null}
        </main>
      )}
    </PrototypeHarness>
  );
}
