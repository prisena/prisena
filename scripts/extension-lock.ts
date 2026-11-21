type Package = {
  name: string;
  version: string;
  source?: string;
  dependencies?: string[];
  [key: string]: unknown;
};

function identity({ name, version, source }: Package): string {
  return JSON.stringify([name, version, source]);
}

function orderedFields(value: Record<string, unknown>): string {
  return JSON.stringify(Object.entries(value).sort(([left], [right]) => left.localeCompare(right)));
}

function parseLockfile(text: string) {
  const { package: packages, ...fields } = Bun.TOML.parse(text) as Record<string, unknown> & { package?: Package[] };
  if (!Array.isArray(packages)) throw new Error("Expected a package inventory.");
  const byId = new Map(packages.map((pkg) => [identity(pkg), pkg]));
  if (byId.size !== packages.length) throw new Error("Duplicate package identities.");
  const byName = new Map<string, Package[]>();
  for (const pkg of packages) {
    const named = byName.get(pkg.name) ?? [];
    named.push(pkg);
    byName.set(pkg.name, named);
  }
  const edges = new Map(packages.map((pkg) => [identity(pkg), (pkg.dependencies ?? []).map((edge) => {
    const match = /^([^ ]+)(?: ([^ ]+)(?: \((.+)\))?)?$/.exec(edge);
    if (!match) throw new Error(`Invalid dependency reference ${edge}.`);
    const [, name, version, source] = match;
    const targets = (byName.get(name!) ?? []).filter((target) =>
      (version === undefined || version === target.version)
      && (source === undefined || source === target.source));
    if (targets.length !== 1) throw new Error(`Unresolved dependency reference ${edge}.`);
    return identity(targets[0]!);
  }).sort()]));
  return { fields, byId, byName, edges };
}

/** Preserve the original locked graph and the generated Worker edge to the addition. */
export function verifyExtensionLockfile(previous: string, current: string, nativePackage: string): void {
  const before = parseLockfile(previous);
  const after = parseLockfile(current);
  if (orderedFields(before.fields) !== orderedFields(after.fields)) throw new Error("Lockfile metadata changed.");
  const added = (after.byName.get(nativePackage) ?? []).filter((pkg) => pkg.source === undefined);
  if (added.length !== 1 || before.byId.has(identity(added[0]!))) {
    throw new Error(`Expected a new local lockfile package for ${nativePackage}.`);
  }
  const root = identity(added[0]!);
  for (const [id, { dependencies: priorEdges, ...priorFields }] of before.byId) {
    const next = after.byId.get(id);
    if (!next) throw new Error(`Existing locked package disappeared: ${priorFields.name}.`);
    const { dependencies: nextEdges, ...nextFields } = next;
    const expected = [...before.edges.get(id)!];
    if (priorFields.name === "prisena-default-worker" && priorFields.source === undefined) {
      expected.push(root);
      expected.sort();
    }
    if (orderedFields(priorFields) !== orderedFields(nextFields)
      || JSON.stringify(expected) !== JSON.stringify(after.edges.get(id))) {
      throw new Error(`Existing locked package or dependencies changed: ${priorFields.name}.`);
    }
  }

  const reachable = new Set<string>();
  const pending = [root];
  while (pending.length !== 0) {
    const id = pending.pop()!;
    if (reachable.has(id)) continue;
    reachable.add(id);
    for (const dependency of after.edges.get(id)!) pending.push(dependency);
  }
  for (const [id, pkg] of after.byId) {
    if (!before.byId.has(id) && !reachable.has(id)) {
      throw new Error(`Unrelated locked package added: ${pkg.name}.`);
    }
  }
}
