/**
 * The WebView boundary's TypeScript types and validators (ADR-0155 decision 6).
 *
 *   bun run scripts/generate-types.ts write   # regenerate src/generated/wire/
 *   bun run scripts/generate-types.ts check   # render to memory and diff
 *
 * `bun run wire:write` first exports `schemas/*.schema.json` from the Rust
 * types (`cargo run -p prisena-schemas -- write`), then runs this script;
 * `bun run wire:check` checks both steps. Each schema file is one root type
 * crossing the boundary; its `x-prisena-direction` says which way. This
 * script renders:
 *
 * - `src/generated/wire/types.ts`: every root and definition as a deeply
 *   readonly TypeScript type (json-schema-to-typescript), each name once:
 *   a wire value is evidence the frontend reads, never edits;
 * - `src/generated/wire/validators.ts`: one standalone validator per output
 *   root (ajv 8 standalone code, strict, first error only). Nothing compiles
 *   a schema at runtime, and the code needs no runtime package;
 * - `src/generated/wire/constants.ts`: finite Rust-owned constants exported
 *   through schema metadata, including the Storage Browser reference pattern.
 *
 * The validators share one compiled definition set, so a type reached from
 * several roots is validated by one function. They prove the schema; the
 * bounds JSON Schema cannot state (UTF-8 byte lengths, cross-field and
 * cross-reference rules, request correlation) stay explicit at their call
 * sites. Generated files are never edited by hand.
 */
import Ajv, { type AnySchemaObject } from "ajv";
import standaloneCode from "ajv/dist/standalone";
import { compile, type JSONSchema } from "json-schema-to-typescript";
import { existsSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import ts from "typescript";

export const SCHEMA_DIRECTORY = "schemas";
export const OUTPUTS = {
  types: "src/generated/wire/types.ts",
  validators: "src/generated/wire/validators.ts",
  constants: "src/generated/wire/constants.ts",
} as const;

const DEFINITIONS = "#/definitions/";
const COMBINED_ID = "prisena-wire";
/** Annotation keywords a validator never reads. */
const ANNOTATIONS = new Set(["$schema", "title", "description", "default", "examples", "x-prisena-direction"]);
/** schemars' integer widths; every integer schema also states its range. */
const WIDTH_FORMATS = ["int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64", "uint128"];
/** schemars' floating-point formats. */
const FLOAT_FORMATS = ["float", "double"];

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonObject = { [key: string]: Json };

export type Direction = "output" | "input";

export interface WireRoot {
  readonly name: string;
  readonly direction: Direction;
  readonly file: string;
}

export interface GeneratedFile {
  readonly path: string;
  readonly content: string;
}

export class WireSchemaError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "WireSchemaError";
  }
}

function fail(message: string): never {
  throw new WireSchemaError(message);
}

function isObject(value: Json | undefined): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function canonical(value: Json): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (isObject(value)) {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonical(value[key]!)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

/** Every root and every definition, each name once. */
export interface WireSchemas {
  readonly roots: readonly WireRoot[];
  readonly definitions: ReadonlyMap<string, JsonObject>;
  readonly constants: ReadonlyMap<string, Json>;
}

/** Read `schemas/*.schema.json` and merge their definitions. */
export function loadSchemas(root: string): WireSchemas {
  const directory = join(root, SCHEMA_DIRECTORY);
  if (!existsSync(directory)) fail(`${SCHEMA_DIRECTORY}/ is missing; run \`bun run wire:write\``);
  const files = readdirSync(directory).filter((name) => name.endsWith(".schema.json")).sort();
  if (files.length === 0) fail(`${SCHEMA_DIRECTORY}/ holds no schema`);
  const roots: WireRoot[] = [];
  const definitions = new Map<string, JsonObject>();
  const constants = new Map<string, Json>();
  const origin = new Map<string, string>();
  const admit = (name: string, schema: JsonObject, file: string) => {
    const existing = definitions.get(name);
    if (existing === undefined) {
      definitions.set(name, schema);
      origin.set(name, file);
    } else if (canonical(existing) !== canonical(schema)) {
      fail(`${name} differs between ${origin.get(name)} and ${file}`);
    }
  };
  for (const file of files) {
    const document = JSON.parse(readFileSync(join(directory, file), "utf8")) as Json;
    if (!isObject(document)) fail(`${file} is not a schema object`);
    const name = document.title;
    const direction = document["x-prisena-direction"];
    const declaredConstants = document["x-prisena-constants"];
    if (declaredConstants !== undefined) {
      if (!isObject(declaredConstants)) fail(`${file} has malformed constants`);
      for (const [key, value] of Object.entries(declaredConstants)) {
        if (!/^[A-Z][A-Z0-9_]*$/.test(key) || (typeof value !== "number" && typeof value !== "string")) fail(`${file} has an invalid constant`);
        if (constants.has(key) && constants.get(key) !== value) fail(`${file} conflicts on ${key}`);
        constants.set(key, value);
      }
    }
    if (typeof name !== "string" || !/^[A-Z][A-Za-z0-9]*$/.test(name)) fail(`${file} names no root type`);
    if (direction !== "output" && direction !== "input") fail(`${file} states no direction`);
    const { definitions: own = {}, ...rootSchema } = document;
    if (!isObject(own)) fail(`${file} has malformed definitions`);
    for (const [definition, schema] of Object.entries(own)) {
      if (!isObject(schema)) fail(`${file} definition ${definition} is not a schema object`);
      admit(definition, schema, file);
    }
    const stripped: JsonObject = {};
    for (const [key, value] of Object.entries(rootSchema)) {
      if (key !== "$schema" && key !== "x-prisena-direction" && key !== "x-prisena-constants" && key !== "title") stripped[key] = value;
    }
    admit(name, stripped, file);
    if (roots.some((candidate) => candidate.name === name)) fail(`${name} is a root of two files`);
    roots.push({ name, direction, file });
  }
  roots.sort((left, right) => left.name.localeCompare(right.name));
  return { roots, definitions, constants };
}

const HEADER = "// @generated by scripts/generate-types.ts from schemas/*.schema.json; do not edit.\n"
  + "// The Rust types are the only definition: change them, then run `bun run wire:write`.\n";

export function renderConstants(schemas: WireSchemas): string {
  const values = [...schemas.constants].sort(([a], [b]) => a.localeCompare(b))
    .map(([key, value]) => `export const ${key}: ${typeof value === "number" ? "number" : "string"} = ${JSON.stringify(value)};\n`).join("");
  const reference = schemas.constants.has("REFERENCE_PATTERN")
    ? 'export const BROWSER_REFERENCE = new RegExp(`(?=^[\\\\s\\\\S]{1,${MAX_BROWSER_REFERENCE_BYTES}}$)${REFERENCE_PATTERN}`);\n' : "";
  return HEADER + values + reference;
}

/**
 * A reference as json-schema-to-typescript should print it: the definition's
 * own name. Dereferencing a `$ref` that carries a description (as schemars
 * writes for a documented field) would declare a second copy of the type.
 */
function namedReferences(value: Json): Json {
  if (Array.isArray(value)) return value.map(namedReferences);
  if (!isObject(value)) return value;
  const reference = (schema: Json | undefined): string | null => (
    isObject(schema) && typeof schema.$ref === "string" && schema.$ref.startsWith(DEFINITIONS)
      ? schema.$ref.slice(DEFINITIONS.length) : null
  );
  const out: JsonObject = {};
  for (const [key, child] of Object.entries(value)) out[key] = namedReferences(child);
  const direct = reference(value);
  const wrapped = Array.isArray(value.allOf) && value.allOf.length === 1 ? reference(value.allOf[0]) : null;
  const name = direct ?? wrapped;
  if (name === null) return out;
  if (!/^[A-Z][A-Za-z0-9]*$/.test(name)) fail(`${name} is not a TypeScript type name`);
  delete out.$ref;
  delete out.allOf;
  out.tsType = name;
  return out;
}

/** Every wire type, rendered once. */
export async function renderTypes(schemas: WireSchemas): Promise<string> {
  const definitions: JsonObject = {};
  for (const name of [...schemas.definitions.keys()].sort()) {
    if (!/^[A-Z][A-Za-z0-9]*$/.test(name)) fail(`${name} is not a TypeScript type name`);
    const { title: _title, ...schema } = schemas.definitions.get(name)!;
    definitions[name] = namedReferences(schema);
  }
  const combined: JsonObject = {
    title: "WireRoots",
    description: "Every root type that crosses the WebView boundary, by name.",
    type: "object",
    properties: Object.fromEntries(schemas.roots.map((root) => [root.name, { tsType: root.name }])),
    required: schemas.roots.map((root) => root.name),
    additionalProperties: false,
    definitions,
  };
  const output = await compile(combined as unknown as JSONSchema, "WireRoots", {
    bannerComment: "",
    additionalProperties: false,
    declareExternallyReferenced: true,
    unreachableDefinitions: true,
    unknownAny: true,
    strictIndexSignatures: false,
    maxItems: -1,
    format: false,
  });
  const body = output
    // The generator's provenance note names the combined schema, not a Rust type.
    .replace(/\n \*\n \* This interface was referenced by `WireRoots`'s JSON-Schema\n \* via the `definition` "[^"]+"\./g, "")
    .replace(/\/\*\*\n \* This interface was referenced by `WireRoots`'s JSON-Schema\n \* via the `definition` "[^"]+"\.\n \*\/\n/g, "")
    .trimStart();
  const printed = readonlyTypes(body);
  if (/\bany\b(?![-\w])/.test(printed.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, ""))) {
    fail("the generated types contain `any`");
  }
  return `${HEADER}\n${printed}`;
}

/** Every property, index signature and array of the generated types, readonly. */
function readonlyTypes(source: string): string {
  const file = ts.createSourceFile("types.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const factory = ts.factory;
  const transformer: ts.TransformerFactory<ts.SourceFile> = (context) => (root) => {
    const visit = (node: ts.Node): ts.Node => {
      const visited = ts.visitEachChild(node, visit, context);
      const readonly = () => [factory.createModifier(ts.SyntaxKind.ReadonlyKeyword)];
      if (ts.isPropertySignature(visited)) {
        return factory.updatePropertySignature(visited, readonly(), visited.name, visited.questionToken, visited.type);
      }
      if (ts.isIndexSignatureDeclaration(visited)) {
        return factory.updateIndexSignature(visited, readonly(), visited.parameters, visited.type);
      }
      if (ts.isArrayTypeNode(visited)) return factory.createTypeOperatorNode(ts.SyntaxKind.ReadonlyKeyword, visited);
      return visited;
    };
    return ts.visitNode(root, visit) as ts.SourceFile;
  };
  const result = ts.transform(file, [transformer]);
  try {
    return ts.createPrinter({ newLine: ts.NewLineKind.LineFeed }).printFile(result.transformed[0]!);
  } finally {
    result.dispose();
  }
}

/**
 * A schema as the validators read it: no annotations, tagged unions dispatched
 * by tag. `named` marks a `properties` or `definitions` map, whose keys are
 * names rather than keywords — a field may itself be called `properties`.
 */
function validatorSchema(value: Json, named = false): Json {
  if (Array.isArray(value)) return value.map((item) => validatorSchema(item));
  if (!isObject(value)) return value;
  if (named) {
    return Object.fromEntries(Object.entries(value).map(([name, child]) => [name, validatorSchema(child)]));
  }
  const out: JsonObject = {};
  for (const [name, child] of Object.entries(value)) {
    if (ANNOTATIONS.has(name)) continue;
    if (name === "format" && typeof child === "string") {
      // Widths are enforced by `minimum`/`maximum`; floats need no format.
      if (!WIDTH_FORMATS.includes(child) && !FLOAT_FORMATS.includes(child)) fail(`unsupported format ${child}`);
      continue;
    }
    out[name] = validatorSchema(child, name === "properties" || name === "definitions");
  }
  const oneOf = out.oneOf;
  // A documented Rust unit enum is a `oneOf` of one-value string enums; a
  // validator needs only the value set.
  if (Array.isArray(oneOf) && oneOf.length > 1 && oneOf.every((branch) => isObject(branch)
    && Object.keys(branch).length === 2 && branch.type === "string"
    && Array.isArray(branch.enum) && branch.enum.length === 1)) {
    delete out.oneOf;
    out.type = "string";
    out.enum = (oneOf as JsonObject[]).map((branch) => (branch.enum as Json[])[0]!);
    return out;
  }
  if (Array.isArray(oneOf) && oneOf.length > 1 && oneOf.every(isObject)) {
    const branches = oneOf as JsonObject[];
    const first = branches[0]!.properties;
    const tags = isObject(first) ? Object.keys(first).filter((property) => branches.every((branch) => {
      const properties = branch.properties;
      const required = branch.required;
      const tag = isObject(properties) ? properties[property] : undefined;
      return Array.isArray(required) && required.includes(property) && isObject(tag)
        && Array.isArray(tag.enum) && tag.enum.length === 1 && typeof tag.enum[0] === "string";
    })) : [];
    if (tags.length === 1 && out.type === undefined) {
      const tag = tags[0]!;
      out.type = "object";
      out.required = [tag];
      out.properties = { [tag]: { type: "string" } };
      out.discriminator = { propertyName: tag };
    }
  }
  return out;
}

const VALIDATOR_PREAMBLE = `/**
 * One output root's validator: the type guard of its schema. On refusal,
 * \`errors\` holds the first failure: where (ajv's \`instancePath\`), which
 * keyword refused it and that keyword's \`params\`.
 */
export interface WireValidator<T> {
  (data: unknown): data is T;
  errors?: readonly WireValidationIssue[] | null;
}

export interface WireValidationIssue {
  readonly instancePath: string;
  readonly keyword: string;
  readonly params: Readonly<Record<string, unknown>>;
}

function wireIssue(instancePath, keyword, params) {
  return { instancePath, keyword, params };
}
`;

/** One standalone validator per output root, over one shared definition set. */
export function renderValidators(schemas: WireSchemas): string {
  const outputs = schemas.roots.filter((root) => root.direction === "output");
  const definitions: JsonObject = {};
  for (const name of [...schemas.definitions.keys()].sort()) {
    definitions[name] = validatorSchema(schemas.definitions.get(name)!);
  }
  const ajv = new Ajv({
    strict: true,
    allErrors: false,
    allowUnionTypes: true,
    discriminator: true,
    // Closed wire enums contain only strings; emit comparisons even above AJV's
    // default loop threshold, avoiding its generic deep-equality runtime.
    loopEnum: 10000,
    inlineRefs: false,
    messages: false,
    // `maxLength` counts UTF-16 code units (`String.length`), as the
    // frontend's bounds always have: never more than Rust's `char` count, so
    // never looser than the Rust bound, and no runtime helper to inline.
    unicode: false,
    logger: {
      log: console.log,
      // ajv marks `unicode` deprecated; the choice above is deliberate.
      warn: (...args: unknown[]) => {
        if (!String(args[0]).startsWith("DEPRECATED: option unicode")) console.warn(...args);
      },
      error: console.error,
    },
    code: { source: true, esm: true, lines: true, optimize: true },
  });
  ajv.addSchema({ $id: COMBINED_ID, definitions } as AnySchemaObject);
  const exports = Object.fromEntries(outputs.map((root) => [
    `validate${root.name}`, `${COMBINED_ID}${DEFINITIONS}${root.name}`,
  ]));
  let code = standaloneCode(ajv, exports);
  // Every refusal reports where and which keyword; the schema path is left out
  // so each error site is one short call.
  code = code.replace(
    /\{instancePath(?::(.*?))?,schemaPath:"(?:[^"\\]|\\.)*",keyword:"(\w+)",params:(\{(?:[^{}"]|"(?:[^"\\]|\\.)*")*\})\}/g,
    (_match, instance: string | undefined, keyword: string, params: string) =>
      `wireIssue(${instance ?? "instancePath"},"${keyword}",${params})`,
  );
  if (code.includes("require(")) fail("a validator needs a runtime package; inline it in generate-types.ts");
  if (/\bnew Function\b|\beval\(/.test(code)) fail("a validator compiles code at runtime");
  code = code.replace(/^"use strict";\n/, "");
  // ajv writes `export const validateX = validateN;`; restate each with its type.
  code = code.replace(/^export const (validate\w+) = (validate\d+);$/gm,
    (_match, exported: string, local: string) => {
      const name = exported.slice("validate".length);
      return `export const ${exported} = ${local} as unknown as WireValidator<${name}>;`;
    });
  const names = outputs.map((root) => root.name).join(",\n  ");
  return `${HEADER}// Standalone ajv 8 code: strict schemas, the first error only, no runtime compilation.\n`
    + "// @ts-nocheck -- the generated functions are untyped; each export states its type.\n"
    + `import type {\n  ${names},\n} from "./types";\n\n${VALIDATOR_PREAMBLE}\n${code.trimEnd()}\n`;
}

/** Validate the schemas, then render every owned output in memory. */
export async function renderOutputs(root: string): Promise<GeneratedFile[]> {
  const schemas = loadSchemas(root);
  return [
    { path: OUTPUTS.types, content: await renderTypes(schemas) },
    { path: OUTPUTS.validators, content: renderValidators(schemas) },
    { path: OUTPUTS.constants, content: renderConstants(schemas) },
  ];
}

export function staleOutputs(root: string, files: readonly GeneratedFile[]): string[] {
  return files
    .filter((file) => {
      const path = join(root, file.path);
      return !existsSync(path) || readFileSync(path, "utf8") !== file.content;
    })
    .map((file) => file.path);
}

/** Replace each changed output through a sibling temporary file and a rename. */
export function writeOutputs(root: string, files: readonly GeneratedFile[]): string[] {
  const changed = staleOutputs(root, files);
  for (const file of files.filter((candidate) => changed.includes(candidate.path))) {
    const destination = join(root, file.path);
    const temporary = join(dirname(destination), `.${file.path.split("/").pop()}.${process.pid}.tmp`);
    try {
      writeFileSync(temporary, file.content);
      renameSync(temporary, destination);
    } catch (error) {
      rmSync(temporary, { force: true });
      throw error;
    }
  }
  return changed;
}

async function main(): Promise<void> {
  const mode = process.argv[2];
  if ((mode !== "write" && mode !== "check") || process.argv.length !== 3) {
    console.error("usage: bun run scripts/generate-types.ts <write|check>");
    process.exit(2);
  }
  const root = resolve(import.meta.dir, "..");
  try {
    const files = await renderOutputs(root);
    if (mode === "check") {
      const stale = staleOutputs(root, files);
      if (stale.length > 0) {
        console.error(`generate-types: generated outputs are stale; run \`bun run wire:write\`:\n  ${stale.join("\n  ")}`);
        process.exit(1);
      }
      console.log(`generate-types: ${files.length} generated outputs match ${SCHEMA_DIRECTORY}/`);
    } else {
      const changed = writeOutputs(root, files);
      console.log(changed.length === 0
        ? "generate-types: generated outputs are current"
        : `generate-types: wrote ${changed.join(", ")}`);
    }
  } catch (error) {
    if (error instanceof WireSchemaError) {
      console.error(`generate-types: ${error.message}`);
      process.exit(1);
    }
    throw error;
  }
}

if (import.meta.main) await main();
