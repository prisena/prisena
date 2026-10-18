import type {
  ExecutionBinding,
  PlanPhaseFamily,
  QueryCaptureOutcomeV1,
  QueryCaptureProfileV1,
  QueryEvidenceSegmentV1,
  QueryRunEnvelopeV1,
  RunEvidenceRecordV1,
  RunPlanArtifactV1,
  RunPlanEvidenceLimitsV1,
  RunPlanNodeShortfallKindV1,
  RunPlanProjectionV1,
  SummaryRuleV1,
} from "../generated/wire/types";
import { validateRunEvidenceRecordV1 } from "../generated/wire/validators";
import { freezeWire, utf8ByteLength, validateWire, WireValidationError } from "./wire";
import type {
  PlanEvidence, PlanPhaseNotKept, RunEvidence, RunEvidenceInterruption, RunEvidenceSegment, RunEvidenceHead,
  RunEvidenceOperator, RunEvidenceObservation, RunEvidenceSummary, RunEvidenceEnd,
} from "../types";

export type {
  RunEvidence, RunEvidenceInterruption, RunEvidenceSegment, RunEvidenceHead, RunEvidenceOperator,
  RunEvidenceObservation, RunEvidenceSummary, RunEvidenceEnd,
} from "../types";

export interface RunEvidenceDecoderOptions {
  /** Trusted transfer allowance, checked against actual received bytes before decoding. */
  readonly maxBytes: number;
  /** Frozen request/producer facts, copied at construction to fence later caller edits. */
  readonly expected: Pick<RunEvidenceHead, "runId" | "sql" | "targetRevision" | "captureProfile" | "engineVersion">;
  /**
   * The positions of the plan phases the segment holds, ascending: all four
   * unless its Run's envelope named a phase its Worker could not keep
   * (`planPhasesNotKept`).
   */
  readonly planPhases?: readonly number[];
}

const RECORD_ORDER = { head: 0, planPhase: 1, operator: 2, observation: 3, summary: 4, end: 5 } as const;

/**
 * The plan phases of a complete segment, in segment order, exactly as the
 * Query executor produces them (ADR-0181 decision 3; Rust's
 * `RUN_PLAN_PHASES_V1`). The Planned and Executed phases draw the same
 * execution instance; only the Executed phase may link operator instances.
 */
const PLAN_PHASES: readonly {
  readonly nativeId: string;
  readonly nativeName: string;
  readonly family: PlanPhaseFamily;
  readonly executionBinding: ExecutionBinding;
}[] = [
  { nativeId: "logical.unoptimized", nativeName: "Unoptimized Logical Plan", family: "logical", executionBinding: "planOnly" },
  { nativeId: "logical.optimized", nativeName: "Optimized Logical Plan", family: "logical", executionBinding: "planOnly" },
  { nativeId: "physical.planned", nativeName: "Planned Physical Plan", family: "physical", executionBinding: "sameExecutionInstance" },
  { nativeId: "physical.executed", nativeName: "Executed Physical Plan", family: "runtime", executionBinding: "sameExecutionInstance" },
];
const EXECUTED_PHASE = PLAN_PHASES.length - 1;
const EVERY_PHASE: readonly number[] = Object.freeze(PLAN_PHASES.map((_, order) => order));

function requireEvidence(condition: unknown, detail: string): asserts condition {
  if (!condition) throw new WireValidationError("Run Evidence", detail);
}

function checkBytes(value: string, maximum: number, subject: string): void {
  requireEvidence(utf8ByteLength(value) <= maximum, `${subject} exceeds its declared UTF-8 byte limit`);
}

function shortfallLimit(kind: RunPlanNodeShortfallKindV1, limits: RunPlanEvidenceLimitsV1): number {
  return {
    nodes: limits.maxNodes, edges: limits.maxEdges, attributes: limits.maxAttributesPerNode,
    nodeKindBytes: limits.maxNodeKindBytes, nodeLabelBytes: limits.maxNodeLabelBytes,
    attributeNameBytes: limits.maxAttributeNameBytes, attributeValueBytes: limits.maxAttributeValueBytes,
    embeddedSubqueries: 0,
  }[kind];
}

function checkProjection(projection: RunPlanProjectionV1, artifact: RunPlanArtifactV1, limits: RunPlanEvidenceLimitsV1): void {
  requireEvidence(projection.derivedFrom === artifact.artifactId, "projection names a different artifact");
  requireEvidence(projection.nodes.length <= limits.maxNodes && projection.roots.length <= limits.maxNodes
    && projection.edges.length <= limits.maxEdges && projection.warnings.length <= limits.maxWarningsPerScope,
  "projection exceeds its declared collection limits");
  const ids = new Map<string, number>();
  const prefix = `${artifact.artifactId}/node/`;
  for (const node of projection.nodes) {
    requireEvidence(node.id.startsWith(prefix) && node.id.length > prefix.length && !ids.has(node.id), "projection node identity is invalid or repeated");
    ids.set(node.id, ids.size);
    checkBytes(node.nativeKind, limits.maxNodeKindBytes, "node kind");
    checkBytes(node.nativeLabel, limits.maxNodeLabelBytes, "node label");
    requireEvidence(node.attributes.length <= limits.maxAttributesPerNode, "node exceeds its declared attribute limit");
    for (const attribute of node.attributes) {
      checkBytes(attribute.name, limits.maxAttributeNameBytes, "attribute name");
      checkBytes(attribute.value, limits.maxAttributeValueBytes, "attribute value");
    }
    const kinds = new Set<RunPlanNodeShortfallKindV1>();
    for (const fact of node.shortfalls ?? []) {
      requireEvidence(!kinds.has(fact.kind) && fact.limit === shortfallLimit(fact.kind, limits)
        && fact.omitted > 0 && (fact.kind !== "nodes" || fact.atLeast)
        && fact.warningIndices.length <= limits.maxWarningsPerScope
        && new Set(fact.warningIndices).size === fact.warningIndices.length
        && fact.warningIndices.every((index) => index < projection.warnings.length), "node shortfall is inconsistent with its projection");
      kinds.add(fact.kind);
    }
    requireEvidence(projection.completeness !== "complete" || kinds.size === 0, "complete projection carries a shortfall");
  }
  const children = projection.nodes.map(() => [] as number[]);
  for (const edge of projection.edges) {
    const source = ids.get(edge.source);
    const target = ids.get(edge.target);
    requireEvidence(source !== undefined && target !== undefined, "projection edge names an absent node");
    children[source].push(target);
  }
  const roots = projection.roots.map((id) => {
    const index = ids.get(id);
    requireEvidence(index !== undefined, "projection root names an absent node");
    return index;
  });
  requireEvidence(new Set(roots).size === roots.length, "projection repeats a root");
  checkAcyclic(children);
  if (projection.completeness === "complete") {
    const seen = new Set<number>();
    const pending = [...roots];
    while (pending.length > 0) {
      const node = pending.pop()!;
      if (seen.has(node)) continue;
      seen.add(node);
      pending.push(...children[node]);
    }
    requireEvidence(seen.size === projection.nodes.length, "complete projection has unreachable nodes");
  }
}

/** Iterative walk: even a long hostile graph cannot exhaust the JavaScript stack. */
function checkAcyclic(children: readonly (readonly number[])[]): void {
  const colors = new Uint8Array(children.length);
  for (let root = 0; root < children.length; root++) {
    if (colors[root] !== 0) continue;
    colors[root] = 1;
    const stack = [{ node: root, next: 0 }];
    while (stack.length > 0) {
      const frame = stack.at(-1)!;
      const child = children[frame.node][frame.next++];
      if (child === undefined) { colors[frame.node] = 2; stack.pop(); continue; }
      requireEvidence(colors[child] !== 1, "graph contains a cycle");
      if (colors[child] === 0) { colors[child] = 1; stack.push({ node: child, next: 0 }); }
    }
  }
}

function groupKey(instance: number, name: string, variant: string): string {
  return JSON.stringify([instance, name, variant]);
}

function summaryRule(value: RunEvidenceSummary["value"]): SummaryRuleV1 {
  switch (value.variant) {
    case "startTimestamp": return "earliest";
    case "endTimestamp": return "latest";
    case "pruningMetrics": return "pruningSum";
    case "ratio": return "ratio";
    default: return "sum";
  }
}

/**
 * Incremental ADR-0181 NDJSON admission of one Run Evidence segment; a Run's
 * claim feeds it every chunk ([`RunEvidenceReader`]). Records and UTF-8
 * sequences may cross any chunk boundary. Line fragments are joined once, so
 * one large record does not cause quadratic concatenation. Runtime
 * collections become visible only after the entire segment validates.
 */
export class RunEvidenceDecoder {
  private readonly maxBytes: number;
  private expected: RunEvidenceDecoderOptions["expected"] | null;
  /** The positions of the phases the segment holds, ascending. */
  private readonly keptPhases: readonly number[];
  private decoder: TextDecoder | null = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  private fragments: string[] = [];
  private bytes = 0;
  private state: "reading" | "finished" | "failed" | "disposed" = "reading";
  private order = -1;
  private head: RunEvidenceHead | null = null;
  /** The admitted head, kept when a later record fails, so an interrupted claim keeps its plan facts. */
  private admittedHead: RunEvidenceHead | null = null;
  private plans: RunPlanArtifactV1[] = [];
  private operators: RunEvidenceOperator[] = [];
  private observations: RunEvidenceObservation[] = [];
  private summaries: RunEvidenceSummary[] = [];
  private end: RunEvidenceEnd | null = null;
  private byOperator: RunEvidenceObservation[][] = [];
  private groups = new Map<string, RunEvidenceObservation[]>();
  private summarized = new Set<string>();
  private result: RunEvidenceSegment | null = null;

  constructor({ maxBytes, expected, planPhases = EVERY_PHASE }: RunEvidenceDecoderOptions) {
    requireEvidence(Number.isSafeInteger(maxBytes) && maxBytes > 0, "requires a positive, exact byte allowance");
    requireEvidence(planPhases.every((order, index) => Number.isSafeInteger(order) && order >= 0
      && order < PLAN_PHASES.length && (index === 0 || order > planPhases[index - 1]!)),
    "names plan phases out of the executor's order");
    this.maxBytes = maxBytes;
    this.keptPhases = Object.freeze([...planPhases]);
    this.expected = freezeWire({ runId: expected.runId, sql: expected.sql, targetRevision: expected.targetRevision,
      engineVersion: expected.engineVersion, captureProfile: { ...expected.captureProfile } });
  }

  /**
   * Complete received artifacts, checked against their plan-local contract.
   * Runtime instance links are validated only at finish, after the operators
   * arrive; an interrupted-delivery caller must leave those links unavailable.
   */
  get completePlanPhases(): readonly RunPlanArtifactV1[] { return Object.freeze([...this.plans]); }

  /** The head record once it arrived and validated, also after a later refusal; `null` once disposed. */
  get completeHead(): RunEvidenceHead | null { return this.admittedHead; }

  push(chunk: Uint8Array): void {
    this.requireReading();
    try {
      requireEvidence(chunk.byteLength <= this.maxBytes - this.bytes, "exceeds its trusted byte allowance");
      this.bytes += chunk.byteLength;
      requireEvidence(this.end === null || chunk.byteLength === 0, "has bytes after its end record");
      // Admit each complete line before decoding the next. A later invalid
      // UTF-8 byte in this same transfer must not erase an already received
      // complete plan phase. Tails still stream through the fatal decoder.
      let start = 0;
      for (let newline = chunk.indexOf(10); newline !== -1; newline = chunk.indexOf(10, start)) {
        this.consumeText(this.decoder!.decode(chunk.subarray(start, newline + 1), { stream: true }));
        start = newline + 1;
      }
      if (start < chunk.byteLength) this.consumeText(this.decoder!.decode(chunk.subarray(start), { stream: true }));
    } catch (error) { this.fail(error); }
  }

  finish(): RunEvidenceSegment {
    if (this.state === "finished") return this.result!;
    this.requireReading();
    try {
      this.consumeText(this.decoder!.decode());
      requireEvidence(this.fragments.length === 0, "ends inside an NDJSON record");
      requireEvidence(this.head !== null && this.end !== null, "has no complete head and end records");
      this.checkComplete();
      const result = freezeWire({ head: this.head, planPhases: this.plans, operators: this.operators,
        observations: this.observations, summaries: this.summaries, end: this.end });
      this.result = result;
      this.state = "finished";
      this.releaseBuffers();
      return result;
    } catch (error) { return this.fail(error); }
  }

  /** Releases the decoder's ownership; immutable snapshots already returned belong to their caller. */
  dispose(): void {
    this.state = "disposed";
    this.releaseBuffers();
    this.head = null;
    this.admittedHead = null;
    this.plans = [];
    this.operators = [];
    this.observations = [];
    this.summaries = [];
    this.end = null;
    this.result = null;
  }

  private requireReading(): void { requireEvidence(this.state === "reading", `decoder is ${this.state}`); }

  private releaseBuffers(): void {
    this.decoder = null;
    this.fragments = [];
    this.expected = null;
    this.byOperator = [];
    this.groups.clear();
    this.summarized.clear();
  }

  private fail(error: unknown): never {
    this.state = "failed";
    this.releaseBuffers();
    this.head = null;
    this.operators = [];
    this.observations = [];
    this.summaries = [];
    this.end = null;
    if (error instanceof WireValidationError) throw error;
    throw new WireValidationError("Run Evidence", "is not valid UTF-8 NDJSON");
  }

  private consumeText(text: string): void {
    let start = 0;
    for (let newline = text.indexOf("\n"); newline !== -1; newline = text.indexOf("\n", start)) {
      this.fragments.push(text.slice(start, newline));
      const line = this.fragments.length === 1 ? this.fragments[0] : this.fragments.join("");
      this.fragments = [];
      const value: unknown = JSON.parse(line);
      this.consumeRecord(freezeWire(validateWire(value, validateRunEvidenceRecordV1, "Run Evidence record")));
      start = newline + 1;
    }
    if (start < text.length) {
      requireEvidence(this.end === null, "has bytes after its end record");
      this.fragments.push(text.slice(start));
    }
  }

  private consumeRecord(record: RunEvidenceRecordV1): void {
    const order = RECORD_ORDER[record.record];
    requireEvidence(this.end === null && order >= this.order, "records are out of order or follow the end");
    requireEvidence(this.head !== null || record.record === "head", "does not start with its head record");
    requireEvidence(order <= RECORD_ORDER.planPhase || this.plans.length === this.keptPhases.length,
      "does not hold every plan phase it keeps before its runtime and end records");
    this.order = order;
    if (record.record === "head") {
      requireEvidence(this.head === null && this.expected !== null, "repeats its head record");
      const expected = this.expected;
      requireEvidence(record.runId === expected.runId && record.sql === expected.sql
        && record.targetRevision === expected.targetRevision && record.engineVersion === expected.engineVersion
        && record.captureProfile.runtimeMetrics === expected.captureProfile.runtimeMetrics,
      "head does not echo its frozen Run Input and producer");
      requireEvidence(record.plan.producer.engineVersion === record.engineVersion, "plan producer names another engine version");
      requireEvidence(record.plan.warnings.length <= record.plan.limits.maxWarningsPerScope, "head exceeds its declared warning limit");
      this.head = record;
      this.admittedHead = record;
      return;
    }
    const head = this.head!;
    if (record.record === "planPhase") { this.consumePlan(record.artifact, head); return; }
    if (record.record === "end") { this.end = record; return; }
    requireEvidence(head.captureProfile.runtimeMetrics !== "off", "metrics-off segment carries runtime records");
    if (record.record === "operator") {
      requireEvidence(record.instance === this.operators.length, "operator instances are not unique contiguous preorder IDs");
      requireEvidence(record.metrics !== "notExposed" || record.observations === 0, "operator without metrics declares observations");
      this.operators.push(record);
      this.byOperator.push([]);
    } else if (record.record === "observation") {
      const operator = this.operators[record.instance];
      const prior = this.observations.at(-1);
      const observations = this.byOperator[record.instance];
      requireEvidence(operator !== undefined && observations !== undefined, "observation names an absent operator");
      requireEvidence(!prior || prior.instance <= record.instance, "observation operator order regresses");
      requireEvidence(record.position === observations.length && observations.length < operator.observations,
        "observation position is repeated, missing or beyond its operator's count");
      observations.push(record);
      this.observations.push(record);
      if (record.value.variant !== "custom") {
        const key = groupKey(record.instance, record.name, record.value.variant);
        const group = this.groups.get(key);
        if (group) group.push(record);
        else this.groups.set(key, [record]);
      }
    } else {
      this.consumeSummary(record);
    }
  }

  private consumePlan(artifact: RunPlanArtifactV1, head: RunEvidenceHead): void {
    const limits = head.plan.limits;
    const position = this.plans.length;
    // The phase at this place of the segment: the next one it keeps.
    const order = this.keptPhases[position];
    const expected = order === undefined ? undefined : PLAN_PHASES[order];
    requireEvidence(order !== undefined && expected !== undefined && position < limits.maxArtifacts,
      "exceeds its declared plan-phase limit");
    requireEvidence(artifact.artifactId.startsWith(`${head.runId}/`)
      && !this.plans.some((plan) => plan.artifactId === artifact.artifactId)
      && artifact.phase.nativeId === expected.nativeId && artifact.phase.order === order
      && artifact.phase.family === expected.family && artifact.executionBinding === expected.executionBinding,
    "plan phase identity or order is invalid");
    const raw = artifact.raw;
    requireEvidence(raw.capturedBytes === utf8ByteLength(raw.text) && raw.capturedBytes <= raw.originalBytes
      && raw.capturedBytes <= limits.maxRawBytes
      && (raw.completeness !== "complete" || raw.capturedBytes === raw.originalBytes), "Raw plan byte counts or limits are inconsistent");
    requireEvidence(artifact.warnings.length <= limits.maxWarningsPerScope, "plan phase exceeds its declared warning limit");
    const mayLink = order === EXECUTED_PHASE && head.captureProfile.runtimeMetrics !== "off";
    for (const projection of artifact.projections) {
      checkProjection(projection, artifact, limits);
      requireEvidence(mayLink || projection.nodes.every((node) => node.operatorInstanceId === undefined),
        "only a collected executed phase may reference operator instances");
    }
    this.plans.push(artifact);
  }

  private consumeSummary(summary: RunEvidenceSummary): void {
    const key = groupKey(summary.instance, summary.name, summary.value.variant);
    const sources = this.groups.get(key);
    requireEvidence(sources !== undefined && !this.summarized.has(key), "summary names an absent or repeated observation group");
    requireEvidence(summary.sources.length === sources.length
      && summary.sources.every((position, index) => position === sources[index].position),
    "summary sources are not the complete ascending observation group");
    requireEvidence(summary.metricType === sources[0].metricType && summary.rule === summaryRule(summary.value),
      "summary type or engine rule differs from its sources");
    const timed = summary.value.variant === "time" || summary.value.variant === "elapsedCompute"
      || summary.value.variant === "startTimestamp" || summary.value.variant === "endTimestamp";
    if (timed) {
      const recorded = sources.filter(({ value }) => (value.variant === "time" || value.variant === "elapsedCompute")
        ? value.nanos !== "0" : (value.variant === "startTimestamp" || value.variant === "endTimestamp") && value.timestamp !== null).length;
      requireEvidence(summary.recorded === recorded, "time or timestamp summary has an inconsistent recorded-source count");
    } else requireEvidence(summary.recorded === undefined, "non-time summary carries a recorded-source count");
    const first = sources[0].value;
    if (summary.value.variant === "ratio" && first.variant === "ratio") {
      requireEvidence(summary.value.mergeStrategy === first.mergeStrategy && summary.value.displayRawValues === first.displayRawValues,
        "ratio summary does not preserve its first source's engine strategy");
    }
    this.summarized.add(key);
    this.summaries.push(summary);
  }

  private checkComplete(): void {
    const end = this.end!;
    requireEvidence(this.plans.length === this.keptPhases.length && end.planPhases === this.keptPhases.length,
      "does not hold every plan phase it keeps");
    requireEvidence(end.operatorInstances === this.operators.length
      && end.observations === this.observations.length && end.summaries === this.summaries.length,
    "end counts differ from the delivered records");
    requireEvidence(this.operators.every((operator) => this.byOperator[operator.instance].length === operator.observations),
      "operator observation counts are incomplete");
    requireEvidence(this.summarized.size === this.groups.size, "not every non-Custom observation group has its engine summary");
    this.checkOperators();
    this.checkExecutedLinks();
  }

  /**
   * ADR-0181 decision 6: with operator records, every Executed node names the
   * instance it draws, of the same kind (a prefix when the projection cut
   * that kind), its root draws the executed root and each edge is a parent
   * edge of the graph; without them, no node names one. Other phases were
   * already refused any link at admission.
   */
  private checkExecutedLinks(): void {
    const linked = this.operators.length > 0;
    // One pass over the graph's parent edges keeps the edge check linear.
    const graphEdges = new Set<string>();
    for (const operator of this.operators) {
      for (const slot of operator.parents) graphEdges.add(`${slot.parent}>${operator.instance}`);
    }
    // An Executed phase its Worker could not keep links nothing.
    const executed = this.plans.find((plan) => plan.phase.order === EXECUTED_PHASE);
    for (const projection of executed?.projections ?? []) {
      const instances = new Map<string, number>();
      for (const node of projection.nodes) {
        if (!linked) {
          requireEvidence(node.operatorInstanceId === undefined, "executed plan node names an operator instance the segment does not hold");
          continue;
        }
        const instance = node.operatorInstanceId;
        const operator = instance === undefined ? undefined : this.operators[instance];
        requireEvidence(instance !== undefined && operator !== undefined, "executed plan node names no operator instance or an absent one");
        const cut = node.shortfalls?.find((fact) => fact.kind === "nodeKindBytes");
        requireEvidence(cut === undefined ? operator.nativeKind === node.nativeKind
          : operator.nativeKind.startsWith(node.nativeKind)
            && utf8ByteLength(operator.nativeKind) === utf8ByteLength(node.nativeKind) + cut.omitted,
        "executed plan node draws a different operator kind");
        instances.set(node.id, instance);
      }
      if (!linked) continue;
      requireEvidence(projection.roots.every((root) => instances.get(root) === 0), "executed projection root is not the executed root");
      for (const edge of projection.edges) {
        requireEvidence(graphEdges.has(`${instances.get(edge.source)}>${instances.get(edge.target)}`),
          "executed projection edge is not an edge of the executed graph");
      }
    }
  }

  private checkOperators(): void {
    if (this.operators.length === 0) return;
    const children = this.operators.map(() => [] as { child: number; input: number }[]);
    const slots = new Set<string>();
    for (const operator of this.operators) {
      requireEvidence(operator.instance === 0 ? operator.parents.length === 0 : operator.parents.length > 0,
        "operator graph has an invalid root or disconnected instance");
      for (const edge of operator.parents) {
        requireEvidence(this.operators[edge.parent] !== undefined && edge.parent !== operator.instance,
          "operator parent is absent or self-referential");
        const slot = `${edge.parent}:${edge.input}`;
        requireEvidence(!slots.has(slot), "operator graph repeats a parent input slot");
        slots.add(slot);
        children[edge.parent].push({ child: operator.instance, input: edge.input });
      }
    }
    for (const inputs of children) {
      inputs.sort((left, right) => left.input - right.input);
      requireEvidence(inputs.every((edge, index) => edge.input === index), "operator graph skips a parent input slot");
    }
    checkAcyclic(children.map((inputs) => inputs.map((edge) => edge.child)));
    const seen = new Set<number>();
    const pending = [0];
    while (pending.length > 0) {
      const instance = pending.pop()!;
      if (seen.has(instance)) continue;
      requireEvidence(instance === seen.size, "operator identities do not follow deterministic preorder");
      seen.add(instance);
      for (let index = children[instance].length - 1; index >= 0; index--) pending.push(children[instance][index].child);
    }
    requireEvidence(seen.size === this.operators.length, "operator graph is disconnected");
  }
}

/** The fixed length of every Run Evidence chunk but a segment's last (ADR-0181 decision 2). */
export const RUN_EVIDENCE_CHUNK_BYTES = 1024 * 1024;

/**
 * What a Run's claim knows of its segment before the first chunk: the frozen
 * Run Input, the binding its Results (or, without them, its envelope)
 * restated, and its Run envelope, which states the Capture Outcome and the
 * segment's geometry and counts. The Host validated the envelope's own
 * coherence; the reader checks the segment against it.
 */
export interface RunEvidenceExpectation {
  readonly origin: "native" | "browserMock";
  /** The Worker-local Job identity the Run's envelope names. */
  readonly runId: string;
  readonly sql: string;
  readonly targetRevision: string;
  /** The Run Input's, frozen at acceptance. */
  readonly captureProfile: QueryCaptureProfileV1;
  /** The engine version the Run's Results header or envelope states. */
  readonly engineVersion: string;
  readonly envelope: Pick<QueryRunEnvelopeV1, "capture" | "evidenceSegment">;
}

/** Why a claim stopped reading a segment before it ended. */
export type RunEvidenceStop =
  /** The reader canceled while the evidence was being kept (ADR-0181 decision 5). */
  | { readonly kind: "canceled" }
  /** Delivery failed: the Worker stopped, a chunk was refused or one failed validation. */
  | { readonly kind: "interrupted"; readonly reason: RunEvidenceInterruption };

const PLAN_PHASE_COUNT = PLAN_PHASES.length;

function keepsRuntimeMetrics(capture: QueryCaptureOutcomeV1): boolean {
  return capture.outcome === "complete" || capture.outcome === "incomplete" || capture.outcome === "partial";
}

/**
 * The phases a Run's envelope names not kept (acceptance findings 1 and 2),
 * each with its executor identity, or `null` when they are not one ascending
 * run of distinct positions that, with the phases the segment holds, are
 * the executor's four.
 */
function phasesNotKept(segment: QueryEvidenceSegmentV1): readonly PlanPhaseNotKept[] | null {
  const named = segment.planPhasesNotKept ?? [];
  const ordered = named.every((phase, index) => index === 0 || phase.phase > named[index - 1]!.phase);
  if (!ordered || segment.planPhases + named.length !== PLAN_PHASE_COUNT) return null;
  const phases: PlanPhaseNotKept[] = [];
  for (const { phase: order, budget, budgetMib } of named) {
    const phase = PLAN_PHASES[order];
    if (phase === undefined) return null;
    phases.push(freezeWire({
      phase: freezeWire({ nativeId: phase.nativeId, nativeName: phase.nativeName, order, family: phase.family }),
      budget,
      budgetMib,
    }));
  }
  return Object.freeze(phases);
}

/**
 * One Run's segment as its claim reads it (ADR-0181 decisions 2, 5 and 7):
 * every chunk in ordinal order through the strict [`RunEvidenceDecoder`],
 * then either the whole segment, checked against the counts its envelope
 * states, or — when delivery stopped — what arrived complete. The result is
 * the Run Tab's [`RunEvidence`]; nothing here computes a metric value.
 *
 * On a stop the plan phases that arrived whole are kept and every
 * observation is dropped: observations arrive whole or not at all. The
 * Capture Outcome becomes `notKept` (`deliveryInterrupted`, or
 * `canceledWhileKeeping` for the reader's cancel), except where nothing was
 * kept to lose: a `notCollected` or already `notKept` capture stands.
 *
 * The phases the Worker could not keep are the envelope's
 * (`planPhasesNotKept`); the segment holds every other one, in order. A
 * segment of no byte and no chunk is absent: the Worker's staged evidence
 * admitted nothing of it, so there is nothing to fetch and the Run's
 * evidence is its envelope's account alone.
 */
export class RunEvidenceReader {
  readonly bytes: number;
  readonly chunks: number;
  private readonly expected: RunEvidenceExpectation;
  /** The phases the Worker could not keep; `null` for an envelope that names them incoherently. */
  private readonly notKept: readonly PlanPhaseNotKept[] | null;
  /** No byte and no chunk: the envelope states no segment. */
  private readonly absent: boolean;
  private decoder: RunEvidenceDecoder | null;
  private result: RunEvidence | null = null;

  constructor(expected: RunEvidenceExpectation) {
    this.expected = expected;
    const segment = expected.envelope.evidenceSegment;
    this.bytes = segment.bytes;
    this.chunks = segment.chunks;
    this.notKept = phasesNotKept(segment);
    this.absent = segment.bytes === 0 && segment.chunks === 0;
    const notKept = new Set(this.notKept?.map(({ phase }) => phase.order) ?? []);
    let decoder: RunEvidenceDecoder | null = null;
    try {
      // The decoder's allowance is the envelope's exact segment length.
      if (!this.absent) {
        decoder = new RunEvidenceDecoder({
          maxBytes: segment.bytes,
          expected: {
            runId: expected.runId,
            sql: expected.sql,
            targetRevision: expected.targetRevision,
            engineVersion: expected.engineVersion,
            captureProfile: expected.captureProfile,
          },
          planPhases: EVERY_PHASE.filter((order) => !notKept.has(order)),
        });
      }
    } catch {
      // A segment no allowance admits is read as one that failed validation.
    }
    this.decoder = decoder;
  }

  /**
   * Whether the envelope states a segment a claim can follow: whole 1 MiB
   * chunks but the last, or — absent — none at all, its every phase named
   * not kept and no metric kept.
   */
  get readable(): boolean {
    const segment = this.expected.envelope.evidenceSegment;
    if (segment.chunkBytes !== RUN_EVIDENCE_CHUNK_BYTES || this.notKept === null) return false;
    if (this.absent) {
      return segment.planPhases === 0 && !keepsRuntimeMetrics(this.expected.envelope.capture);
    }
    return this.decoder !== null
      && Number.isSafeInteger(segment.bytes) && segment.bytes > 0
      && segment.chunks === Math.ceil(segment.bytes / RUN_EVIDENCE_CHUNK_BYTES);
  }

  /** Admit the next chunk; a refusal is a `WireValidationError`. */
  chunk(bytes: Uint8Array): void {
    if (this.decoder === null || this.result !== null) {
      throw new WireValidationError("Run Evidence", "is no longer being read");
    }
    this.decoder.push(bytes);
  }

  /** The whole segment, once its last chunk arrived; a refusal is a `WireValidationError`. */
  complete(): RunEvidence {
    if (this.result) return this.result;
    const capture = this.expected.envelope.capture;
    const notKept = this.notKept;
    if (this.absent) {
      // Nothing to read: the envelope's account is the Run's evidence.
      requireEvidence(this.readable && notKept !== null, "states an absent segment it cannot have");
      const evidence: RunEvidence = Object.freeze({
        origin: this.expected.origin,
        capture,
        interruption: null,
        plan: planEvidence(this.expected.origin, null, [], notKept),
        metrics: null,
      });
      this.result = evidence;
      return evidence;
    }
    if (this.decoder === null || notKept === null) throw new WireValidationError("Run Evidence", "is no longer being read");
    const segment = this.decoder.finish();
    const stated = this.expected.envelope.evidenceSegment;
    // The envelope stated these counts before a byte arrived (ADR-0181
    // decision 2); a segment that disagrees is another segment.
    requireEvidence(segment.end.planPhases === stated.planPhases
      && segment.end.operatorInstances === stated.operatorInstances
      && segment.end.observations === stated.observations
      && segment.end.summaries === stated.summaries, "end counts differ from the Run envelope");
    requireEvidence((capture.outcome === "notCollected") === (segment.head.captureProfile.runtimeMetrics === "off"),
      "Capture Outcome disagrees with the Run Input's capture profile");
    const keeps = keepsRuntimeMetrics(capture);
    requireEvidence(keeps ? segment.operators.length > 0 : segment.operators.length === 0,
      "runtime records disagree with the Capture Outcome");
    const evidence: RunEvidence = Object.freeze({
      origin: this.expected.origin,
      capture,
      interruption: null,
      plan: planEvidence(this.expected.origin, segment.head, segment.planPhases, notKept),
      metrics: keeps
        ? Object.freeze({ operators: segment.operators, observations: segment.observations, summaries: segment.summaries })
        : null,
    });
    this.release();
    this.result = evidence;
    return evidence;
  }

  /** What arrived complete before `stop`; never throws. */
  stopped(stop: RunEvidenceStop): RunEvidence {
    if (this.result) return this.result;
    const decoder = this.decoder;
    // Links to operator instances are validated only against a whole
    // segment's operators; with every observation dropped, no node keeps one.
    const phases = (decoder?.completePlanPhases ?? []).map(withoutInstanceLinks);
    const reported = this.expected.envelope.capture;
    const lost = reported.outcome !== "notCollected" && reported.outcome !== "notKept";
    const capture: QueryCaptureOutcomeV1 = !lost ? reported
      : stop.kind === "canceled"
        ? { outcome: "notKept", reason: "canceledWhileKeeping" }
        : { outcome: "notKept", reason: "deliveryInterrupted" };
    const evidence: RunEvidence = Object.freeze({
      origin: this.expected.origin,
      capture,
      interruption: stop.kind === "interrupted" ? stop.reason : null,
      plan: planEvidence(this.expected.origin, decoder?.completeHead ?? null, phases, this.notKept ?? []),
      metrics: null,
    });
    this.release();
    this.result = evidence;
    return evidence;
  }

  private release(): void {
    this.decoder?.dispose();
    this.decoder = null;
  }
}

/** One phase without operator-instance links, the same object when it has none. */
function withoutInstanceLinks(artifact: RunPlanArtifactV1): RunPlanArtifactV1 {
  if (artifact.projections.every((projection) => projection.nodes.every((node) => node.operatorInstanceId === undefined))) {
    return artifact;
  }
  const [projection, ...rest] = artifact.projections;
  const strip = (candidate: RunPlanProjectionV1): RunPlanProjectionV1 => freezeWire({
    ...candidate,
    nodes: candidate.nodes.map(({ operatorInstanceId: _instance, ...node }) => node),
  });
  return freezeWire({ ...artifact, projections: [strip(projection), ...rest.map(strip)] });
}

/**
 * The plan phases a Run delivered, with the head's facts when the head
 * arrived, and the phases its Worker could not keep.
 */
function planEvidence(
  origin: RunEvidence["origin"],
  head: RunEvidenceHead | null,
  phases: readonly RunPlanArtifactV1[],
  notKept: readonly PlanPhaseNotKept[],
): PlanEvidence {
  return Object.freeze({
    origin,
    producer: head?.plan.producer ?? null,
    limits: head?.plan.limits ?? null,
    warnings: head?.plan.warnings ?? Object.freeze([]),
    artifacts: Object.freeze([...phases]),
    notKept,
    expectedPhases: PLAN_PHASE_COUNT,
  });
}
