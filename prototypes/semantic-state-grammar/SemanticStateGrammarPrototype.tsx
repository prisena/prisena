import {
  useCallback,
  useEffect,
  useState,
  type ReactNode,
} from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness, useSurfaceTone } from "../harness/PrototypeHarness";

// Three structurally different reviews of a fixed-slot Semantic State grammar,
// switchable through ?variant=A|B|C on /semantic-state-grammar-prototype.html.
// PROTOTYPE ONLY: all fixtures are explicit and in memory. No native bridge,
// filesystem/provider read, query, persistence, or product mutation occurs.

type VariantKey = "A" | "B" | "C";
type Tone = "light" | "dark";
type Origin = "native" | "browserMock";
type Provenance =
  | "sourceArtifact"
  | "decoderNative"
  | "accountDerived"
  | "providerDerived"
  | "observedRead";
type PlanContract = "structured" | "legacyText" | "unavailable";
type PlanContractInput = PlanContract | "none";
type Completeness =
  | "complete"
  | "truncated"
  | "notRetained"
  | "unavailable"
  | "conflict";
type CompletenessInput = Completeness | "none";
type OperationalStatus =
  | "idle"
  | "busy"
  | "success"
  | "warning"
  | "failure"
  | "canceled";
type ActionVerb =
  | "Open"
  | "Run"
  | "Inspect"
  | "Refresh"
  | "Reveal"
  | "Move"
  | "Close"
  | "Cancel";
type ActionTone = "neutral" | "primary" | "destructive";
type PhysicalDirection = "up" | "right" | "down" | "left";
type LogicalDirection = "previous" | "next";
type Disclosure = "collapsed" | "expanded" | "leaf";
type LoadingState =
  | { readonly kind: "none" }
  | { readonly kind: "indeterminate"; readonly label: string }
  | {
      readonly kind: "bounded-counter";
      readonly label: string;
      readonly current: number;
      readonly total: number;
      readonly unit: string;
    }
  | { readonly kind: "replacing"; readonly label: string }
  | {
      readonly kind: "canceling-drain";
      readonly label: string;
      readonly drained: number;
      /** Outstanding operations frozen when cancellation was accepted. */
      readonly drainTarget: number;
      readonly unit: string;
    };

type Availability =
  | {
      readonly domain: "Structure";
      readonly disposition:
        | "available"
        | "unavailable"
        | "notImplemented"
        | "notApplicable"
        | "rejected";
      readonly reason: string;
    }
  | {
      readonly domain: "Query";
      readonly disposition: "enabled" | "disabled";
      readonly reason: string;
    }
  | {
      readonly domain: "Provider";
      readonly disposition: "readable" | "notApplicable" | "unavailable";
      readonly reason: string;
    }
  | {
      readonly domain: "Connection";
      readonly disposition:
        | "unchecked"
        | "ready"
        | "missing"
        | "locked"
        | "expired"
        | "unavailable"
        | "misconfigured"
        | "revoked";
      readonly reason: string;
    }
  | {
      readonly domain: "LiveRead";
      readonly disposition: "available" | "unavailable";
      readonly reason: string;
    };

interface BaseIdentity {
  readonly semanticId: string;
  readonly label: string;
  readonly detail: string;
  readonly icon: string;
  readonly color: string;
}

interface ActionState {
  readonly verb: ActionVerb;
  readonly tone: ActionTone;
  readonly enabled: boolean;
}

interface DirectionState {
  readonly namespace: "physical" | "logical" | "trail";
  readonly value: PhysicalDirection | LogicalDirection | "separator";
}

interface SemanticState {
  readonly origin: Origin;
  readonly provenance: Provenance;
  readonly planContract: PlanContract | null;
  /** Null before any evidence item has been published; never rewritten as notRetained. */
  readonly completeness: Completeness | null;
  readonly status: OperationalStatus;
  /** Null when no published subject exists from which availability can be claimed. */
  readonly availability: Availability | null;
  readonly loading: LoadingState;
  readonly action: ActionState;
  readonly direction: DirectionState;
  readonly disclosure: Disclosure;
}

interface WorkbenchScenario {
  readonly id:
    | "ready"
    | "capturing"
    | "warning"
    | "failed"
    | "canceling"
    | "query-disabled"
    | "structure-unavailable"
    | "source-drift"
    | "browser-mock"
    | "long-capture"
    | "nested-group"
    | "nested-page";
  readonly label: string;
  readonly summary: string;
  readonly base: BaseIdentity;
  readonly state: SemanticState;
  /** Tree indent level; omitted rows sit at the root. */
  readonly depth?: number;
}

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Workbench",
    stance: "Fixed companion slots at real 32 px row, 28 px header, and 22 px action density",
  },
  {
    key: "B",
    name: "Composition Lab",
    stance: "Typed axes, size pressure, legal/illegal compositions, and perceptual stress",
  },
  {
    key: "C",
    name: "Lifecycle Theater",
    stance: "Explicit Open, Cancel, Preview replace, and Source drift timelines without fake progress",
  },
];

const BASES = {
  parquet: {
    semanticId: "target.parquet",
    label: "Parquet",
    detail: "sales_2026.parquet",
    icon: "codicon-symbol-file",
    color: "#53a8e8",
  },
  parquetPart: {
    semanticId: "target.parquet",
    label: "part-00017-8f3c2a9e-4d51-4b8a-9c07-3f2b1e6d5a44-c000.snappy.parquet",
    detail: "sales_2026/region=emea/ingest_date=2026-04-18 · retained physical file",
    icon: "codicon-symbol-file",
    color: "#53a8e8",
  },
  rowGroup: {
    semanticId: "structure.role.physical-group",
    label: "Row Group 17",
    detail: "physical group",
    icon: "codicon-group-by-ref-type",
    color: "#d4a446",
  },
  page: {
    semanticId: "structure.role.encoded-unit",
    label: "Data Page 4",
    detail: "encoded unit",
    icon: "codicon-layers",
    color: "#68a9ee",
  },
  deletionVector: {
    semanticId: "structure.role.deletion-vector",
    label: "Deletion Vector",
    detail: "categorical identity",
    icon: "codicon-list-filter",
    color: "#c79266",
  },
  query: {
    semanticId: "run.query",
    label: "Run 28",
    detail: "immutable query run",
    icon: "codicon-play-circle",
    color: "#9d82d9",
  },
  connection: {
    semanticId: "connection.s3",
    label: "Analytics S3",
    detail: "named connection",
    icon: "codicon-cloud",
    color: "#45aa9a",
  },
} as const satisfies Record<string, BaseIdentity>;

type BaseKey = keyof typeof BASES;
const BASE_KEYS = Object.keys(BASES) as BaseKey[];

const AVAILABILITY_OPTIONS: readonly Availability[] = [
  { domain: "Structure", disposition: "available", reason: "Retained structure is addressable." },
  { domain: "Structure", disposition: "unavailable", reason: "The retained account cannot supply this structure." },
  { domain: "Structure", disposition: "notImplemented", reason: "No product route exists for this source kind." },
  { domain: "Structure", disposition: "notApplicable", reason: "This format has no such native structure." },
  { domain: "Structure", disposition: "rejected", reason: "Admission rejected the requested structural evidence." },
  { domain: "Query", disposition: "enabled", reason: "This Session may create a Run." },
  { domain: "Query", disposition: "disabled", reason: "The target has no admitted query adapter." },
  { domain: "Provider", disposition: "readable", reason: "The pinned provider can read this revision." },
  { domain: "Provider", disposition: "notApplicable", reason: "A provider is not part of this target." },
  { domain: "Provider", disposition: "unavailable", reason: "The pinned provider cannot be constructed." },
  { domain: "Connection", disposition: "ready", reason: "The named revision can mint a fresh lease." },
  { domain: "Connection", disposition: "missing", reason: "The configured credential source is not present." },
  { domain: "Connection", disposition: "locked", reason: "The credential store is locked." },
  { domain: "Connection", disposition: "expired", reason: "The credential generation has expired." },
  { domain: "Connection", disposition: "revoked", reason: "The connection revision was explicitly revoked." },
  { domain: "Connection", disposition: "unchecked", reason: "Credential availability has not been checked." },
  { domain: "Connection", disposition: "unavailable", reason: "The credential source cannot currently be resolved." },
  { domain: "Connection", disposition: "misconfigured", reason: "The credential source configuration is invalid." },
  { domain: "LiveRead", disposition: "available", reason: "The bound subject admits this live read." },
  { domain: "LiveRead", disposition: "unavailable", reason: "The retained subject remains visible, but a fresh source read is unavailable." },
] as const;

const COMMON_DIRECTION: DirectionState = { namespace: "physical", value: "right" };

const SCENARIOS: readonly WorkbenchScenario[] = [
  {
    id: "ready",
    label: "Ready",
    summary: "Native source evidence is complete; availability is an independent capability fact.",
    base: BASES.parquet,
    state: {
      origin: "native",
      provenance: "sourceArtifact",
      planContract: null,
      completeness: "complete",
      status: "idle",
      availability: AVAILABILITY_OPTIONS[0],
      loading: { kind: "none" },
      action: { verb: "Reveal", tone: "neutral", enabled: true },
      direction: COMMON_DIRECTION,
      disclosure: "expanded",
    },
  },
  {
    id: "capturing",
    label: "Capturing",
    summary: "Busy and bounded capture progress sit beside the same unchanged target identity.",
    base: BASES.parquet,
    state: {
      origin: "native",
      provenance: "observedRead",
      planContract: null,
      completeness: null,
      status: "busy",
      availability: null,
      loading: { kind: "bounded-counter", label: "Capturing structure", current: 18, total: 42, unit: "objects" },
      action: { verb: "Cancel", tone: "destructive", enabled: true },
      direction: { namespace: "physical", value: "down" },
      disclosure: "collapsed",
    },
  },
  {
    id: "warning",
    label: "DV warning",
    summary: "Danger is a companion. The Deletion Vector keeps its categorical brown identity.",
    base: BASES.deletionVector,
    state: {
      origin: "native",
      provenance: "decoderNative",
      planContract: null,
      completeness: "truncated",
      status: "warning",
      availability: { domain: "Structure", disposition: "available", reason: "The declaration is retained; payload detail is bounded." },
      loading: { kind: "none" },
      action: { verb: "Inspect", tone: "neutral", enabled: true },
      direction: { namespace: "logical", value: "next" },
      disclosure: "leaf",
    },
  },
  {
    id: "failed",
    label: "Provider failed",
    summary: "A native source can fail; native origin never implies success.",
    base: BASES.connection,
    state: {
      origin: "native",
      provenance: "providerDerived",
      planContract: null,
      completeness: "complete",
      status: "failure",
      availability: AVAILABILITY_OPTIONS[9],
      loading: { kind: "none" },
      action: { verb: "Refresh", tone: "primary", enabled: true },
      direction: { namespace: "physical", value: "up" },
      disclosure: "collapsed",
    },
  },
  {
    id: "canceling",
    label: "Canceling",
    summary: "Accepted cancellation waits for drain and retains the Cancel verb while the action disables.",
    base: BASES.page,
    state: {
      origin: "native",
      provenance: "observedRead",
      planContract: null,
      completeness: "complete",
      status: "busy",
      availability: AVAILABILITY_OPTIONS[0],
      loading: { kind: "canceling-drain", label: "Canceling Page Detail", drained: 4, drainTarget: 6, unit: "outstanding reads drained" },
      action: { verb: "Cancel", tone: "destructive", enabled: false },
      direction: { namespace: "physical", value: "left" },
      disclosure: "leaf",
    },
  },
  {
    id: "query-disabled",
    label: "Query disabled",
    summary: "Query availability is namespaced; it says nothing about retained Structure availability.",
    base: BASES.query,
    state: {
      origin: "native",
      provenance: "accountDerived",
      planContract: "legacyText",
      completeness: "complete",
      status: "idle",
      availability: AVAILABILITY_OPTIONS[6],
      loading: { kind: "none" },
      action: { verb: "Run", tone: "primary", enabled: false },
      direction: { namespace: "trail", value: "separator" },
      disclosure: "leaf",
    },
  },
  {
    id: "structure-unavailable",
    label: "Structure unavailable",
    summary: "Completeness and namespaced availability remain two different facts even when both say unavailable.",
    base: BASES.rowGroup,
    state: {
      origin: "native",
      provenance: "decoderNative",
      planContract: null,
      completeness: "unavailable",
      status: "idle",
      availability: AVAILABILITY_OPTIONS[1],
      loading: { kind: "none" },
      action: { verb: "Reveal", tone: "neutral", enabled: false },
      direction: { namespace: "logical", value: "previous" },
      disclosure: "leaf",
    },
  },
  {
    id: "source-drift",
    label: "Source drift",
    summary: "Retained evidence stays complete while a fresh Live Read becomes unavailable; the base remains unchanged.",
    base: BASES.parquet,
    state: {
      origin: "native",
      provenance: "sourceArtifact",
      planContract: null,
      completeness: "complete",
      status: "warning",
      availability: { domain: "LiveRead", disposition: "unavailable", reason: "The canonical source revision changed after binding; retained structure remains available." },
      loading: { kind: "none" },
      action: { verb: "Refresh", tone: "primary", enabled: true },
      direction: { namespace: "physical", value: "right" },
      disclosure: "expanded",
    },
  },
  {
    id: "browser-mock",
    label: "Browser mock",
    summary: "Illustrative browser origin is neither native evidence nor an automatic warning.",
    base: BASES.parquet,
    state: {
      origin: "browserMock",
      provenance: "accountDerived",
      planContract: null,
      completeness: "complete",
      status: "idle",
      availability: { domain: "Provider", disposition: "notApplicable", reason: "The visual fixture has no native provider." },
      loading: { kind: "none" },
      action: { verb: "Move", tone: "neutral", enabled: true },
      direction: { namespace: "physical", value: "right" },
      disclosure: "collapsed",
    },
  },
  {
    id: "long-capture",
    label: "Long name · bulk capture",
    summary: "A real part-file name and a six-digit denominator press the label column and the Loading chip at the same time.",
    base: BASES.parquetPart,
    depth: 0,
    state: {
      origin: "native",
      provenance: "observedRead",
      planContract: null,
      completeness: null,
      status: "busy",
      availability: null,
      loading: { kind: "bounded-counter", label: "Capturing structure", current: 184203, total: 512000, unit: "objects" },
      action: { verb: "Cancel", tone: "destructive", enabled: true },
      direction: { namespace: "physical", value: "down" },
      disclosure: "expanded",
    },
  },
  {
    id: "nested-group",
    label: "Nested row group",
    summary: "One level of indent inside the expanded part file; the companion columns must not move to pay for it.",
    base: BASES.rowGroup,
    depth: 1,
    state: {
      origin: "native",
      provenance: "decoderNative",
      planContract: null,
      completeness: "truncated",
      status: "warning",
      availability: { domain: "Structure", disposition: "available", reason: "The declaration is retained; payload detail is bounded." },
      loading: { kind: "none" },
      action: { verb: "Inspect", tone: "neutral", enabled: true },
      direction: { namespace: "logical", value: "next" },
      disclosure: "expanded",
    },
  },
  {
    id: "nested-page",
    label: "Nested data page",
    summary: "Two levels deep, with retained Structure availability beside evidence that was never retained.",
    base: BASES.page,
    depth: 2,
    state: {
      origin: "native",
      provenance: "observedRead",
      planContract: null,
      completeness: "notRetained",
      status: "idle",
      availability: AVAILABILITY_OPTIONS[0],
      loading: { kind: "none" },
      action: { verb: "Inspect", tone: "neutral", enabled: true },
      direction: { namespace: "logical", value: "previous" },
      disclosure: "leaf",
    },
  },
] as const;

const PROVENANCE_META: Record<Provenance, { label: string; icon: string }> = {
  sourceArtifact: { label: "Source artifact", icon: "codicon-file-binary" },
  decoderNative: { label: "Decoder native", icon: "codicon-symbol-method" },
  accountDerived: { label: "Account derived", icon: "codicon-symbol-structure" },
  providerDerived: { label: "Provider derived", icon: "codicon-server-process" },
  observedRead: { label: "Observed read", icon: "codicon-eye" },
};

const COMPLETENESS_META: Record<Completeness, { label: string; icon: string; tone: string }> = {
  complete: { label: "Complete", icon: "codicon-circle-filled", tone: "evidence-complete" },
  truncated: { label: "Truncated", icon: "codicon-circle-outline", tone: "evidence-truncated" },
  notRetained: { label: "Not retained", icon: "codicon-archive", tone: "evidence-not-retained" },
  unavailable: { label: "Unavailable", icon: "codicon-question", tone: "evidence-unavailable" },
  conflict: { label: "Conflict", icon: "codicon-diff", tone: "evidence-conflict" },
};

const STATUS_META: Record<OperationalStatus, { label: string; icon: string; tone: string }> = {
  idle: { label: "Idle · no mark", icon: "", tone: "empty" },
  busy: { label: "Busy", icon: "codicon-loading codicon-modifier-spin", tone: "active" },
  success: { label: "Success", icon: "codicon-check", tone: "positive" },
  warning: { label: "Warning", icon: "codicon-warning", tone: "warning" },
  failure: { label: "Failure", icon: "codicon-error", tone: "danger" },
  canceled: { label: "Canceled", icon: "codicon-debug-stop", tone: "neutral" },
};

const ACTION_ICONS: Record<ActionVerb, string> = {
  Open: "codicon-folder-opened",
  Run: "codicon-play",
  Inspect: "codicon-inspect",
  Refresh: "codicon-refresh",
  Reveal: "codicon-go-to-file",
  Move: "codicon-move",
  Close: "codicon-close",
  Cancel: "codicon-debug-stop",
};

const AVAILABILITY_ICONS: Record<Availability["domain"], string> = {
  Structure: "codicon-symbol-structure",
  Query: "codicon-terminal",
  Provider: "codicon-server",
  Connection: "codicon-plug",
  LiveRead: "codicon-eye-closed",
};

function Codicon({ name }: { name: string }): ReactNode {
  return <i className={`codicon ${name}`} aria-hidden="true" />;
}

function BaseMark({ base, size = 16 }: { base: BaseIdentity; size?: number }): ReactNode {
  return (
    <span
      className="ssg-base-mark"
      style={{ color: base.color, "--ssg-base-size": `${size}px` } as React.CSSProperties}
      aria-label={`${base.label}; base identity ${base.semanticId}`}
    >
      <Codicon name={base.icon} />
      <span className="ssg-base-copy">
        <strong>{base.label}</strong>
        <small>{base.detail}</small>
      </span>
    </span>
  );
}

function StateChip({
  icon,
  label,
  detail,
  tone = "neutral",
  className = "",
}: {
  icon: string;
  label: string;
  detail?: string;
  tone?: string;
  className?: string;
}): ReactNode {
  return (
    <span
      className={`ssg-state-chip is-${tone} ${className}`}
      aria-label={detail ? `${label}: ${detail}` : label}
      title={detail}
    >
      <Codicon name={icon} />
      <span>{label}</span>
    </span>
  );
}

function OriginMark({ origin }: { origin: Origin }): ReactNode {
  return (
    <StateChip
      icon={origin === "native" ? "codicon-device-desktop" : "codicon-beaker"}
      label={origin === "native" ? "Native" : "Browser mock"}
      detail={origin === "native" ? "Native adapter origin; not a success claim." : "Illustrative fixture origin; not a warning claim."}
      tone="origin"
    />
  );
}

function ProvenanceMark({ provenance }: { provenance: Provenance }): ReactNode {
  const meta = PROVENANCE_META[provenance];
  return <StateChip icon={meta.icon} label={meta.label} detail={`Evidence provenance: ${provenance}`} tone="provenance" />;
}

function PlanContractMark({ planContract }: { planContract: PlanContract | null }): ReactNode {
  if (planContract === null) {
    return <span className="ssg-slot-empty" aria-label="No Plan contract for this subject">∅ <span>not a Plan subject</span></span>;
  }
  const meta = {
    structured: { icon: "codicon-type-hierarchy", label: "Structured plan" },
    legacyText: { icon: "codicon-output", label: "Legacy text" },
    unavailable: { icon: "codicon-circle-slash", label: "Plan unavailable" },
  }[planContract];
  return <StateChip icon={meta.icon} label={meta.label} detail={`Plan contract: ${planContract}; independent from provenance.`} tone="plan" />;
}

function CompletenessMark({ completeness }: { completeness: Completeness | null }): ReactNode {
  if (completeness === null) {
    return <span className="ssg-slot-empty" aria-label="No published evidence completeness">∅ <span>no published evidence</span></span>;
  }
  const meta = COMPLETENESS_META[completeness];
  return <StateChip icon={meta.icon} label={meta.label} detail={`Evidence completeness: ${completeness}`} tone={meta.tone} />;
}

function StatusMark({ status }: { status: OperationalStatus }): ReactNode {
  const meta = STATUS_META[status];
  if (status === "idle") {
    return <span className="ssg-slot-empty" aria-label="Operational status idle; no status mark emitted">∅ <span>idle · no mark</span></span>;
  }
  return <StateChip icon={meta.icon} label={meta.label} detail={`Operational status: ${status}`} tone={meta.tone} />;
}

function AvailabilityMark({ availability }: { availability: Availability | null }): ReactNode {
  if (availability === null) {
    return <span className="ssg-slot-empty" aria-label="No published availability fact">∅ <span>no published availability</span></span>;
  }
  return (
    <StateChip
      icon={AVAILABILITY_ICONS[availability.domain]}
      label={`${availability.domain} · ${availability.disposition}`}
      detail={availability.reason}
      tone="availability"
    />
  );
}

function LoadingMark({ loading }: { loading: LoadingState }): ReactNode {
  if (loading.kind === "none") {
    return <span className="ssg-slot-empty" aria-label="No loading state">∅ <span>not loading</span></span>;
  }
  const count = (value: number): string => value.toLocaleString("en-US");
  const labels = {
    indeterminate: loading.kind === "indeterminate" ? loading.label : "",
    "bounded-counter": loading.kind === "bounded-counter" ? `${loading.label} · ${count(loading.current)} / ${count(loading.total)} ${loading.unit}` : "",
    replacing: loading.kind === "replacing" ? loading.label : "",
    "canceling-drain": loading.kind === "canceling-drain" ? `${loading.label} · ${count(loading.drained)} / ${count(loading.drainTarget)} ${loading.unit}` : "",
  } as const;
  const icons = {
    indeterminate: "codicon-loading codicon-modifier-spin",
    "bounded-counter": "codicon-pulse",
    replacing: "codicon-replace",
    "canceling-drain": "codicon-debug-stop",
  } as const;
  return <StateChip icon={icons[loading.kind]} label={labels[loading.kind]} detail={`Loading state: ${loading.kind}; no percentage or ETA inferred.`} tone="loading" />;
}

function ActionButton({ action, busy = false }: { action: ActionState; busy?: boolean }): ReactNode {
  return (
    <button
      type="button"
      className={`ssg-action is-${action.tone}`}
      disabled={!action.enabled}
      aria-busy={busy}
      aria-label={`${action.verb} action; ${action.tone}; ${action.enabled ? "enabled" : "disabled"}${busy ? "; operation busy" : ""}`}
    >
      <Codicon name={ACTION_ICONS[action.verb]} />
      <span>{action.verb}</span>
      {busy && <span className="ssg-action-activity" aria-label="Busy activity companion"><Codicon name="codicon-loading codicon-modifier-spin" /><span>busy</span></span>}
    </button>
  );
}

function DirectionMark({ direction }: { direction: DirectionState }): ReactNode {
  const physicalIcons: Record<PhysicalDirection, string> = {
    up: "codicon-arrow-up",
    right: "codicon-arrow-right",
    down: "codicon-arrow-down",
    left: "codicon-arrow-left",
  };
  const icon = direction.namespace === "physical"
    ? physicalIcons[direction.value as PhysicalDirection]
    : direction.namespace === "logical"
      ? direction.value === "previous" ? "codicon-arrow-small-left" : "codicon-arrow-small-right"
      : "codicon-chevron-right";
  return <StateChip icon={icon} label={`${direction.namespace}.${direction.value}`} detail="Direction namespace is explicit; trail.separator is not navigation." tone="direction" />;
}

function DisclosureButton({ disclosure }: { disclosure: Disclosure }): ReactNode {
  const leaf = disclosure === "leaf";
  if (leaf) {
    return (
      <span className="ssg-disclosure is-leaf" aria-label="Leaf; no disclosure action">
        <Codicon name="codicon-primitive-dot" />
        <span>leaf · no control</span>
      </span>
    );
  }
  return (
    <button
      type="button"
      className="ssg-disclosure"
      aria-expanded={disclosure === "expanded"}
      aria-label={`${disclosure}; disclosure action available`}
    >
      <Codicon name={disclosure === "expanded" ? "codicon-chevron-down" : "codicon-chevron-right"} />
      <span>{disclosure}</span>
    </button>
  );
}

function Slot({ label, children, className = "" }: { label: string; children: ReactNode; className?: string }): ReactNode {
  return (
    <div className={`ssg-slot ${className}`}>
      <span className="ssg-slot-label">{label}</span>
      <div className="ssg-slot-value">{children}</div>
    </div>
  );
}

function FixedSlotGrammar({ base, state, selected = false }: { base: BaseIdentity; state: SemanticState; selected?: boolean }): ReactNode {
  return (
    <div className={`ssg-grammar ${selected ? "is-selected" : ""}`}>
      <Slot label="Base identity" className="is-base"><BaseMark base={base} /></Slot>
      <Slot label="Origin"><OriginMark origin={state.origin} /></Slot>
      <Slot label="Provenance"><ProvenanceMark provenance={state.provenance} /></Slot>
      <Slot label="Completeness"><CompletenessMark completeness={state.completeness} /></Slot>
      <Slot label="Status"><StatusMark status={state.status} /></Slot>
      <Slot label="Availability"><AvailabilityMark availability={state.availability} /></Slot>
      <Slot label="Loading"><LoadingMark loading={state.loading} /></Slot>
      <Slot label="Action"><ActionButton action={state.action} busy={state.status === "busy"} /></Slot>
    </div>
  );
}

function TypedReadout({ value, title = "Typed state readout" }: { value: unknown; title?: string }): ReactNode {
  return (
    <section className="ssg-readout" aria-label={title}>
      <header><Codicon name="codicon-json" /><strong>{title}</strong><span>explicit fixture · no inferred fields</span></header>
      <pre>{JSON.stringify(value, null, 2)}</pre>
    </section>
  );
}

function VariantIntro({ eyebrow, title, children }: { eyebrow: string; title: string; children: ReactNode }): ReactNode {
  return (
    <div className="ssg-variant-intro">
      <div><span>{eyebrow}</span><h2>{title}</h2></div>
      <p>{children}</p>
    </div>
  );
}

function Segmented<T extends string>({
  value,
  values,
  label,
  onChange,
}: {
  value: T;
  values: readonly T[];
  label: string;
  onChange(value: T): void;
}): ReactNode {
  return (
    <div className="ssg-segmented" role="group" aria-label={label}>
      {values.map((item) => (
        <button key={item} type="button" className={item === value ? "is-active" : ""} onClick={() => onChange(item)} aria-pressed={item === value}>
          {item}
        </button>
      ))}
    </div>
  );
}

function WorkbenchRow({ scenario, active, onActivate, className = "" }: { scenario: WorkbenchScenario; active: boolean; onActivate(): void; className?: string }): ReactNode {
  return (
    <button type="button" className={`ssg-tree-row ${active ? "is-active" : ""} ${className}`} onClick={onActivate} aria-pressed={active} style={{ "--ssg-row-depth": String(scenario.depth ?? 0) } as React.CSSProperties}>
      <span className="ssg-tree-disclosure"><Codicon name={scenario.state.disclosure === "expanded" ? "codicon-chevron-down" : scenario.state.disclosure === "collapsed" ? "codicon-chevron-right" : "codicon-primitive-dot"} /></span>
      <span className="ssg-tree-base" style={{ color: scenario.base.color }}><Codicon name={scenario.base.icon} /></span>
      <span className="ssg-tree-label"><strong>{scenario.base.label}</strong><small>{scenario.label}</small></span>
      {scenario.state.origin === "browserMock" && <span className="ssg-row-companion is-origin" aria-label="Browser mock origin"><Codicon name="codicon-beaker" /></span>}
      {scenario.state.completeness !== null && scenario.state.completeness !== "complete" && <span className="ssg-row-companion is-evidence" aria-label={`Completeness ${scenario.state.completeness}`}><Codicon name={COMPLETENESS_META[scenario.state.completeness].icon} /></span>}
      {scenario.state.status !== "idle" && <span className={`ssg-row-companion is-status is-${scenario.state.status}`} aria-label={`Status ${scenario.state.status}`}><Codicon name={STATUS_META[scenario.state.status].icon} /></span>}
    </button>
  );
}

function WorkbenchVariant(): ReactNode {
  const [scenarioId, setScenarioId] = useState<WorkbenchScenario["id"]>("ready");
  const { tone, setTone } = useSurfaceTone();
  const [width, setWidth] = useState<"wide" | "narrow">("wide");
  const scenario = SCENARIOS.find((item) => item.id === scenarioId) ?? SCENARIOS[0];

  return (
    <section className="ssg-variant ssg-variant-a">
      <VariantIntro eyebrow="A · recommended in context" title="One base, seven adjacent state slots">
        The populated shell uses the actual density under pressure. Switch scenarios and note that row selection,
        native/browser origin, evidence, warnings, and activity never recolor the Base identity.
      </VariantIntro>

      <div className="ssg-scenario-strip" role="toolbar" aria-label="Workbench scenarios">
        <div className="ssg-scenario-buttons">
          {SCENARIOS.map((item) => (
            <button key={item.id} type="button" className={item.id === scenarioId ? "is-active" : ""} onClick={() => setScenarioId(item.id)} aria-pressed={item.id === scenarioId}>
              {item.label}
            </button>
          ))}
        </div>
        <div className="ssg-surface-controls">
          <Segmented value={tone} values={["light", "dark"]} label="Surface tone" onChange={(value) => setTone(value as Tone)} />
          <Segmented value={width} values={["wide", "narrow"]} label="Workbench width" onChange={(value) => setWidth(value as "wide" | "narrow")} />
        </div>
      </div>

      <div className={`ssg-workbench is-${tone} is-${width}`}>
        <div className="ssg-titlebar">
          <div className="ssg-window-dots" aria-hidden="true"><i /><i /><i /></div>
          <span>Prisena — Semantic State Grammar</span>
          <div><Codicon name="codicon-layout" /> <Codicon name="codicon-settings-gear" /></div>
        </div>
        <div className="ssg-workbench-body">
          <aside className="ssg-activity" aria-label="Activity bar">
            <Codicon name="codicon-files" />
            <Codicon name="codicon-plug" />
            <span />
            <Codicon name="codicon-gear" />
          </aside>
          <aside className="ssg-sidebar">
            <header>EXPLORER <Codicon name="codicon-ellipsis" /></header>
            <div className="ssg-section-header"><Codicon name="codicon-chevron-down" /><strong>SEMANTIC STATES</strong><span>{SCENARIOS.length}</span></div>
            <div className="ssg-tree">
              {SCENARIOS.map((item) => <WorkbenchRow key={item.id} scenario={item} active={item.id === scenarioId} onActivate={() => setScenarioId(item.id)} />)}
            </div>
          </aside>
          <main className="ssg-editor">
            <div className="ssg-tabs"><div className="is-active"><span style={{ color: scenario.base.color }}><Codicon name={scenario.base.icon} /></span>{scenario.base.label}<button type="button" aria-label="Close tab"><Codicon name="codicon-close" /></button></div></div>
            <div className="ssg-breadcrumb">
              <span>Workspace</span><Codicon name="codicon-chevron-right" /><span>{scenario.base.detail}</span><Codicon name="codicon-chevron-right" /><strong>{scenario.label}</strong>
            </div>
            <div className="ssg-editor-scroll">
              <div className="ssg-object-heading">
                <div style={{ color: scenario.base.color }}><Codicon name={scenario.base.icon} /></div>
                <div><span>SEMANTIC MARK</span><h3>{scenario.base.label}</h3><p>{scenario.summary}</p></div>
                <ActionButton action={scenario.state.action} busy={scenario.state.status === "busy"} />
              </div>
              <section className="ssg-workbench-card">
                <header><strong>Fixed companion slots</strong><span>Base identity is first and stable</span></header>
                <FixedSlotGrammar base={scenario.base} state={scenario.state} selected />
              </section>
              <div className="ssg-two-column">
                <section className="ssg-workbench-card">
                  <header><strong>Navigation grammar</strong><span>three separate namespaces</span></header>
                  <div className="ssg-inline-specimens">
                    <DirectionMark direction={scenario.state.direction} />
                    <DirectionMark direction={{ namespace: "trail", value: "separator" }} />
                    <DisclosureButton disclosure={scenario.state.disclosure} />
                  </div>
                </section>
                <section className="ssg-workbench-card">
                  <header><strong>Non-inferences</strong><span>visible guardrails</span></header>
                  <ul className="ssg-guardrails">
                    <li><Codicon name="codicon-lock" /> {scenario.state.origin} ≠ success/warning</li>
                    <li><Codicon name="codicon-lock" /> {scenario.state.completeness ?? "not published"} ≠ failure/availability</li>
                    <li><Codicon name="codicon-lock" /> selection belongs to this card</li>
                  </ul>
                </section>
              </div>
              <section className="ssg-workbench-card">
                <header><strong>Row containment</strong><span>hover · selection · keyboard focus at 32 px</span></header>
                <div className="ssg-row-states">
                  <div className="ssg-row-state"><span>Hover</span><div className="ssg-row-state-frame"><WorkbenchRow scenario={scenario} active={false} onActivate={() => setScenarioId(scenario.id)} className="is-hover-demo" /></div></div>
                  <div className="ssg-row-state"><span>Selected</span><div className="ssg-row-state-frame"><WorkbenchRow scenario={scenario} active onActivate={() => setScenarioId(scenario.id)} /></div></div>
                  <div className="ssg-row-state"><span>Selected + focus</span><div className="ssg-row-state-frame"><WorkbenchRow scenario={scenario} active onActivate={() => setScenarioId(scenario.id)} className="is-focus-demo" /></div></div>
                </div>
              </section>
            </div>
          </main>
          <aside className="ssg-outline">
            <header>OUTLINE <Codicon name="codicon-ellipsis" /></header>
            <div className="ssg-outline-row"><Codicon name="codicon-chevron-down" /><strong>Selected fact</strong></div>
            <dl>
              <dt>Identity</dt><dd>{scenario.base.semanticId}</dd>
              <dt>Origin</dt><dd>{scenario.state.origin}</dd>
              <dt>Evidence</dt><dd>{scenario.state.provenance}</dd>
              <dt>Availability</dt><dd>{scenario.state.availability
                ? `${scenario.state.availability.domain}.${scenario.state.availability.disposition}`
                : "not published"}</dd>
            </dl>
          </aside>
        </div>
        <div className="ssg-panel">
          <header><span className="is-active">EVIDENCE</span><span>PREVIEW</span><span>PHYSICAL ENTRIES</span><i /><button type="button" aria-label="Maximize panel"><Codicon name="codicon-chevron-up" /></button></header>
          <div className="ssg-panel-body">
            <div><span>PROVENANCE</span><ProvenanceMark provenance={scenario.state.provenance} /></div>
            <div><span>PLAN CONTRACT</span><PlanContractMark planContract={scenario.state.planContract} /></div>
            <div><span>COMPLETENESS</span><CompletenessMark completeness={scenario.state.completeness} /></div>
          </div>
        </div>
        <footer className="ssg-statusbar"><span><Codicon name="codicon-git-branch" /> prototype/208</span><span>32 px rows · 28 px headers · 22 px actions</span><span><Codicon name="codicon-bell" /></span></footer>
      </div>

      <TypedReadout value={{ scenario: scenario.id, baseIdentity: scenario.base, semanticState: scenario.state, presentation: { tone, width, selectedContainer: scenario.id } }} />
    </section>
  );
}

const PROVENANCES: readonly Provenance[] = ["sourceArtifact", "decoderNative", "accountDerived", "providerDerived", "observedRead"];
const PLAN_CONTRACTS: readonly PlanContractInput[] = ["none", "structured", "legacyText", "unavailable"];
const COMPLETENESS_VALUES: readonly CompletenessInput[] = ["none", "complete", "truncated", "notRetained", "unavailable", "conflict"];
const STATUS_VALUES: readonly OperationalStatus[] = ["idle", "busy", "success", "warning", "failure", "canceled"];
const LOADING_OPTIONS: readonly LoadingState[] = [
  { kind: "none" },
  { kind: "indeterminate", label: "Reading source" },
  { kind: "bounded-counter", label: "Capturing structure", current: 18, total: 42, unit: "objects" },
  { kind: "replacing", label: "Replacing Preview" },
  { kind: "canceling-drain", label: "Canceling Page Detail", drained: 4, drainTarget: 6, unit: "outstanding reads drained" },
];
const ACTIONS: readonly ActionState[] = [
  { verb: "Open", tone: "primary", enabled: true },
  { verb: "Run", tone: "primary", enabled: true },
  { verb: "Inspect", tone: "neutral", enabled: true },
  { verb: "Refresh", tone: "primary", enabled: true },
  { verb: "Reveal", tone: "neutral", enabled: true },
  { verb: "Move", tone: "neutral", enabled: true },
  { verb: "Close", tone: "neutral", enabled: true },
  { verb: "Cancel", tone: "destructive", enabled: true },
];
const DIRECTIONS: readonly DirectionState[] = [
  { namespace: "physical", value: "up" },
  { namespace: "physical", value: "right" },
  { namespace: "physical", value: "down" },
  { namespace: "physical", value: "left" },
  { namespace: "logical", value: "previous" },
  { namespace: "logical", value: "next" },
  { namespace: "trail", value: "separator" },
];

function FieldSelect<T extends string>({ label, value, values, onChange }: { label: string; value: T; values: readonly T[]; onChange(value: T): void }): ReactNode {
  return (
    <label className="ssg-field"><span>{label}</span><select value={value} onChange={(event) => onChange(event.target.value as T)}>{values.map((item) => <option key={item} value={item}>{item}</option>)}</select></label>
  );
}

function SizeSpecimen({ size, base, state }: { size: number; base: BaseIdentity; state: SemanticState }): ReactNode {
  return (
    <div className={`ssg-size-specimen is-${size}`}>
      <header><strong>{size}px</strong><span>{size <= 16 ? "adjacent only · no overlay" : "fixed adjacent slots"}</span></header>
      <div className="ssg-size-row">
        <BaseMark base={base} size={size} />
        <span className="ssg-size-divider" aria-hidden="true" />
        <OriginMark origin={state.origin} />
        <CompletenessMark completeness={state.completeness} />
        <StatusMark status={state.status} />
      </div>
    </div>
  );
}

function AxisField({ label, children }: { label: string; children: ReactNode }): ReactNode {
  return <div className="ssg-axis-field"><span>{label}</span>{children}</div>;
}

function compositionDiagnostics(base: BaseIdentity, state: SemanticState): string[] {
  const diagnostics: string[] = [];
  if (base.semanticId !== "run.query" && state.planContract !== null) {
    diagnostics.push("Plan contract can accompany only a Plan/Run subject.");
  }
  if (base.semanticId === "run.query" && state.planContract === null) {
    diagnostics.push("A Run subject must state its Plan contract, including unavailable.");
  }
  if (state.status === "busy" && state.loading.kind === "none") {
    diagnostics.push("Operational busy requires an explicit Loading companion.");
  }
  if (state.status === "busy" && state.action.verb !== "Cancel" && state.action.enabled) {
    diagnostics.push("A busy operation keeps its verb visible but disables duplicate invocation.");
  }
  if (state.status === "idle" && state.loading.kind !== "none") {
    diagnostics.push("A Loading companion cannot coexist with operational idle.");
  }
  if (["success", "failure", "canceled"].includes(state.status) && state.loading.kind !== "none") {
    diagnostics.push(`Terminal status ${state.status} cannot retain an active Loading companion.`);
  }
  if (
    state.loading.kind === "canceling-drain"
    && (state.action.verb !== "Cancel" || state.action.enabled)
  ) {
    diagnostics.push("An accepted canceling-drain keeps the Cancel verb visible and disabled.");
  }
  if (
    state.availability?.domain === "Query"
    && state.availability.disposition === "disabled"
    && state.action.verb === "Run"
    && state.action.enabled
  ) {
    diagnostics.push("Query.disabled cannot expose an enabled Run action.");
  }
  if (
    state.action.tone === "destructive"
    && state.action.verb !== "Cancel"
    && state.action.verb !== "Close"
  ) {
    diagnostics.push("Destructive Action tone is admitted only for Cancel or Close.");
  }
  return diagnostics;
}

function CompositionLabVariant(): ReactNode {
  const [baseKey, setBaseKey] = useState<BaseKey>("deletionVector");
  const { tone, setTone } = useSurfaceTone();
  const [selection, setSelection] = useState<"selected" | "idle">("selected");
  const [origin, setOrigin] = useState<Origin>("native");
  const [provenance, setProvenance] = useState<Provenance>("sourceArtifact");
  const [planContractInput, setPlanContractInput] = useState<PlanContractInput>("none");
  const [completenessInput, setCompletenessInput] = useState<CompletenessInput>("complete");
  const [status, setStatus] = useState<OperationalStatus>("idle");
  const [availabilityIndex, setAvailabilityIndex] = useState(0);
  const [loadingIndex, setLoadingIndex] = useState(0);
  const [actionIndex, setActionIndex] = useState(0);
  const [actionAvailability, setActionAvailability] = useState<"enabled" | "disabled">("enabled");
  const [directionIndex, setDirectionIndex] = useState(1);
  const [disclosure, setDisclosure] = useState<Disclosure>("collapsed");
  const [simulation, setSimulation] = useState<"normal" | "monochrome" | "forced-colors" | "protanopia" | "deuteranopia">("normal");
  const availability = availabilityIndex < 0 ? null : AVAILABILITY_OPTIONS[availabilityIndex] ?? null;
  const completeness = completenessInput === "none" ? null : completenessInput;
  const planContract = planContractInput === "none" ? null : planContractInput;
  const loading = LOADING_OPTIONS[loadingIndex];
  const action = { ...ACTIONS[actionIndex], enabled: actionAvailability === "enabled" };
  const direction = DIRECTIONS[directionIndex];
  const base = BASES[baseKey];
  const state: SemanticState = { origin, provenance, planContract, completeness, status, availability, loading, action, direction, disclosure };
  const diagnostics = compositionDiagnostics(base, state);

  return (
    <section className="ssg-variant ssg-variant-b">
      <VariantIntro eyebrow="B · typed composition lab" title="Adjust one axis without smuggling meaning into another">
        Each control writes exactly one typed field. The central specimen and JSON readout make accidental inference visible;
        pressure strips keep companions adjacent at every admitted size.
      </VariantIntro>

      <div className="ssg-lab-shell">
        <aside className="ssg-lab-controls">
          <header><Codicon name="codicon-settings" /><div><strong>Composition axes</strong><span>independent inputs</span></div></header>
          <label className="ssg-field"><span>Base identity</span><select value={baseKey} onChange={(event) => setBaseKey(event.target.value as BaseKey)}>{BASE_KEYS.map((key) => <option key={key} value={key}>{BASES[key].label} · {BASES[key].semanticId}</option>)}</select></label>
          <FieldSelect label="Surface tone" value={tone} values={["light", "dark"]} onChange={(value) => setTone(value as Tone)} />
          <FieldSelect label="Container selection" value={selection} values={["idle", "selected"]} onChange={(value) => setSelection(value as "selected" | "idle")} />
          <FieldSelect label="Origin" value={origin} values={["native", "browserMock"]} onChange={(value) => setOrigin(value as Origin)} />
          <FieldSelect label="Provenance" value={provenance} values={PROVENANCES} onChange={(value) => setProvenance(value as Provenance)} />
          <FieldSelect label="Plan contract" value={planContractInput} values={PLAN_CONTRACTS} onChange={(value) => setPlanContractInput(value as PlanContractInput)} />
          <FieldSelect label="Completeness" value={completenessInput} values={COMPLETENESS_VALUES} onChange={(value) => setCompletenessInput(value as CompletenessInput)} />
          <FieldSelect label="Operational status" value={status} values={STATUS_VALUES} onChange={(value) => setStatus(value as OperationalStatus)} />
          <label className="ssg-field"><span>Availability</span><select value={availabilityIndex} onChange={(event) => setAvailabilityIndex(Number(event.target.value))}><option value={-1}>none · no published subject</option>{AVAILABILITY_OPTIONS.map((item, index) => <option key={`${item.domain}-${item.disposition}`} value={index}>{item.domain}.{item.disposition}</option>)}</select></label>
          <label className="ssg-field"><span>Loading</span><select value={loadingIndex} onChange={(event) => setLoadingIndex(Number(event.target.value))}>{LOADING_OPTIONS.map((item, index) => <option key={item.kind} value={index}>{item.kind}</option>)}</select></label>
          <label className="ssg-field"><span>Action</span><select value={actionIndex} onChange={(event) => setActionIndex(Number(event.target.value))}>{ACTIONS.map((item, index) => <option key={item.verb} value={index}>{item.verb} · {item.tone}</option>)}</select></label>
          <FieldSelect label="Action availability" value={actionAvailability} values={["enabled", "disabled"]} onChange={(value) => setActionAvailability(value as "enabled" | "disabled")} />
          <label className="ssg-field"><span>Direction</span><select value={directionIndex} onChange={(event) => setDirectionIndex(Number(event.target.value))}>{DIRECTIONS.map((item, index) => <option key={`${item.namespace}-${item.value}`} value={index}>{item.namespace}.{item.value}</option>)}</select></label>
          <FieldSelect label="Disclosure" value={disclosure} values={["collapsed", "expanded", "leaf"]} onChange={(value) => setDisclosure(value as Disclosure)} />
        </aside>

        <main className="ssg-lab-stage">
          <header className="ssg-lab-stage-header">
            <div><span>LIVE COMPOSITION</span><h3>{base.label} keeps color ownership</h3></div>
            <Segmented value={simulation} values={["normal", "monochrome", "forced-colors", "protanopia", "deuteranopia"]} label="Perceptual simulation" onChange={(value) => setSimulation(value as "normal" | "monochrome" | "forced-colors" | "protanopia" | "deuteranopia")} />
          </header>

          <div className={`ssg-simulation is-${simulation} is-tone-${tone}`}>
            <section className={`ssg-composition-diagnostic ${diagnostics.length === 0 ? "is-valid" : "is-invalid"}`} role="status" aria-live="polite">
              <Codicon name={diagnostics.length === 0 ? "codicon-pass" : "codicon-error"} />
              <div>
                <strong>{diagnostics.length === 0 ? "Composition valid" : "Illegal combination"}</strong>
                {diagnostics.length === 0
                  ? <span>Every selected axis can coexist without semantic inference.</span>
                  : <ul>{diagnostics.map((diagnostic) => <li key={diagnostic}>{diagnostic}</li>)}</ul>}
              </div>
            </section>
            <section className="ssg-composition-stage">
              <FixedSlotGrammar base={base} state={state} selected={selection === "selected"} />
              <div className="ssg-axis-tail">
                <AxisField label="Plan contract"><PlanContractMark planContract={planContract} /></AxisField>
                <AxisField label="Direction"><DirectionMark direction={direction} /></AxisField>
                <AxisField label="Disclosure"><DisclosureButton disclosure={disclosure} /></AxisField>
              </div>
            </section>

            <section className="ssg-color-owner-proof">
              <header><strong>Base before / after</strong><span>same semantic ID · same categorical color <code>{base.color}</code></span></header>
              <div>
                <div><span>Before companions</span><BaseMark base={base} size={24} /></div>
                <Codicon name="codicon-arrow-right" />
                <div><span>After failure + destructive action</span><BaseMark base={base} size={24} /><StatusMark status="failure" /><ActionButton action={{ verb: "Close", tone: "destructive", enabled: true }} /></div>
              </div>
            </section>

            <section className="ssg-size-grid">
              {[12, 16, 24, 32].map((size) => <SizeSpecimen key={size} size={size} base={base} state={state} />)}
            </section>
          </div>

          <section className="ssg-combination-review">
            <div className="ssg-review-column is-legal">
              <header><Codicon name="codicon-pass" /><div><strong>Legal compositions</strong><span>coexistence never means implication</span></div></header>
              <ul>
                <li><OriginMark origin="native" /><StatusMark status="failure" /><p>Native evidence may fail.</p></li>
                <li><OriginMark origin="browserMock" /><StatusMark status="idle" /><p>Browser mock emits no warning by default.</p></li>
                <li><CompletenessMark completeness="truncated" /><StatusMark status="warning" /><p>Truncation and warning are separate facts.</p></li>
                <li><AvailabilityMark availability={AVAILABILITY_OPTIONS[0]} /><StatusMark status="failure" /><p>A capability can exist while one operation fails.</p></li>
                <li><CompletenessMark completeness="notRetained" /><AvailabilityMark availability={AVAILABILITY_OPTIONS[0]} /><p>Evidence may be available live but not retained.</p></li>
              </ul>
            </div>
            <div className="ssg-review-column is-illegal">
              <header><Codicon name="codicon-error" /><div><strong>Illegal presentations</strong><span>rejected grammar, shown as annotated examples</span></div></header>
              <ul>
                <li><span className="ssg-illegal-demo"><Codicon name="codicon-loading codicon-modifier-spin" /><s>Working…</s></span><p>Busy must not replace the action verb.</p></li>
                <li><span className="ssg-illegal-demo"><Codicon name="codicon-circle-slash" /> notRetained = unavailable</span><p>Completeness cannot answer capability.</p></li>
                <li><span className="ssg-triple-overlay"><Codicon name="codicon-list-filter" /><i>!</i><b>…</b><em>3</em></span><p>12/16 px forbids triple overlay.</p></li>
                <li><span className="ssg-illegal-leaf"><Codicon name="codicon-primitive-dot" /><s>button</s> leaf</span><p>A leaf cannot expose disclosure interaction.</p></li>
                <li><span className="ssg-illegal-demo"><Codicon name="codicon-loading" /> 67% · 14s left</span><p>Indeterminate work cannot invent percent or ETA.</p></li>
              </ul>
            </div>
          </section>
        </main>

        <aside className="ssg-lab-readout"><TypedReadout value={{ baseIdentity: base, semanticState: state, presentationOnly: { tone, selection, simulation } }} title="Composition state" /></aside>
      </div>
    </section>
  );
}

interface LifecycleFrame {
  readonly label: string;
  readonly liveCopy: string;
  readonly ariaBusy: boolean;
  readonly base: BaseIdentity;
  readonly state: SemanticState;
  readonly terminalCounter?: {
    readonly current: number;
    readonly total: number;
    readonly unit: string;
  };
}

interface Lifecycle {
  readonly id: "open" | "cancel" | "preview-replace" | "source-drift";
  readonly label: string;
  readonly purpose: string;
  readonly frames: readonly LifecycleFrame[];
}

const LIFECYCLES: readonly Lifecycle[] = [
  {
    id: "open",
    label: "Open",
    purpose: "Indeterminate authorization becomes a bounded object counter only when a denominator exists.",
    frames: [
      {
        label: "Ready",
        liveCopy: "Ready to open sales_2026.parquet.",
        ariaBusy: false,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, completeness: null, status: "idle", availability: null, loading: { kind: "none" }, action: { verb: "Open", tone: "primary", enabled: true } },
      },
      {
        label: "Authorizing",
        liveCopy: "Authorizing source access.",
        ariaBusy: true,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: null, status: "busy", availability: null, loading: { kind: "indeterminate", label: "Authorizing source" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "Capturing",
        liveCopy: "Captured 18 of 42 structure objects.",
        ariaBusy: true,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: null, status: "busy", availability: null, loading: { kind: "bounded-counter", label: "Capturing structure", current: 18, total: 42, unit: "objects" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "Published",
        liveCopy: "Open completed. Structure is available.",
        ariaBusy: false,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, completeness: "complete", status: "success", loading: { kind: "none" }, action: { verb: "Reveal", tone: "neutral", enabled: true } },
      },
    ],
  },
  {
    id: "cancel",
    label: "Page Detail cancel",
    purpose: "Cancel one Page Detail read: 14 total operations, with a frozen drain target of 6 outstanding reads at acceptance.",
    frames: [
      {
        label: "Reading detail",
        liveCopy: "Page Detail completed 8 of 14 operations; 6 remain outstanding.",
        ariaBusy: true,
        base: BASES.page,
        state: { ...SCENARIOS[4].state, status: "busy", loading: { kind: "bounded-counter", label: "Reading Page Detail", current: 8, total: 14, unit: "operations" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "Cancel accepted",
        liveCopy: "Cancellation accepted; 0 of 6 outstanding Page Detail reads drained.",
        ariaBusy: true,
        base: BASES.page,
        state: { ...SCENARIOS[4].state, status: "busy", loading: { kind: "canceling-drain", label: "Canceling Page Detail", drained: 0, drainTarget: 6, unit: "outstanding reads drained" }, action: { verb: "Cancel", tone: "destructive", enabled: false } },
      },
      {
        label: "Draining",
        liveCopy: "Drained 4 of 6 outstanding Page Detail reads.",
        ariaBusy: true,
        base: BASES.page,
        state: { ...SCENARIOS[4].state, status: "busy", loading: { kind: "canceling-drain", label: "Canceling Page Detail", drained: 4, drainTarget: 6, unit: "outstanding reads drained" }, action: { verb: "Cancel", tone: "destructive", enabled: false } },
      },
      {
        label: "Canceled",
        liveCopy: "Page Detail canceled after 6 of 6 outstanding reads drained.",
        ariaBusy: false,
        base: BASES.page,
        state: { ...SCENARIOS[4].state, status: "canceled", loading: { kind: "none" }, action: { verb: "Inspect", tone: "neutral", enabled: true } },
        terminalCounter: { current: 6, total: 6, unit: "outstanding reads drained" },
      },
    ],
  },
  {
    id: "preview-replace",
    label: "Preview replace",
    purpose: "The existing Preview remains identified while one replace operation occupies its own loading slot.",
    frames: [
      {
        label: "Current Preview",
        liveCopy: "Preview contains 100 retained rows.",
        ariaBusy: false,
        base: BASES.rowGroup,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: "truncated", action: { verb: "Inspect", tone: "neutral", enabled: true } },
      },
      {
        label: "Replace requested",
        liveCopy: "Replacing Preview for Row Group 17.",
        ariaBusy: true,
        base: BASES.rowGroup,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: "truncated", status: "busy", loading: { kind: "replacing", label: "Replacing Preview" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "New read",
        liveCopy: "Read 64 of 100 requested rows for the replacement.",
        ariaBusy: true,
        base: BASES.rowGroup,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: "truncated", status: "busy", loading: { kind: "bounded-counter", label: "Reading replacement", current: 64, total: 100, unit: "rows" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "Replaced",
        liveCopy: "Preview replaced with 100 rows.",
        ariaBusy: false,
        base: BASES.rowGroup,
        state: { ...SCENARIOS[0].state, provenance: "observedRead", completeness: "complete", status: "success", action: { verb: "Inspect", tone: "neutral", enabled: true } },
      },
    ],
  },
  {
    id: "source-drift",
    label: "Source drift",
    purpose: "A failed fresh Live Read does not mutate complete retained evidence; Open Latest creates a distinct Session.",
    frames: [
      {
        label: "Bound revision",
        liveCopy: "Revision 41 remains bound and complete.",
        ariaBusy: false,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, provenance: "sourceArtifact", completeness: "complete", action: { verb: "Reveal", tone: "neutral", enabled: true } },
      },
      {
        label: "Drift observed",
        liveCopy: "The canonical source changed after Revision 41 was bound.",
        ariaBusy: false,
        base: BASES.parquet,
        state: { ...SCENARIOS[7].state, loading: { kind: "none" }, action: { verb: "Refresh", tone: "primary", enabled: true } },
      },
      {
        label: "Open Latest",
        liveCopy: "Opening the latest source as a new Session.",
        ariaBusy: true,
        base: BASES.parquet,
        state: { ...SCENARIOS[7].state, status: "busy", loading: { kind: "replacing", label: "Opening latest revision" }, action: { verb: "Cancel", tone: "destructive", enabled: true } },
      },
      {
        label: "New revision",
        liveCopy: "Revision 42 opened in a new Session; Revision 41 is unchanged.",
        ariaBusy: false,
        base: BASES.parquet,
        state: { ...SCENARIOS[0].state, status: "success", action: { verb: "Reveal", tone: "neutral", enabled: true } },
      },
    ],
  },
] as const;

function TheaterStage({ frame, reduced, announce, osReduced = false }: { frame: LifecycleFrame; reduced: boolean; announce: boolean; osReduced?: boolean }): ReactNode {
  return (
    <section className={`ssg-theater-stage ${reduced ? "is-reduced" : "is-normal"}`} aria-busy={frame.ariaBusy}>
      <header><span>{reduced ? "FORCED REDUCE" : osReduced ? "NORMAL MOTION · OS REDUCED" : "NORMAL MOTION"}</span><strong>{frame.label}</strong><i>{frame.ariaBusy ? "aria-busy=true" : "aria-busy=false"} · aria-live={announce ? "polite" : "off"}</i></header>
      <div className="ssg-theater-object">
        <div className="ssg-theater-base-orbit" aria-hidden="true"><i /><i /></div>
        <BaseMark base={frame.base} size={32} />
        <div className="ssg-theater-companions" key={frame.label}>
          <OriginMark origin={frame.state.origin} />
          <CompletenessMark completeness={frame.state.completeness} />
          <StatusMark status={frame.state.status} />
          <AvailabilityMark availability={frame.state.availability} />
          <LoadingMark loading={frame.state.loading} />
          {frame.terminalCounter && (
            <StateChip
              icon="codicon-checklist"
              label={`${frame.terminalCounter.current} / ${frame.terminalCounter.total} ${frame.terminalCounter.unit}`}
              detail="Terminal drain evidence retained after Loading ended."
              tone="evidence-complete"
            />
          )}
        </div>
      </div>
      <div className="ssg-live-region" role="status" aria-live={announce ? "polite" : "off"} aria-atomic="true">
        <Codicon name="codicon-unmute" /><div><span>VISIBLE LIVE COPY</span><strong>{frame.liveCopy}</strong></div>
      </div>
      <div className="ssg-theater-action"><ActionButton action={frame.state.action} busy={frame.state.status === "busy"} /><span>verb remains “{frame.state.action.verb}”</span></div>
    </section>
  );
}

function LifecycleTheaterVariant(): ReactNode {
  const [lifecycleId, setLifecycleId] = useState<Lifecycle["id"]>("open");
  const [frameIndex, setFrameIndex] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [osReduced, setOsReduced] = useState(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const lifecycle = LIFECYCLES.find((item) => item.id === lifecycleId) ?? LIFECYCLES[0];
  const frame = lifecycle.frames[frameIndex] ?? lifecycle.frames[0];

  useEffect(() => {
    setFrameIndex(0);
    setPlaying(false);
  }, [lifecycleId]);

  useEffect(() => {
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    const update = (): void => setOsReduced(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);

  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => {
      setFrameIndex((current) => {
        if (current >= lifecycle.frames.length - 1) {
          setPlaying(false);
          return current;
        }
        return current + 1;
      });
    }, 1450);
    return () => window.clearInterval(timer);
  }, [lifecycle.frames.length, playing]);

  const step = useCallback(() => {
    setPlaying(false);
    setFrameIndex((current) => (current + 1) % lifecycle.frames.length);
  }, [lifecycle.frames.length]);

  return (
    <section className="ssg-variant ssg-variant-c">
      <VariantIntro eyebrow="C · lifecycle and motion theater" title="State changes are events, not decorative animation">
        Play or step four explicit lifecycles. Normal and forced-reduced surfaces share identical semantics, live copy,
        counters, and actions; only nonessential motion stops.
      </VariantIntro>

      <div className="ssg-theater-shell">
        <header className="ssg-theater-toolbar">
          <div className="ssg-lifecycle-tabs" role="group" aria-label="Lifecycles">
            {LIFECYCLES.map((item) => <button key={item.id} type="button" aria-pressed={item.id === lifecycleId} className={item.id === lifecycleId ? "is-active" : ""} onClick={() => setLifecycleId(item.id)}>{item.label}</button>)}
          </div>
          <div className="ssg-transport" role="toolbar" aria-label="Lifecycle playback">
            <button type="button" onClick={() => setPlaying((value) => !value)} aria-label={playing ? "Pause lifecycle" : "Play lifecycle"}><Codicon name={playing ? "codicon-debug-pause" : "codicon-play"} />{playing ? "Pause" : "Play"}</button>
            <button type="button" onClick={step} aria-label="Step lifecycle"><Codicon name="codicon-debug-step-over" />Step</button>
            <button type="button" onClick={() => { setPlaying(false); setFrameIndex(0); }} aria-label="Reset lifecycle"><Codicon name="codicon-debug-restart" />Reset</button>
          </div>
        </header>

        <div className="ssg-lifecycle-purpose"><Codicon name="codicon-info" /><p><strong>{lifecycle.label}</strong>{lifecycle.purpose}</p><span>No fake % · no ETA</span></div>

        <div className="ssg-timeline" role="group" aria-label={`${lifecycle.label} timeline`}>
          {lifecycle.frames.map((item, index) => (
            <button key={item.label} type="button" aria-pressed={index === frameIndex} className={`${index === frameIndex ? "is-active" : ""} ${index < frameIndex ? "is-past" : ""}`} onClick={() => { setPlaying(false); setFrameIndex(index); }}>
              <i>{index + 1}</i><span>{item.label}</span><small>{item.ariaBusy ? "busy" : "settled"}</small>
            </button>
          ))}
        </div>

        {osReduced && (
          <div className="ssg-motion-note">
            <Codicon name="codicon-info" />
            <p><strong>This machine already requests reduced motion.</strong>Both lanes are therefore flattened and the left one is labelled OS REDUCED rather than claiming motion it is not showing. Turn the system setting off to judge the normal lane; nothing else about either frame changes.</p>
          </div>
        )}
        <div className="ssg-theater-pair">
          <TheaterStage frame={frame} reduced={false} announce osReduced={osReduced} />
          <TheaterStage frame={frame} reduced announce={false} />
        </div>

        <section className="ssg-accessibility-contract">
          <header><Codicon name="codicon-checklist" /><strong>Frame contract</strong><span>same in both motion modes</span></header>
          <div>
            <dl><dt>aria-busy</dt><dd>{String(frame.ariaBusy)}</dd><dt>aria-live</dt><dd>polite · atomic · one active comparison lane</dd><dt>Live copy</dt><dd>{frame.liveCopy}</dd></dl>
            <div className="ssg-counter-audit">
              <strong>Counter audit</strong>
              <LoadingMark loading={frame.state.loading} />
              <p>{frame.terminalCounter
                ? `Terminal counter retained: ${frame.terminalCounter.current} / ${frame.terminalCounter.total} ${frame.terminalCounter.unit}.`
                : frame.state.loading.kind === "indeterminate"
                  ? "No denominator exists, so no percentage is rendered."
                  : frame.state.loading.kind === "bounded-counter" || frame.state.loading.kind === "canceling-drain"
                    ? "A source-owned denominator exists; exact counts are rendered."
                    : "No progress claim is rendered for this frame."}</p>
            </div>
          </div>
        </section>

        <TypedReadout value={{ lifecycle: lifecycle.id, frameIndex, frame: frame.label, playing, ariaBusy: frame.ariaBusy, liveCopy: frame.liveCopy, terminalCounter: frame.terminalCounter ?? null, baseIdentity: frame.base, semanticState: frame.state, comparison: { normal: osReduced ? "companion enter suppressed by the OS reduce preference" : "companion enter admitted", forcedReduce: "nonessential motion stopped", osRequestsReduce: osReduced } }} title="Lifecycle state" />
      </div>
    </section>
  );
}

export function SemanticStateGrammarPrototype(): ReactNode {
  return (
    <PrototypeHarness variants={VARIANTS} defaultTone="dark" switcherClassName="ssg-prototype-switcher">
      {(variant) => (
        <div className={`ssg-prototype is-variant-${variant.toLowerCase()}`}>
          <header className="ssg-prototype-header">
            <div><span>THROWAWAY · TICKET 208 · STATIC FIXTURE</span><h1>Semantic State Grammar</h1><p>Fixed companions around an identity that state never repaints</p></div>
            <div className="ssg-contract-summary">
              <strong>Recommended candidate</strong>
              <span><Codicon name="codicon-symbol-color" />Base owns identity color</span>
              <span><Codicon name="codicon-layout" />State owns adjacent slots</span>
              <span><Codicon name="codicon-selection" />Selection owns container only</span>
            </div>
          </header>
          <main>{variant === "B" ? <CompositionLabVariant /> : variant === "C" ? <LifecycleTheaterVariant /> : <WorkbenchVariant />}</main>
        </div>
      )}
    </PrototypeHarness>
  );
}
