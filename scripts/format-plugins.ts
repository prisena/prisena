/**
 * The one format-plugin generator (ADR-0155).
 *
 *   bun run scripts/format-plugins.ts write   # validate and rewrite the owned outputs
 *   bun run scripts/format-plugins.ts check   # validate, render to memory and diff
 *
 * `plugins/formats/<id>/plugin.json` (`prisena-format-plugin-source-v13`) is the
 * only declaration of a plugin. This script validates every declaration and
 * renders the frontend manifest facts and registration, the build-selection
 * constants, the Generator registration, Cargo registration, the Worker factory table and, into
 * each plugin's native crate (`plugins/formats/<id>/native`), the declaration
 * its adapter implements: the Rust trait of its declared Functions and the
 * wrapper that serves them.
 * The format catalog also inventories the versioned build selections.
 * The generator never evaluates plugin code or uses the active build selection.
 */
import { spawnSync } from "node:child_process";
import { Buffer } from "node:buffer";
import { existsSync, lstatSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, posix, relative, resolve } from "node:path";
import { developmentSelectionDocument, parseBuildSelection, type BuildSelectionDocument } from "./build-selection";

export const PLUGIN_SOURCE_SCHEMA = "prisena-format-plugin-source-v13";
export const PLUGIN_CAPABILITIES = ["open", "metadataPreview", "dataPreview", "query", "generate"] as const;
export type PluginCapability = (typeof PLUGIN_CAPABILITIES)[number];
export const TARGET_SHAPES = ["file", "directory"] as const;
export type TargetShape = (typeof TARGET_SHAPES)[number];
export const OPEN_PICKERS = ["file", "directory", "tableWithMetadata"] as const;
export type OpenPicker = (typeof OPEN_PICKERS)[number];
/** How a Function runs: the operation class the Worker declares for it. */
export const FUNCTION_CLASSES = [
  "open", "control", "retainedProjection", "liveRead", "engineExecution", "generation",
] as const;
export type FunctionClass = (typeof FUNCTION_CLASSES)[number];
export const QUERY_TABLE_LAYOUTS = ["dataWithMetadata", "schemaQualified"] as const;
export type QueryTableLayout = (typeof QUERY_TABLE_LAYOUTS)[number];
/** Native source authorities, in declaration order. */
export const SOURCE_KINDS = ["localFile", "localDirectory", "remoteRange", "capturedCopy"] as const;
export type SourceKind = (typeof SOURCE_KINDS)[number];

function isRemoteSource(source: SourceKind): boolean {
  return source === "remoteRange" || source === "capturedCopy";
}

export interface EntryPoint {
  readonly entry: string;
  readonly moduleExport: string;
}

export interface PluginRecognition {
  readonly directory: { readonly markers: readonly { readonly path: string; readonly kind: TargetShape }[] } | null;
  readonly extensions: readonly string[];
  /**
   * `extensionless`: the magic alone also recognizes a local file whose name
   * has no `.`, such as Hive's `000000_0`; it requires a start or end magic.
   */
  readonly magic: { readonly start: string | null; readonly end: string | null; readonly extensionless: boolean };
}

export interface PluginOpen {
  readonly label: string;
  readonly hint: string;
  readonly icon: string;
  readonly order: number;
  readonly picker: OpenPicker;
  readonly start: { readonly label: string; readonly help: string } | null;
  /**
   * What one unit of a local Open's metadata capture is, when the plugin's
   * capture counts something it can name, such as Parquet Row Groups: the
   * Open page's reading of that count and the icon of the level it counts.
   */
  readonly progress: { readonly label: string; readonly detail: string; readonly icon: string } | null;
}

/**
 * One Query setting a plugin adds to the engine's own: a switch the Settings
 * Query Engine domain presents as `queryEngine.<key>` and the shared executor
 * applies by assigning each of its DataFusion configuration keys the value.
 */
export interface PluginQuerySetting {
  readonly key: string;
  /** The setting's English name in the Worker's operation catalog. */
  readonly displayName: string;
  readonly default: boolean;
  readonly label: string;
  readonly description: string;
  /** A disclosure the Settings surface shows beside the control. */
  readonly note: string | null;
  readonly engineKeys: readonly string[];
}

/**
 * One structural level of the plugin's documents, such as a Parquet Row
 * Group: the Workbench draws the level in the palette slot its position takes
 * (the first level the first slot) wherever a document names one of its
 * icons or, on a table column, its id.
 */
export interface PluginLevel {
  readonly id: string;
  readonly icons: readonly string[];
}

export interface PluginFileReadLease {
  readonly mode: "sharedOfdWholeFile";
  readonly maximumSourceBytes: number;
  readonly absentSuffixes: readonly string[];
}

/** One validated `plugin.json`. Absent optional entries are `null`. */
export interface PluginManifest {
  readonly id: string;
  readonly formatId: string;
  readonly targetKind: string;
  readonly targetShape: TargetShape;
  readonly capabilities: readonly PluginCapability[];
  /** The declared Function ids, sorted. */
  readonly functions: readonly string[];
  /** Each declared Function's class. */
  readonly functionClasses: Readonly<Record<string, FunctionClass>>;
  readonly sources: readonly SourceKind[];
  readonly recognition: PluginRecognition;
  readonly open: PluginOpen;
  readonly frontend: EntryPoint | null;
  readonly generator: EntryPoint | null;
  /** The plugin's own message catalog, merged into the application's when selected. */
  readonly messages: EntryPoint | null;
  /** The Query settings it adds, in declaration order; empty when it adds none. */
  readonly querySettings: readonly PluginQuerySetting[];
  readonly queryTableLayout: QueryTableLayout;
  /** Its documents' structural levels in palette-slot order; empty when it names none. */
  readonly levels: readonly PluginLevel[];
  /**
   * The native crate is `plugins/formats/<id>/native` (`prisena-plugin-<id>`);
   * `adapter` names the struct at its root that implements the declaration.
   */
  readonly native: {
    readonly adapter: string;
    readonly privatePayloadRevision: number;
    readonly fileReadLease: PluginFileReadLease | null;
    readonly sessionStore: boolean;
  };
}

export interface GeneratedFile {
  readonly path: string;
  readonly content: string;
  /** Mixed-ownership files preserve concurrent edits to their source text. */
  readonly original?: string;
}

const PLUGIN_ROOT = "plugins/formats";
const WORKER_ROOT = "crates/prisena-default-worker";
/** A plugin's native crate, relative to its directory. */
const NATIVE_CRATE = "native";
const LEAF_CRATE = "leaf";
const DECLARATION_FILE = "declaration.generated.rs";
/**
 * A plugin's optional crate of payload types, relative to its directory: the
 * engine-free schema export compiles it, so it is not part of the native crate.
 */
const WIRE_CRATE = "wire";
/** A plugin's frontend module and Generator options, relative to its directory. */
const FRONTEND_DIRECTORY = "frontend";
const GENERATOR_DIRECTORY = "generator";
/** A plugin's own message catalogs, relative to its directory. */
const MESSAGES_DIRECTORY = "i18n";
/** What a plugin directory holds besides its `plugin.json`. */
const PLUGIN_PARTS = new Set([
  NATIVE_CRATE,
  LEAF_CRATE,
  WIRE_CRATE,
  FRONTEND_DIRECTORY,
  GENERATOR_DIRECTORY,
  MESSAGES_DIRECTORY,
  "README.md",
]);
const MESSAGE_CATALOG = "src/i18n/en.ts";
const ICON_BINDINGS = "src/generated/semanticMarks.ts";
const MAX_MANIFEST_BYTES = 1024 * 1024;
const MAX_EXTENSIONS = 16;
const MAX_MAGIC_BYTES = 64;
const MAX_FUNCTIONS = 128;

export const OUTPUTS = {
  allFormatsDevelopment: "build-configs/all-formats-development.json",
  catalog: "docs/FORMAT_CATALOG.md",
  manifests: "src/formats/frontend/manifests.generated.ts",
  plugins: "src/formats/frontend/plugins.generated.ts",
  buildSelection: "src/buildSelection.ts",
  generators: "src/formats/generator/bundled.generated.ts",
  messages: "src/i18n/plugins.generated.ts",
  workspaceCargo: "Cargo.toml",
  workerCargo: `${WORKER_ROOT}/Cargo.toml`,
  workerFactories: `${WORKER_ROOT}/src/plugin_factories.generated.rs`,
  workerHostTests: `${WORKER_ROOT}/src/host_tests.generated.rs`,
} as const;

/** The repository path of a plugin's native crate. */
export function nativeCrate(pluginId: string): string {
  return `${PLUGIN_ROOT}/${pluginId}/${NATIVE_CRATE}`;
}

/** The declaration the generator renders into a plugin's native crate. */
export function declarationOutput(pluginId: string): string {
  return `${nativeCrate(pluginId)}/src/${DECLARATION_FILE}`;
}

/** The Cargo package of a plugin's native crate. */
export function nativePackage(pluginId: string): string {
  return `prisena-plugin-${pluginId}`;
}

/** The Cargo package of a plugin's wire crate. */
export function wirePackage(pluginId: string): string {
  return `${nativePackage(pluginId)}-wire`;
}

export const PLUGIN_ID = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
const IDENTIFIER = /^[a-z][A-Za-z0-9]{0,63}$/;
/** A format id prefixes Function ids and `<function>.vN` operation keys, which are lowercase wire identifiers. */
const FORMAT_ID = /^[a-z][a-z0-9]{0,63}$/;
const FUNCTION_NAME = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
export const EXTENSION = /^\.[a-z0-9][a-z0-9_-]{0,22}$/;
const MESSAGE_KEY = /^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)+$/;
const TS_IDENTIFIER = /^[A-Za-z_$][A-Za-z0-9_$]{0,95}$/;
const RUST_TYPE = /^[A-Z][A-Za-z0-9]{0,95}$/;
const HEX = /^0x(?:[0-9a-f]{2})+$/;
const PRINTABLE_ASCII = /^[\x20-\x7e]+$/;
/** The engine's own Query settings, which the Host and Worker type; a plugin adds others. */
const ENGINE_QUERY_SETTINGS: ReadonlySet<string> = new Set(["memoryLimitMib", "diskSpill", "targetPartitions", "executorThreads", "batchSize"]);
const MAX_QUERY_SETTINGS = 16;
const MAX_ENGINE_KEYS = 8;
/** A DataFusion configuration key, as `SessionConfig` and `information_schema.df_settings` name it. */
const ENGINE_KEY = /^datafusion(?:\.[a-z][a-z0-9_]{0,63}){2,6}$/;
const DISPLAY_NAME = /^[\x20-\x7e]{1,64}$/;
/**
 * The Workbench's level palette slots, `--level-1` … `--level-4` with an
 * `is-level-<n>` rule on every surface that draws a level: a plugin declares
 * at most this many levels.
 */
export const LEVEL_SLOTS = 4;
const MAX_LEVEL_ICONS = 32;
const ICON_NAME = /^[a-z][A-Za-z0-9]{0,63}$/;

export class PluginManifestError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "PluginManifestError";
  }
}

function fail(message: string): never {
  throw new PluginManifestError(message);
}

type JsonRecord = Readonly<Record<string, unknown>>;

function objectRecord(value: unknown, label: string): JsonRecord {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${label} must be an object`);
  return value as JsonRecord;
}

function closedRecord(value: unknown, label: string, required: readonly string[], optional: readonly string[] = []): JsonRecord {
  const record = objectRecord(value, label);
  const allowed = new Set([...required, ...optional]);
  for (const key of Object.keys(record)) {
    if (!allowed.has(key)) fail(`${label} has unknown field ${key}`);
  }
  for (const key of required) {
    if (!Object.hasOwn(record, key)) fail(`${label} is missing ${key}`);
  }
  return record;
}

function text(value: unknown, label: string, pattern: RegExp): string {
  if (typeof value !== "string" || !pattern.test(value)) fail(`${label} is invalid`);
  return value;
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], label: string): T {
  if (typeof value !== "string" || !(allowed as readonly string[]).includes(value)) {
    fail(`${label} must be one of ${allowed.join(", ")}`);
  }
  return value as T;
}

function uniqueTexts(value: unknown, label: string, pattern: RegExp, maximum: number): string[] {
  if (!Array.isArray(value) || value.length > maximum) fail(`${label} must be an array of at most ${maximum}`);
  const values = value.map((item, index) => text(item, `${label}[${index}]`, pattern));
  if (new Set(values).size !== values.length) fail(`${label} repeats a value`);
  return values;
}

/**
 * An entry point the declaration names relative to its plugin directory,
 * inside `directory`; the manifest states it as a repository path.
 */
function entryPoint(
  value: unknown,
  label: string,
  pluginId: string,
  directory: string,
  extensions: readonly string[],
): EntryPoint {
  const record = closedRecord(value, label, ["entry", "moduleExport"]);
  const entry = safeRelativePath(record.entry, `${label}.entry`);
  if (!entry.startsWith(`${directory}/`) || !extensions.some((extension) => entry.endsWith(extension))) {
    fail(`${label}.entry must be a ${extensions.join("/")} file under the plugin's ${directory}/`);
  }
  return {
    entry: `${PLUGIN_ROOT}/${pluginId}/${entry}`,
    moduleExport: text(record.moduleExport, `${label}.moduleExport`, TS_IDENTIFIER),
  };
}

function safeRelativePath(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0 || value.length > 512
    || value.startsWith("/") || value.includes("\\")
    || value.split("/").some((part) => part === "" || part === "." || part === ".."
      || !/^[A-Za-z0-9._-]+$/.test(part))) {
    fail(`${label} must be a normalized repository-relative path`);
  }
  return value;
}

function magic(value: unknown, label: string): string | null {
  if (value === undefined) return null;
  if (typeof value !== "string") fail(`${label} must be a string`);
  const bytes = magicBytes(value, label);
  if (bytes.length === 0 || bytes.length > MAX_MAGIC_BYTES) fail(`${label} must be 1..${MAX_MAGIC_BYTES} bytes`);
  return value;
}

/** `0x`-prefixed lowercase hex or printable ASCII; the Host compares raw bytes. */
export function magicBytes(value: string, label = "magic"): Uint8Array {
  if (value.startsWith("0x")) {
    if (!HEX.test(value)) fail(`${label} hex must be 0x followed by lowercase byte pairs`);
    return Uint8Array.from(value.slice(2).match(/../g)!.map((pair) => Number.parseInt(pair, 16)));
  }
  if (!PRINTABLE_ASCII.test(value)) fail(`${label} must be printable ASCII or 0x-prefixed hex`);
  return new TextEncoder().encode(value);
}

export function magicHex(value: string): string {
  return [...magicBytes(value)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** The Query settings a declaration adds; a switch is the one kind it may add. */
function querySettings(value: unknown, id: string): PluginQuerySetting[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length === 0 || value.length > MAX_QUERY_SETTINGS) {
    fail(`${id} querySettings must be a non-empty array of at most ${MAX_QUERY_SETTINGS}`);
  }
  const settings = value.map((item, index): PluginQuerySetting => {
    const label = `${id} querySettings[${index}]`;
    const raw = closedRecord(item, label, ["key", "kind", "displayName", "default", "label", "description", "engineKeys"], ["note"]);
    const key = text(raw.key, `${label}.key`, IDENTIFIER);
    if (ENGINE_QUERY_SETTINGS.has(key)) fail(`${label}.key ${key} is the engine's own setting`);
    oneOf(raw.kind, ["boolean"], `${label}.kind`);
    if (typeof raw.default !== "boolean") fail(`${label}.default must be a boolean`);
    const engineKeys = uniqueTexts(raw.engineKeys, `${label}.engineKeys`, ENGINE_KEY, MAX_ENGINE_KEYS);
    if (engineKeys.length === 0) fail(`${label}.engineKeys must name at least one DataFusion key`);
    if (engineKeys.includes("datafusion.catalog.information_schema")) {
      fail(`${label}.engineKeys contains an option owned by the Query table layout`);
    }
    return {
      key,
      displayName: text(raw.displayName, `${label}.displayName`, DISPLAY_NAME),
      default: raw.default,
      label: text(raw.label, `${label}.label`, MESSAGE_KEY),
      description: text(raw.description, `${label}.description`, MESSAGE_KEY),
      note: raw.note === undefined ? null : text(raw.note, `${label}.note`, MESSAGE_KEY),
      engineKeys,
    };
  });
  if (new Set(settings.map((setting) => setting.key)).size !== settings.length) {
    fail(`${id} querySettings repeat a key`);
  }
  return settings;
}

/**
 * The structural levels a declaration names, in palette-slot order. A level's
 * icons are the plugin's own: none repeats, and none is the target's icon,
 * which the Workbench draws as the file.
 */
function levels(value: unknown, id: string, targetIcon: string): PluginLevel[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length === 0 || value.length > LEVEL_SLOTS) {
    fail(`${id} levels must be a non-empty array of at most ${LEVEL_SLOTS}, one per palette slot`);
  }
  const declared = value.map((item, index): PluginLevel => {
    const label = `${id} levels[${index}]`;
    const raw = closedRecord(item, label, ["id", "icons"]);
    const icons = uniqueTexts(raw.icons, `${label}.icons`, ICON_NAME, MAX_LEVEL_ICONS);
    if (icons.length === 0) fail(`${label}.icons must name at least one icon`);
    if (icons.includes(targetIcon)) fail(`${label}.icons names the target icon ${targetIcon}`);
    return { id: text(raw.id, `${label}.id`, IDENTIFIER), icons };
  });
  if (new Set(declared.map((level) => level.id)).size !== declared.length) fail(`${id} levels repeat an id`);
  const icons = declared.flatMap((level) => level.icons);
  if (new Set(icons).size !== icons.length) fail(`${id} levels name an icon twice`);
  return declared;
}

/** Decode a closed declaration without touching the filesystem. */
export function parseManifest(value: unknown, label = "plugin.json"): PluginManifest {
  const raw = closedRecord(value, label, [
    "schemaVersion", "id", "formatId", "targetKind", "targetShape", "capabilities", "functions",
    "sources", "recognition", "open", "native",
  ], ["frontend", "generator", "messages", "querySettings", "queryTableLayout", "levels"]);
  if (raw.schemaVersion !== PLUGIN_SOURCE_SCHEMA) fail(`${label} must declare ${PLUGIN_SOURCE_SCHEMA}`);
  const id = text(raw.id, `${label} id`, PLUGIN_ID);
  if (id.length > 64) fail(`${label} id exceeds 64 characters`);
  const formatId = text(raw.formatId, `${id} formatId`, IDENTIFIER);
  if (!FORMAT_ID.test(formatId)) {
    fail(`${id} formatId must be lowercase alphanumeric: it prefixes Function ids and operation keys, which are wire identifiers`);
  }
  const targetKind = text(raw.targetKind, `${id} targetKind`, IDENTIFIER);
  const targetShape = oneOf(raw.targetShape, TARGET_SHAPES, `${id} targetShape`);
  if (!Array.isArray(raw.capabilities)) fail(`${id} capabilities must be an array`);
  const capabilities = raw.capabilities.map((capability, index) => (
    oneOf(capability, PLUGIN_CAPABILITIES, `${id} capabilities[${index}]`)
  ));
  if (new Set(capabilities).size !== capabilities.length) fail(`${id} capabilities repeat a value`);
  if (typeof raw.functions !== "object" || raw.functions === null || Array.isArray(raw.functions)) {
    fail(`${id} functions must be an object of Function id to class`);
  }
  const declared = Object.entries(raw.functions as JsonRecord);
  if (declared.length > MAX_FUNCTIONS) fail(`${id} functions must declare at most ${MAX_FUNCTIONS}`);
  const functions = declared.map(([functionId]) => functionId);
  const functionClasses: Record<string, FunctionClass> = Object.fromEntries(declared.map(([functionId, functionClass]) => (
    [functionId, oneOf(functionClass, FUNCTION_CLASSES, `${id} function ${functionId}`)]
  )));
  if (!Array.isArray(raw.sources) || raw.sources.length === 0) fail(`${id} sources must name at least one source`);
  const sources = raw.sources.map((source, index) => oneOf(source, SOURCE_KINDS, `${id} sources[${index}]`));
  if (sources.some((source, index) => index > 0 && SOURCE_KINDS.indexOf(source) <= SOURCE_KINDS.indexOf(sources[index - 1]!))) {
    fail(`${id} sources must be distinct and in the order ${SOURCE_KINDS.join(", ")}`);
  }
  const remoteSource = sources.find(isRemoteSource);
  if (remoteSource && targetShape !== "file") {
    fail(`${id} ${remoteSource} requires a file target`);
  }
  const recognitionRaw = closedRecord(raw.recognition, `${id} recognition`, [], ["extensions", "magic", "directory"]);
  let recognition: PluginRecognition;
  if (recognitionRaw.directory !== undefined) {
    if (targetShape !== "directory" || recognitionRaw.extensions !== undefined || recognitionRaw.magic !== undefined) {
      fail(`${id} directory recognition requires a directory target and no file rules`);
    }
    const directory = closedRecord(recognitionRaw.directory, `${id} recognition.directory`, ["markers"]);
    if (!Array.isArray(directory.markers) || directory.markers.length < 1 || directory.markers.length > 4) {
      fail(`${id} recognition.directory.markers must contain 1–4 markers`);
    }
    const paths = new Set<string>();
    const markers = directory.markers.map((value, index) => {
      const marker = closedRecord(value, `${id} marker ${index}`, ["path", "kind"]);
      if (typeof marker.path !== "string") fail(`${id} marker path must be text`);
      const path = marker.path;
      const components = path.split("/");
      if (new TextEncoder().encode(path).length > 512 || components.length > 4
        || components.some((part) => part === "" || part === "." || part === ".." || new TextEncoder().encode(part).length > 128)
        || /[\\:\x00-\x1f\x7f-\x9f]/.test(path) || new TextDecoder().decode(new TextEncoder().encode(path)) !== path || paths.has(path)) {
        fail(`${id} marker path must be unique, normal relative text within 512 bytes, 4 components and 128 bytes per component`);
      }
      paths.add(path);
      return { path, kind: oneOf(marker.kind, TARGET_SHAPES, `${id} marker kind`) };
    });
    recognition = { extensions: [], magic: { start: null, end: null, extensionless: false }, directory: { markers } };
  } else {
    if (targetShape !== "file") fail(`${id} directory target needs directory recognition`);
    const extensions = uniqueTexts(recognitionRaw.extensions, `${id} recognition.extensions`, EXTENSION, MAX_EXTENSIONS);
    if (extensions.length === 0) fail(`${id} recognition.extensions must name at least one extension`);
    const magicRaw = recognitionRaw.magic === undefined
      ? {}
      : closedRecord(recognitionRaw.magic, `${id} recognition.magic`, [], ["start", "end", "extensionless"]);
    if (magicRaw.extensionless !== undefined && typeof magicRaw.extensionless !== "boolean") {
      fail(`${id} recognition.magic.extensionless must be a boolean`);
    }
    recognition = {
      directory: null,
      extensions,
      magic: {
        start: magic(magicRaw.start, `${id} recognition.magic.start`),
        end: magic(magicRaw.end, `${id} recognition.magic.end`),
        extensionless: magicRaw.extensionless === true,
      },
    };
    if (recognition.magic.extensionless && recognition.magic.start === null && recognition.magic.end === null) {
      fail(`${id} recognition.magic.extensionless needs a start or end magic`);
    }
  }
  const openRaw = closedRecord(raw.open, `${id} open`, ["label", "hint", "icon", "order", "picker"], ["start", "progress"]);
  if (!Number.isInteger(openRaw.order) || (openRaw.order as number) < 0 || (openRaw.order as number) > 65535) {
    fail(`${id} open.order must be an integer in 0..65535`);
  }
  const startRaw = openRaw.start === undefined ? null : closedRecord(openRaw.start, `${id} open.start`, ["label", "help"]);
  const progressRaw = openRaw.progress === undefined ? null
    : closedRecord(openRaw.progress, `${id} open.progress`, ["label", "detail", "icon"]);
  const open: PluginOpen = {
    label: text(openRaw.label, `${id} open.label`, MESSAGE_KEY),
    hint: text(openRaw.hint, `${id} open.hint`, MESSAGE_KEY),
    icon: text(openRaw.icon, `${id} open.icon`, /^[a-z][A-Za-z0-9]{0,63}$/),
    order: openRaw.order as number,
    picker: oneOf(openRaw.picker, OPEN_PICKERS, `${id} open.picker`),
    start: startRaw === null ? null : {
      label: text(startRaw.label, `${id} open.start.label`, MESSAGE_KEY),
      help: text(startRaw.help, `${id} open.start.help`, MESSAGE_KEY),
    },
    progress: progressRaw === null ? null : {
      label: text(progressRaw.label, `${id} open.progress.label`, MESSAGE_KEY),
      detail: text(progressRaw.detail, `${id} open.progress.detail`, MESSAGE_KEY),
      icon: text(progressRaw.icon, `${id} open.progress.icon`, /^[a-z][A-Za-z0-9]{0,63}$/),
    },
  };
  if ((targetShape === "file") !== (open.picker === "file")) fail(`${id} open.picker disagrees with targetShape`);
  if (targetShape === "directory" && sources.includes("localFile") && !sources.includes("localDirectory")) {
    fail(`${id} directory recognition needs localDirectory for local access`);
  }
  const nativeRaw = closedRecord(raw.native, `${id} native`, ["adapter"], ["fileReadLease", "privatePayloadRevision", "sessionStore"]);
  const sessionStore = nativeRaw.sessionStore === undefined ? false : nativeRaw.sessionStore;
  if (typeof sessionStore !== "boolean") fail(`${id} native.sessionStore must be a boolean`);
  const privatePayloadRevision = nativeRaw.privatePayloadRevision === undefined
    ? 1 : nativeRaw.privatePayloadRevision;
  if (typeof privatePayloadRevision !== "number" || !Number.isInteger(privatePayloadRevision)
    || privatePayloadRevision < 1 || privatePayloadRevision > 0xFFFFFFFF) {
    fail(`${id} native.privatePayloadRevision must be an integer in 1..4294967295`);
  }
  let fileReadLease: PluginFileReadLease | null = null;
  if (nativeRaw.fileReadLease !== undefined) {
    const lease = closedRecord(nativeRaw.fileReadLease, `${id} native.fileReadLease`, ["mode", "maximumSourceBytes", "absentSuffixes"]);
    if (lease.mode !== "sharedOfdWholeFile" || !Number.isSafeInteger(lease.maximumSourceBytes)
      || (lease.maximumSourceBytes as number) < 0 || !Array.isArray(lease.absentSuffixes)
      || lease.absentSuffixes.length > 4) fail(`${id} native.fileReadLease is invalid`);
    const suffixes = (lease.absentSuffixes as unknown[]).map((value) => {
      if (typeof value !== "string" || value.length === 0 || Buffer.byteLength(value, "utf8") > 32
        || Buffer.from(value, "utf8").toString("utf8") !== value
        || /[\u0000/\\]/u.test(value)) fail(`${id} native.fileReadLease suffix is invalid`);
      return value as string;
    });
    if (suffixes.some((value, index) => index > 0 && Buffer.compare(Buffer.from(suffixes[index - 1]!), Buffer.from(value)) >= 0)) {
      fail(`${id} native.fileReadLease suffixes must be unique and sorted by UTF-8 bytes`);
    }
    if (targetShape !== "file" || sources.length !== 1 || sources[0] !== "localFile") {
      fail(`${id} native.fileReadLease requires a standalone local-file plugin`);
    }
    fileReadLease = { mode: "sharedOfdWholeFile", maximumSourceBytes: lease.maximumSourceBytes as number, absentSuffixes: suffixes };
  }
  const manifest: PluginManifest = {
    id,
    formatId,
    targetKind,
    targetShape,
    capabilities,
    functions,
    functionClasses,
    sources,
    recognition,
    open,
    frontend: raw.frontend === undefined ? null
      : entryPoint(raw.frontend, `${id} frontend`, id, FRONTEND_DIRECTORY, [".ts", ".tsx"]),
    generator: raw.generator === undefined ? null
      : entryPoint(raw.generator, `${id} generator`, id, GENERATOR_DIRECTORY, [".ts"]),
    messages: raw.messages === undefined ? null
      : entryPoint(raw.messages, `${id} messages`, id, MESSAGES_DIRECTORY, [".ts"]),
    querySettings: querySettings(raw.querySettings, id),
    queryTableLayout: raw.queryTableLayout === undefined ? "dataWithMetadata"
      : oneOf(raw.queryTableLayout, QUERY_TABLE_LAYOUTS, `${id} queryTableLayout`),
    levels: levels(raw.levels, id, open.icon),
    native: { adapter: text(nativeRaw.adapter, `${id} native.adapter`, RUST_TYPE), privatePayloadRevision, fileReadLease, sessionStore },
  };
  validateCapabilityRules(manifest);
  return manifest;
}

/** The class each capability's own Function runs as. */
const FIXED_CLASSES: ReadonlyMap<string, FunctionClass> = new Map([
  ["open", "open"],
  ["recognize", "control"],
  ["preview", "liveRead"],
  ["query", "engineExecution"],
  ["generate", "generation"],
]);
/** A metadata Function projects the retained Session or reads the source. */
const METADATA_CLASSES: readonly FunctionClass[] = ["retainedProjection", "liveRead"];
/** Names a Function's Rust method may not take: keywords and the Session methods every plugin implements. */
const RESERVED_METHODS = new Set([
  "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn",
  "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro",
  "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct",
  "super", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while",
  "yield", "release_session", "release_owner", "revoke_connection_revision", "table_provider",
]);

/** The Rust method of a Function name: `page-introspect` is `page_introspect`. */
export function functionMethod(name: string): string {
  return name.replaceAll("-", "_");
}

/**
 * Functions are `<formatId>.<name>`. Open requires `open` and `recognize`;
 * Query, Generate and Data Preview require `query`, `generate` and `preview`,
 * and those names require their capability and run as their fixed class.
 * Every other Function is a metadata read, a retained projection or a live
 * read, and requires Metadata Preview.
 */
function validateCapabilityRules(manifest: PluginManifest): void {
  const { id, formatId, capabilities, functions, functionClasses } = manifest;
  const sorted = [...functions].sort();
  if (sorted.some((value, index) => value !== functions[index])) fail(`${id} functions must be sorted`);
  const names = new Set<string>();
  for (const functionId of functions) {
    const prefix = `${formatId}.`;
    const name = functionId.slice(prefix.length);
    if (!functionId.startsWith(prefix) || !FUNCTION_NAME.test(name) || functionId.length > 96) {
      fail(`${id} function ${functionId} must be ${prefix}<kebab-name>`);
    }
    if (RESERVED_METHODS.has(functionMethod(name))) fail(`${id} function ${functionId} cannot name a Rust method`);
    const fixed = FIXED_CLASSES.get(name);
    const functionClass = functionClasses[functionId]!;
    if (fixed === undefined ? !METADATA_CLASSES.includes(functionClass) : functionClass !== fixed) {
      fail(`${id} function ${functionId} must be ${fixed ?? METADATA_CLASSES.join(" or ")}`);
    }
    names.add(name);
  }
  if (!capabilities.includes("open")) fail(`${id} capabilities must include open`);
  const required: Record<PluginCapability, readonly string[]> = {
    open: ["open", "recognize"],
    metadataPreview: [],
    dataPreview: ["preview"],
    query: ["query"],
    generate: ["generate"],
  };
  const owner = new Map<string, PluginCapability>();
  for (const capability of PLUGIN_CAPABILITIES) {
    for (const name of required[capability]) owner.set(name, capability);
  }
  for (const capability of capabilities) {
    for (const name of required[capability]) {
      if (!names.has(name)) fail(`${id} capability ${capability} requires ${formatId}.${name}`);
    }
  }
  const metadata = [...names].filter((name) => !owner.has(name));
  for (const name of names) {
    const capability = owner.get(name) ?? "metadataPreview";
    if (!capabilities.includes(capability)) fail(`${id} function ${formatId}.${name} requires capability ${capability}`);
  }
  if (capabilities.includes("metadataPreview") && metadata.length === 0) {
    fail(`${id} capability metadataPreview declares no metadata Function`);
  }
  if (manifest.querySettings.length > 0 && !capabilities.includes("query")) {
    fail(`${id} querySettings require capability query`);
  }
  if (manifest.queryTableLayout !== "dataWithMetadata" && !capabilities.includes("query")) {
    fail(`${id} queryTableLayout requires capability query`);
  }
  if ((manifest.generator !== null) !== capabilities.includes("generate")) {
    fail(`${id} declares generate exactly when it names generator options`);
  }
}

/** Read every declaration under `plugins/formats` in identity order. */
export function loadManifests(root: string): PluginManifest[] {
  const directory = join(root, PLUGIN_ROOT);
  const stat = lstatSync(directory);
  if (!stat.isDirectory() || stat.isSymbolicLink()) fail(`${PLUGIN_ROOT} must be a real directory`);
  const manifests: PluginManifest[] = [];
  for (const name of readdirSync(directory).sort()) {
    if (name.startsWith(".")) continue;
    const pluginDirectory = join(directory, name);
    const entry = lstatSync(pluginDirectory);
    if (!entry.isDirectory() || entry.isSymbolicLink()) fail(`${PLUGIN_ROOT}/${name} must be a real directory`);
    const path = join(pluginDirectory, "plugin.json");
    const file = existsSync(path) ? lstatSync(path) : null;
    if (file === null || !file.isFile() || file.isSymbolicLink() || file.size > MAX_MANIFEST_BYTES) {
      fail(`${PLUGIN_ROOT}/${name}/plugin.json must be a regular file of at most 1 MiB`);
    }
    // A plugin directory holds its declaration and its permitted source parts.
    const others = readdirSync(pluginDirectory)
      .filter((child) => child !== "plugin.json" && !PLUGIN_PARTS.has(child) && !child.startsWith("."));
    if (others.length > 0) fail(`${PLUGIN_ROOT}/${name} contains undeclared files: ${others.join(", ")}`);
    let value: unknown;
    try {
      value = JSON.parse(readFileSync(path, "utf8"));
    } catch (error) {
      fail(`${PLUGIN_ROOT}/${name}/plugin.json is not JSON: ${(error as Error).message}`);
    }
    const manifest = parseManifest(value, `${PLUGIN_ROOT}/${name}/plugin.json`);
    if (manifest.id !== name) fail(`${PLUGIN_ROOT}/${name}/plugin.json declares id ${manifest.id}`);
    manifests.push(manifest);
  }
  if (manifests.length === 0) fail(`${PLUGIN_ROOT} declares no plugin`);
  return manifests;
}

function repositoryFile(root: string, path: string, label: string): string {
  let current = root;
  for (const part of path.split("/")) {
    current = join(current, part);
    if (!existsSync(current)) fail(`${label} ${path} does not exist`);
    if (lstatSync(current).isSymbolicLink()) fail(`${label} ${path} crosses a symlink`);
  }
  if (!lstatSync(current).isFile()) fail(`${label} ${path} is not a regular file`);
  return readFileSync(current, "utf8");
}

interface PluginCargoFacts {
  readonly id: string;
  readonly generate: boolean;
  readonly remoteSources: boolean;
  readonly testSupport: boolean;
  readonly leaf: boolean;
}

function cargoToml(source: string, label: string): JsonRecord {
  let decoded: unknown;
  try {
    decoded = Bun.TOML.parse(source);
  } catch (error) {
    fail(`${label} is not TOML: ${(error as Error).message}`);
  }
  return objectRecord(decoded, label);
}

function hasCargoFeature(features: JsonRecord, feature: string, cargoPath: string): boolean {
  if (!Object.hasOwn(features, feature)) return false;
  const value = features[feature];
  if (!Array.isArray(value) || value.some((member) => typeof member !== "string")) {
    fail(`${cargoPath} feature ${feature} must be an array of strings`);
  }
  return true;
}

function pluginCargoFacts(root: string, manifest: PluginManifest): PluginCargoFacts {
  const crate = nativeCrate(manifest.id);
  const cargoPath = `${crate}/Cargo.toml`;
  const cargo = cargoToml(repositoryFile(root, cargoPath, `${manifest.id} native crate`), cargoPath);
  if (objectRecord(cargo.package, `${cargoPath} package`).name !== nativePackage(manifest.id)) {
    fail(`${manifest.id} native crate ${crate} must be the package ${nativePackage(manifest.id)}`);
  }
  const features = cargo.features === undefined ? {} : objectRecord(cargo.features, `${cargoPath} features`);
  const generate = manifest.capabilities.includes("generate");
  if (!hasCargoFeature(features, "generate", cargoPath) && generate) fail(`${cargoPath} must define the generate feature declared by ${manifest.id}`);
  const remoteSource = manifest.sources.find(isRemoteSource);
  if (!hasCargoFeature(features, "remote-sources", cargoPath) && remoteSource) {
    fail(`${cargoPath} must define remote-sources when ${manifest.id} declares ${remoteSource}`);
  }
  const testSupport = hasCargoFeature(features, "test-support", cargoPath);

  const leafPath = `${PLUGIN_ROOT}/${manifest.id}/${LEAF_CRATE}`;
  const leaf = readdirSync(join(root, PLUGIN_ROOT, manifest.id)).includes(LEAF_CRATE);
  if (leaf) {
    const leafCargoPath = `${leafPath}/Cargo.toml`;
    const leafCargo = cargoToml(repositoryFile(root, leafCargoPath, `${manifest.id} leaf crate`), leafCargoPath);
    const name = objectRecord(leafCargo.package, `${leafCargoPath} package`).name;
    if (typeof name !== "string" || name.length === 0) fail(`${leafCargoPath} must name its package`);
  }
  return { id: manifest.id, generate, remoteSources: remoteSource !== undefined, testSupport, leaf };
}

/** Validate declaration sources and return their native Cargo facts in plugin order. */
export function validateManifests(root: string, manifests: readonly PluginManifest[]): PluginCargoFacts[] {
  const orders = new Map<number, string>();
  const formats = new Map<string, PluginManifest>();
  const targets = new Map<string, string>();
  const generators = new Map<string, string>();
  // A Query setting is application-wide, so plugins that share a key share its declaration.
  const settings = new Map<string, { owner: string; declaration: string }>();
  // The Workbench resolves a level's icons and ids across the selected
  // plugins, so each names one palette slot wherever it is declared, and no
  // target's icon, which is drawn as the file, names a level.
  const levelSlots = new Map<string, { owner: string; slot: number }>();
  const targetIcons = new Map<string, string>();
  const cargoFacts: PluginCargoFacts[] = [];
  const messages = repositoryFile(root, MESSAGE_CATALOG, "message catalog");
  const icons = repositoryFile(root, ICON_BINDINGS, "icon bindings");
  const iconBindings = icons.slice(icons.indexOf("WORKBENCH_ICON_BINDINGS"));
  for (const manifest of manifests) {
    const priorOrder = orders.get(manifest.open.order);
    if (priorOrder !== undefined) fail(`${manifest.id} repeats open.order ${manifest.open.order} of ${priorOrder}`);
    orders.set(manifest.open.order, manifest.id);
    const peer = formats.get(manifest.formatId);
    if (peer && (peer.targetKind !== manifest.targetKind || peer.targetShape !== manifest.targetShape)) {
      fail(`${manifest.id} disagrees with ${peer.id} on the ${manifest.formatId} target`);
    }
    formats.set(manifest.formatId, manifest);
    const targetOwner = targets.get(manifest.targetKind);
    if (targetOwner !== undefined && targetOwner !== manifest.formatId) {
      fail(`${manifest.id} reuses target kind ${manifest.targetKind} of format ${targetOwner}`);
    }
    targets.set(manifest.targetKind, manifest.formatId);
    if (manifest.generator !== null) {
      const identity = `${manifest.generator.entry}#${manifest.generator.moduleExport}`;
      const prior = generators.get(manifest.formatId);
      if (prior !== undefined && prior !== identity) {
        fail(`${manifest.id} declares another ${manifest.formatId} Generator than its format peers`);
      }
      generators.set(manifest.formatId, identity);
    }
    for (const icon of [manifest.open.icon, manifest.open.progress?.icon]) {
      if (icon !== undefined && !iconBindings.includes(`"${icon}":`)) fail(`${manifest.id} names unknown icon ${icon}`);
    }
    targetIcons.set(manifest.open.icon, manifest.id);
    manifest.levels.forEach((level, index) => {
      for (const name of [`level ${level.id}`, ...level.icons.map((icon) => `icon ${icon}`)]) {
        const prior = levelSlots.get(name);
        if (prior !== undefined && prior.slot !== index + 1) {
          fail(`${manifest.id} draws ${name} in slot ${index + 1}, but ${prior.owner} in slot ${prior.slot}`);
        }
        levelSlots.set(name, { owner: manifest.id, slot: index + 1 });
      }
      for (const icon of level.icons) {
        if (!iconBindings.includes(`"${icon}":`)) fail(`${manifest.id} level ${level.id} names unknown icon ${icon}`);
      }
    });
    for (const setting of manifest.querySettings) {
      const declaration = JSON.stringify(setting);
      const prior = settings.get(setting.key);
      if (prior !== undefined && prior.declaration !== declaration) {
        fail(`${manifest.id} declares query setting ${setting.key} unlike ${prior.owner}`);
      }
      settings.set(setting.key, { owner: manifest.id, declaration });
    }
    // A key the declaration names is the application's or the plugin's own.
    const own = manifest.messages === null ? "" : repositoryFile(root, manifest.messages.entry, `${manifest.id} messages`);
    for (const key of [manifest.open.label, manifest.open.hint, manifest.open.start?.label, manifest.open.start?.help,
      manifest.open.progress?.label, manifest.open.progress?.detail,
      ...manifest.querySettings.flatMap((setting) => [setting.label, setting.description, setting.note ?? undefined])]) {
      if (key !== undefined && !messages.includes(`"${key}":`) && !own.includes(`"${key}":`)) {
        fail(`${manifest.id} names unknown message ${key}`);
      }
    }
    for (const [label, point] of [
      ["frontend", manifest.frontend],
      ["generator", manifest.generator],
      ["messages", manifest.messages],
    ] as const) {
      if (point === null) continue;
      const source = repositoryFile(root, point.entry, `${manifest.id} ${label}`);
      if (!new RegExp(`\\bexport const ${point.moduleExport.replace(/\$/g, "\\$")}\\b`).test(source)) {
        fail(`${manifest.id} ${label} ${point.entry} does not export ${point.moduleExport}`);
      }
    }
    const crate = nativeCrate(manifest.id);
    cargoFacts.push(pluginCargoFacts(root, manifest));
    const library = repositoryFile(root, `${crate}/src/lib.rs`, `${manifest.id} native crate`);
    if (!new RegExp(`\\bstruct ${manifest.native.adapter}\\b`).test(library)) {
      fail(`${manifest.id} native crate ${crate}/src/lib.rs defines no struct ${manifest.native.adapter}`);
    }
    if (!library.includes(`#[path = "${DECLARATION_FILE}"]`)) {
      fail(`${manifest.id} native crate ${crate}/src/lib.rs must include its generated ${DECLARATION_FILE}`);
    }
    const wire = `${PLUGIN_ROOT}/${manifest.id}/${WIRE_CRATE}`;
    if (existsSync(join(root, wire))) {
      const wireCargo = repositoryFile(root, `${wire}/Cargo.toml`, `${manifest.id} wire crate`);
      if (!new RegExp(`^name = "${wirePackage(manifest.id)}"$`, "m").test(wireCargo)) {
        fail(`${manifest.id} wire crate ${wire} must be the package ${wirePackage(manifest.id)}`);
      }
    }
  }
  for (const [name, { owner }] of levelSlots) {
    const icon = name.startsWith("icon ") ? name.slice("icon ".length) : null;
    const target = icon === null ? undefined : targetIcons.get(icon);
    if (target !== undefined) fail(`${owner} draws ${name} as a level, but it is ${target}'s target icon`);
  }
  return cargoFacts.sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}

export function providerId(pluginId: string): string {
  return `prisena.plugin.${pluginId}.v1`;
}

function constantSuffix(id: string): string {
  return id.toUpperCase().replaceAll("-", "_");
}

function manifestConstant(manifest: PluginManifest): string {
  return `PLUGIN_MANIFEST_${constantSuffix(manifest.id)}`;
}

function selectedConstant(manifest: PluginManifest): string {
  return `PLUGIN_SELECTED_${constantSuffix(manifest.id)}`;
}

function importPath(from: string, entry: string): string {
  const path = relative(dirname(from), entry).replace(/\.tsx?$/, "");
  return path.startsWith(".") ? path : `./${path}`;
}

function byOpenOrder(manifests: readonly PluginManifest[]): PluginManifest[] {
  return [...manifests].sort((left, right) => left.open.order - right.open.order);
}

/** Without Vite defines (Bun tests), each format's first plugin by `open.order` is selected. */
function defaultSelected(manifests: readonly PluginManifest[]): Set<string> {
  const selected = new Set<string>();
  const formats = new Set<string>();
  for (const manifest of byOpenOrder(manifests)) {
    if (formats.has(manifest.formatId)) continue;
    formats.add(manifest.formatId);
    selected.add(manifest.id);
  }
  return selected;
}

const HEADER = "// @generated by scripts/format-plugins.ts from plugins/formats/*/plugin.json; do not edit.\n"
  + "// Run `bun run format-plugins:write` after changing a declaration.\n";

function renderManifests(manifests: readonly PluginManifest[]): string {
  const ordered = byOpenOrder(manifests);
  let output = `${HEADER}\n`;
  for (const manifest of ordered) {
    const facts = {
      id: manifest.id,
      providerId: providerId(manifest.id),
      formatId: manifest.formatId,
      targetKind: manifest.targetKind,
      targetShape: manifest.targetShape,
      capabilities: manifest.capabilities,
      functions: manifest.functions,
      sources: manifest.sources,
      fileExtensions: manifest.recognition.extensions,
      open: manifest.open,
      frontend: manifest.frontend,
      generator: manifest.generator,
      querySettings: manifest.querySettings,
      levels: manifest.levels,
    };
    output += `export const ${manifestConstant(manifest)} = Object.freeze(${JSON.stringify(facts, null, 2)} as const);\n\n`;
  }
  output += "/**\n * Every declared plugin in `open.order`, for build tooling and types. The\n"
    + " * application reads the selected subset from `src/buildSelection.ts`.\n */\n";
  output += `export const PLUGIN_MANIFESTS = Object.freeze([\n${ordered.map((manifest) => `  ${manifestConstant(manifest)},\n`).join("")}] as const);\n\n`;
  output += "export type PluginManifest = (typeof PLUGIN_MANIFESTS)[number];\n";
  output += "export type PluginId = PluginManifest[\"id\"];\n";
  output += "export type FormatId = PluginManifest[\"formatId\"];\n";
  output += "export type TargetKind = PluginManifest[\"targetKind\"];\n";
  output += "export type TargetShape = PluginManifest[\"targetShape\"];\n";
  output += "export type FormatFunctionId = PluginManifest[\"functions\"][number];\n";
  return output;
}

function renderBuildSelection(manifests: readonly PluginManifest[]): string {
  const ordered = byOpenOrder(manifests);
  const defaults = defaultSelected(manifests);
  let output = `${HEADER}// Vite defines the selected build (vite.config.ts). Without those defines (Bun\n`
    + "// tests) each format's first plugin by open.order is selected with Query and Generate.\n\n";
  output += `import {\n${ordered.map((manifest) => `  ${manifestConstant(manifest)},\n`).join("")}`
    + "  type FormatId,\n  type PluginId,\n  type PluginManifest,\n  type TargetKind,\n"
    + "} from \"./formats/frontend/manifests.generated\";\n\n";
  for (const manifest of ordered) {
    output += `declare const __PRISENA_PLUGIN_SELECTED_${constantSuffix(manifest.id)}__: boolean;\n`;
  }
  output += "declare const __PRISENA_QUERY__: boolean;\ndeclare const __PRISENA_GENERATE__: boolean;\ndeclare const __PRISENA_REMOTE_SOURCES__: boolean;\n\n";
  for (const manifest of ordered) {
    const define = `__PRISENA_PLUGIN_SELECTED_${constantSuffix(manifest.id)}__`;
    output += `export const ${selectedConstant(manifest)}: boolean = typeof ${define} === "undefined" ? ${defaults.has(manifest.id)} : ${define};\n`;
  }
  output += "export const BUILD_QUERY: boolean = typeof __PRISENA_QUERY__ === \"undefined\" ? true : __PRISENA_QUERY__;\n";
  output += "export const BUILD_GENERATE: boolean = typeof __PRISENA_GENERATE__ === \"undefined\" ? true : __PRISENA_GENERATE__;\n\n";
  output += "export const BUILD_LOOPBACK_PICK_COMMAND: \"pick_loopback_open_source\" | null = "
    + "typeof __PRISENA_REMOTE_SOURCES__ !== \"undefined\" && __PRISENA_REMOTE_SOURCES__ ? \"pick_loopback_open_source\" : null;\n";
  output += "export const BUILD_REMOTE_SOURCES: boolean = BUILD_LOOPBACK_PICK_COMMAND !== null;\n\n";
  const writers = ordered.filter((manifest) => manifest.generator !== null);
  output += "/** A selected plugin contributes Generator options. */\n";
  output += `export const BUILD_GENERATOR: boolean = BUILD_GENERATE && (${writers.length === 0 ? "false"
    : writers.map(selectedConstant).join(" || ")});\n\n`;
  output += "/** The build-selected plugin declarations in `open.order`. */\n";
  output += `export const SELECTED_PLUGIN_MANIFESTS: readonly PluginManifest[] = Object.freeze([\n${ordered
    .map((manifest) => `  ...(${selectedConstant(manifest)} ? [${manifestConstant(manifest)}] : []),\n`).join("")}]);\n\n`;
  output += "export const BUILT_PLUGIN_IDS: readonly PluginId[] = Object.freeze(\n"
    + "  SELECTED_PLUGIN_MANIFESTS.map((manifest) => manifest.id),\n);\n";
  output += "export const BUILT_FORMAT_IDS: readonly FormatId[] = Object.freeze([\n"
    + "  ...new Set(SELECTED_PLUGIN_MANIFESTS.map((manifest) => manifest.formatId)),\n]);\n";
  output += "export const BUILT_TARGET_KINDS: readonly TargetKind[] = Object.freeze([\n"
    + "  ...new Set(SELECTED_PLUGIN_MANIFESTS.map((manifest) => manifest.targetKind)),\n]);\n\n";
  output += "export function isBuiltFormatId(value: string): value is FormatId {\n"
    + "  return (BUILT_FORMAT_IDS as readonly string[]).includes(value);\n}\n\n";
  output += "export function isBuiltTargetKind(value: string): value is TargetKind {\n"
    + "  return (BUILT_TARGET_KINDS as readonly string[]).includes(value);\n}\n";
  return output;
}

function renderPlugins(manifests: readonly PluginManifest[]): string {
  const registered = byOpenOrder(manifests);
  let output = HEADER;
  if (registered.length > 0) {
    output += `import {\n  BUILD_GENERATE,\n  BUILD_QUERY,\n${registered.map((manifest) => `  ${selectedConstant(manifest)},\n`).join("")}`
      + "} from \"../../buildSelection\";\n";
    output += `import {\n${registered.map((manifest) => `  ${manifestConstant(manifest)},\n`).join("")}`
      + "} from \"./manifests.generated\";\n";
    output += "import { pluginDeclaration, type CompiledPlugin } from \"./pluginCapabilities\";\n";
    // Every plugin is presented through its Inspection Document (ADR-0155
    // decision 5); a frontend module adds only block renderers and SQL defaults.
    output += "import { defineDocumentPlugin } from \"./documentPlugin\";\n";
  } else {
    output += "import type { CompiledPlugin } from \"./pluginCapabilities\";\n";
  }
  registered.forEach((manifest, index) => {
    if (manifest.frontend !== null) {
      output += `import { ${manifest.frontend.moduleExport} as frontend${index} } from "${importPath(OUTPUTS.plugins, manifest.frontend.entry)}";\n`;
    }
    if (manifest.generator !== null) {
      output += `import { ${manifest.generator.moduleExport} as generator${index} } from "${importPath(OUTPUTS.plugins, manifest.generator.entry)}";\n`;
    }
  });
  output += "\n/**\n * The build-selected plugins in `open.order`, each presented through its\n"
    + " * Inspection Document, with its frontend module and Generator options when\n * it names them.\n */\n";
  output += "export const BUNDLED_PLUGINS: readonly CompiledPlugin[] = Object.freeze([\n";
  registered.forEach((manifest, index) => {
    const declaration = `pluginDeclaration(${manifestConstant(manifest)}, BUILD_QUERY, BUILD_GENERATE)`;
    const frontend = manifest.frontend === null ? "undefined" : `frontend${index}`;
    const generator = manifest.generator === null ? null : `BUILD_GENERATE ? generator${index} : undefined`;
    const args = [declaration, ...(generator === null ? (manifest.frontend === null ? [] : [frontend]) : [frontend, generator])];
    output += `  ...(${selectedConstant(manifest)} ? [defineDocumentPlugin(\n${args.map((arg) => `    ${arg},\n`).join("")}  )] : []),\n`;
  });
  output += "]);\n";
  return output;
}

function renderGenerators(manifests: readonly PluginManifest[]): string {
  const ordered = byOpenOrder(manifests).filter((manifest) => manifest.generator !== null);
  const byFormat = new Map<string, { generator: EntryPoint; plugins: PluginManifest[] }>();
  for (const manifest of ordered) {
    const existing = byFormat.get(manifest.formatId);
    if (existing) existing.plugins.push(manifest);
    else byFormat.set(manifest.formatId, { generator: manifest.generator!, plugins: [manifest] });
  }
  let output = HEADER;
  const entries = [...byFormat.values()];
  if (entries.length > 0) {
    output += `import {\n  BUILD_GENERATE,\n${ordered.map((manifest) => `  ${selectedConstant(manifest)},\n`).join("")}`
      + "} from \"../../buildSelection\";\n";
  }
  output += "import type { AnyFormatGeneratorContribution } from \"./types\";\n";
  entries.forEach(({ generator }, index) => {
    output += `import { ${generator.moduleExport} as generator${index} } from "${importPath(OUTPUTS.generators, generator.entry)}";\n`;
  });
  output += "\n/** One Generator contribution per format with a selected Generate plugin. */\n";
  output += "export const BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS: readonly AnyFormatGeneratorContribution[] = Object.freeze([\n";
  entries.forEach(({ plugins }, index) => {
    output += `  ...(BUILD_GENERATE && (${plugins.map(selectedConstant).join(" || ")}) ? [generator${index}] : []),\n`;
  });
  output += "]);\n";
  return output;
}

/**
 * The plugins' own message catalogs: every declared plugin's keys for the
 * catalog's key type, each pair checked disjoint at compile time, and the
 * selected plugins' messages for the runtime catalog.
 */
function renderMessages(manifests: readonly PluginManifest[]): string {
  const ordered = byOpenOrder(manifests).filter((manifest) => manifest.messages !== null);
  let output = HEADER;
  output += "import type { en } from \"./en\";\n";
  if (ordered.length > 0) {
    output += `import {\n${ordered.map((manifest) => `  ${selectedConstant(manifest)},\n`).join("")}`
      + "} from \"../buildSelection\";\n";
  }
  ordered.forEach((manifest, index) => {
    output += `import { ${manifest.messages!.moduleExport} as messages${index} } from "${importPath(OUTPUTS.messages, manifest.messages!.entry)}";\n`;
  });
  output += "\n/** A key two catalogs share. */\ntype Shared<A, B> = Extract<keyof A, keyof B>;\n";
  output += "/** Fails to compile unless two catalogs share no key. */\ntype Disjoint<T extends never> = T;\n\n";
  const catalogs = ["typeof en", ...ordered.map((_, index) => `typeof messages${index}`)];
  const pairs = catalogs.flatMap((left, index) => catalogs.slice(index + 1).map((right) => `Disjoint<Shared<${left}, ${right}>>`));
  output += "/** A plugin's keys are its own: none repeats the application's or another plugin's. */\n";
  output += `export type PluginMessagesAreDisjoint = [${pairs.join(", ")}];\n\n`;
  output += "/** Every declared plugin's messages: the keys its own sources may name. */\n";
  output += `export type PluginMessages = ${ordered.length === 0 ? "{}" : ordered.map((_, index) => `typeof messages${index}`).join(" & ")};\n\n`;
  output += "/** The build-selected plugins' messages, merged into the catalog. */\n";
  output += "export const SELECTED_PLUGIN_MESSAGES: Partial<PluginMessages> = Object.freeze({\n";
  ordered.forEach((manifest, index) => {
    output += `  ...(${selectedConstant(manifest)} ? messages${index} : {}),\n`;
  });
  output += "});\n";
  return output;
}

function rustString(value: string): string {
  if (Buffer.from(value, "utf8").toString("utf8") !== value) fail("native declaration strings must be valid UTF-8");
  const escaped = [...value].map((character) => {
    switch (character) {
      case '"': return '\\"';
      case "\\": return "\\\\";
      case "\n": return "\\n";
      case "\r": return "\\r";
      case "\t": return "\\t";
      default: {
        const scalar = character.codePointAt(0)!;
        return scalar < 0x20 ? `\\u{${scalar.toString(16)}}` : character;
      }
    }
  }).join("");
  return `"${escaped}"`;
}

export function pascalCase(id: string): string {
  return id.split("-").map((part) => part[0]!.toUpperCase() + part.slice(1)).join("");
}

function upperCamel(value: string): string {
  return value[0]!.toUpperCase() + value.slice(1);
}

const SOURCE_AUTHORITIES: Readonly<Record<SourceKind, string>> = {
  localFile: "LocalFileRead",
  localDirectory: "LocalDirectoryRead",
  remoteRange: "RemoteRangeRead",
  capturedCopy: "CapturedCopyRead",
};

/** The Rust names of one plugin's native crate, Functions trait and wrapper. */
function rustNames(manifest: PluginManifest) {
  const pascal = pascalCase(manifest.id);
  return {
    crate: nativePackage(manifest.id).replaceAll("-", "_"),
    functions: `${pascal}Functions`,
    plugin: `${pascal}Plugin`,
  };
}

/** One Function's trait method, by its class; a Control Function has none. */
function functionSignature(functionId: string, name: string, functionClass: FunctionClass, layout: QueryTableLayout): string | null {
  const method = functionMethod(name);
  const job = "job: AdapterJob, context: JobExecutionContext) -> Result<AdapterResult, AdapterFailure>;";
  switch (functionClass) {
    case "control":
      return null;
    case "open":
      return `/// \`${functionId}\`: capture the source and publish one Session.\nfn ${method}(&self, ${job}`;
    case "liveRead":
      return `/// \`${functionId}\`: a live read of one owned Session's source.\nfn ${method}(&self, ${job}`;
    case "generation":
      return `/// \`${functionId}\`: write the Job's outputs into its output transaction.\n`
        + `#[cfg(feature = "generate")]\nfn ${method}(&self, ${job}`;
    case "retainedProjection":
      return `/// \`${functionId}\`: a projection of one retained Session; no source read.\n`
        + `fn ${method}(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure>;`;
    case "engineExecution":
      return `/// \`${functionId}\`: bind one owned Session's declared Query layout;\n`
        + "/// the runtime's Query service runs the SQL.\n"
        + `fn ${method}(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<${layout === "schemaQualified" ? "QueryBinding" : "QueryTable"}, AdapterFailure>;`;
  }
}

/**
 * One plugin's declaration in its native crate: its manifest facts, the
 * trait of its declared Functions that its adapter implements, the wrapper
 * that serves them as its `<function>.v1` operations, and its constructor.
 */
function renderDeclaration(manifest: PluginManifest): string {
  const names = rustNames(manifest);
  const declared = manifest.functions.map((functionId) => ({
    functionId,
    name: functionId.slice(manifest.formatId.length + 1),
    functionClass: manifest.functionClasses[functionId]!,
  }));
  const ofClass = (...classes: FunctionClass[]) => declared.filter((item) => classes.includes(item.functionClass));
  const jobs = ofClass("open", "liveRead", "generation");
  const projections = ofClass("retainedProjection");
  const engine = ofClass("engineExecution")[0];
  const queryType = manifest.queryTableLayout === "schemaQualified" ? "QueryBinding" : "QueryTable";
  const { magic } = manifest.recognition;
  const optional = (value: string | null) => (value === null ? "None" : `Some(${rustString(magicHex(value))})`);
  let output = `${HEADER}//\n// The \`${manifest.id}\` plugin's declaration, which \`${manifest.native.adapter}\` implements.\n\n`;
  output += "use std::sync::Arc;\n\n";
  output += "use prisena_format_plugin_contract::grpc_wire::OwnerReference;\n";
  output += `use prisena_format_plugin_contract::{InspectionTargetShapeV1, OperationAuthorityKindV1, OperationClassV1, PlatformIdentity, QueryTableLayoutV1${manifest.native.fileReadLease === null ? "" : ", LocalFileReadLeaseModeV1"}${manifest.recognition.directory === null ? "" : ", RecognitionMarkerKindV1"}};\n`;
  output += `use prisena_format_worker_runtime::{AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext${projections.length > 0 ? ", RetainedProjectionRequest" : ""}};\n`;
  // A no-Engine declaration keeps the existing optional table hook for
  // compiled local Preview; declared Engines use their frozen layout type.
  const queryImport = engine === undefined ? "QueryTable" : queryType;
  output += `use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, ${queryImport}, QueryTableRequest};\n`;
  output += "use prisena_plugin_sdk::catalog::AdapterContribution;\n";
  output += `use prisena_plugin_sdk::plugin::{DeclaredFunction, ${manifest.native.fileReadLease === null ? "" : "DeclaredFileReadLease, "}${manifest.querySettings.length > 0 ? "DeclaredQuerySetting, " : ""}PluginManifest, PluginRecognition, ${manifest.recognition.directory === null ? "" : "PluginRecognitionMarker, "}PluginSessions};\n`;
  output += "use prisena_plugin_sdk::plugin_support::declared_contribution;\n";
  output += "use prisena_plugin_sdk::session_admission::SessionAdmission;\n\n";
  output += `/// The facts of \`${PLUGIN_ROOT}/${manifest.id}/plugin.json\` the Worker describes.\n`;
  output += "pub const MANIFEST: PluginManifest = PluginManifest {\n"
    + `id: ${rustString(manifest.id)},\n`
    + `format_id: ${rustString(manifest.formatId)},\n`
    + `target_kind: ${rustString(manifest.targetKind)},\n`
    + `target_shape: InspectionTargetShapeV1::${upperCamel(manifest.targetShape)},\n`
    + `open_order: ${manifest.open.order},\n`
    + `query_table_layout: QueryTableLayoutV1::${upperCamel(manifest.queryTableLayout)},\n`
    + `functions: &[${declared.map((item) => `DeclaredFunction { id: ${rustString(item.functionId)}, class: OperationClassV1::${upperCamel(item.functionClass)} }`).join(", ")}],\n`
    + `source_authorities: &[${manifest.sources.map((source) => (
      `${isRemoteSource(source) ? '#[cfg(feature = "remote-sources")] ' : ""}OperationAuthorityKindV1::${SOURCE_AUTHORITIES[source]}`
    )).join(", ")}],\n`
    + `local_file_read_lease: ${manifest.native.fileReadLease === null ? "None" : `Some(DeclaredFileReadLease { mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile, maximum_source_bytes: ${manifest.native.fileReadLease.maximumSourceBytes}, absent_suffixes: &[${manifest.native.fileReadLease.absentSuffixes.map(rustString).join(", ")}] })`},\n`
    + "recognition: PluginRecognition {\n"
    + `directory_markers: &[${manifest.recognition.directory?.markers.map((marker) => `PluginRecognitionMarker { path: ${rustString(marker.path)}, kind: RecognitionMarkerKindV1::${upperCamel(marker.kind)} }`).join(", ") ?? ""}],\n`
    + `extensions: &[${manifest.recognition.extensions.map(rustString).join(", ")}],\n`
    + `magic_start_hex: ${optional(magic.start)},\n`
    + `magic_end_hex: ${optional(magic.end)},\n`
    + `magic_extensionless: ${magic.extensionless},\n`
    + "},\n"
    + `query_settings: &[${manifest.querySettings.map((setting) => "DeclaredQuerySetting { "
      + `key: ${rustString(setting.key)}, display_name: ${rustString(setting.displayName)}, `
      + `default: ${setting.default}, engine_keys: &[${setting.engineKeys.map(rustString).join(", ")}] }`).join(", ")}],\n`
    + `levels: &[${manifest.levels.map((level) => rustString(level.id)).join(", ")}],\n`
    + "};\n\n";
  output += `/// What the \`${manifest.id}\` adapter implements: one method per declared\n`
    + "/// Function. Recognition is the Host's, from the declared rules, so\n"
    + "/// `recognize` has none.\n";
  output += `pub(crate) trait ${names.functions}: PluginSessions {\n`;
  output += "/// Optional combined compiled LiveRead profile; all adapters default to None.\n"
    + "fn local_live_read_profile(&self, _operation_key: &str) -> Option<LocalLiveReadProfile> { None }\n\n"
    + "fn execute_local_live_read(&self, job: AdapterJob, context: JobExecutionContext, actual: LocalLiveReadContext<'_>) -> Result<AdapterResult, AdapterFailure> {\n"
    + "let _ = (job, context, actual);\nErr(AdapterFailure::new(\"unsupported\", \"local-live-read\"))\n}\n\n";
  if (engine === undefined) {
    // This is the existing SDK hook, not a declaration or a second executor.
    // Catalog admission still refuses Engine Jobs absent from plugin.json.
    output += "/// Optional Session table hook; no Query Function/capability is declared here.\n"
      + "fn table_provider(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<QueryTable, AdapterFailure> {\n"
      + "let _ = (session_id, request);\nErr(AdapterFailure::new(\"unsupported\", \"query\"))\n}\n\n";
  }
  output += declared
    .map((item) => functionSignature(item.functionId, item.name, item.functionClass, manifest.queryTableLayout))
    .filter((signature) => signature !== null)
    .join("\n\n");
  output += "\n}\n\n";

  if (manifest.native.sessionStore) {
    output += "/// Implement the two release methods for an adapter's SessionStore.\n"
      + '#[allow(unused_macros, reason = "the generated callback test includes this wrapper with its own Session owner")]\n'
      + "macro_rules! impl_session_store {\n($adapter:ty) => {\n"
      + "impl prisena_plugin_sdk::plugin::PluginSessions for $adapter {\n"
      + "fn release_session(&self, session_id: &str) {\n"
      + "prisena_plugin_sdk::session_store::SessionStore::release_session(&self.sessions, session_id);\n}\n\n"
      + "fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {\n"
      + "prisena_plugin_sdk::session_store::SessionStore::release_owner(&self.sessions, owner);\n}\n}\n"
      + "};\n}\n"
      + '#[allow(unused_imports, reason = "the generated callback test uses its own Session owner")]\n'
      + "pub(crate) use impl_session_store;\n\n";
  }
  output += `/// Serves a [\`${names.functions}\`] implementation as the declared operations.\n`;
  output += `pub(crate) struct ${names.plugin}<T>(pub(crate) T);\n\n`;
  output += "/// The adapter the Worker serves for this plugin.\n";
  output += "pub fn create(admission: Arc<SessionAdmission>) -> Arc<dyn DefaultFormatAdapter> {\n"
    + `Arc::new(${names.plugin}(crate::${manifest.native.adapter}::new(admission)))\n}\n\n`;
  output += `impl<T: ${names.functions}> DefaultFormatAdapter for ${names.plugin}<T> {\n`;
  output += "fn local_live_read_profile(&self, operation_key: &str) -> Option<LocalLiveReadProfile> {\n"
    + "self.0.local_live_read_profile(operation_key)\n}\n\n";
  output += "fn execute_local_live_read(&self, job: AdapterJob, context: JobExecutionContext, actual: LocalLiveReadContext<'_>) -> Result<AdapterResult, AdapterFailure> {\n"
    + "self.0.execute_local_live_read(job, context, actual)\n}\n\n";
  output += "fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {\n"
    + "declared_contribution(&MANIFEST)\n}\n\n";
  const arm = (item: (typeof declared)[number], call: string) => (
    `${item.functionClass === "generation" ? "#[cfg(feature = \"generate\")]\n" : ""}`
    + `${rustString(`${item.functionId}.v1`)} => self.0.${functionMethod(item.name)}(${call}),\n`
  );
  output += "fn execute(&self, job: AdapterJob, context: JobExecutionContext) -> Result<AdapterResult, AdapterFailure> {\n"
    + "match job.operation_key.as_str() {\n"
    + jobs.map((item) => arm(item, "job, context")).join("")
    + "_ => Err(AdapterFailure::new(\"unsupported\", \"operation\")),\n}\n}\n";
  if (engine !== undefined) {
    output += `\nfn ${manifest.queryTableLayout === "schemaQualified" ? "query_binding" : "table_provider"}(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<${queryType}, AdapterFailure> {\n`
      + `self.0.${functionMethod(engine.name)}(session_id, request)\n}\n`;
  } else {
    output += "\nfn table_provider(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<QueryTable, AdapterFailure> {\n"
      + "self.0.table_provider(session_id, request)\n}\n";
  }
  if (projections.length > 0) {
    output += "\nfn project_retained(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {\n"
      + "match request.operation_key.as_str() {\n"
      + projections.map((item) => arm(item, "request")).join("")
      + "_ => Err(AdapterFailure::new(\"unsupported\", \"projection\")),\n}\n}\n";
  }
  output += "\nfn release_session(&self, session_id: &str) {\nself.0.release_session(session_id);\n}\n\n"
    + "fn release_owner(&self, owner: &OwnerReference) {\nself.0.release_owner(owner);\n}\n\n"
    + "fn revoke_connection_revision(&self, connection_revision: &str) -> Result<(), AdapterFailure> {\n"
    + "self.0.revoke_connection_revision(connection_revision)\n}\n";
  output += "}\n";
  return rustfmt(output, declarationOutput(manifest.id));
}

function renderWorkerFactories(manifests: readonly PluginManifest[]): string {
  const ordered = [...manifests].sort((left, right) => left.id.localeCompare(right.id));
  let output = HEADER;
  output += "//\n// Each plugin's native crate compiles behind its own `plugin-<id>` Cargo\n"
    + "// feature (ADR-0155) and states its declaration and adapter constructor.\n\n";
  output += "/// Every plugin compiled into this Worker binary, in identity order.\n";
  output += "pub(crate) const COMPILED: &[crate::plugin::CompiledPlugin] = &[\n";
  for (const manifest of ordered) {
    const { crate } = rustNames(manifest);
    output += `#[cfg(feature = ${rustString(`plugin-${manifest.id}`)})]\ncrate::plugin::CompiledPlugin {\n`
      + `manifest: ${crate}::MANIFEST,\n`
      + `private_payload_revision: ${manifest.native.privatePayloadRevision},\n`
      + `private_payload_source_digest: env!(${rustString(`PRISENA_PRIVATE_PAYLOAD_SOURCES_${manifest.id}`)}),\n`
      + `create: ${crate}::create,\n},\n`;
  }
  output += "];\n";
  return rustfmt(output, OUTPUTS.workerFactories);
}

export function rustfmt(source: string, path: string): string {
  const result = spawnSync("rustfmt", ["--edition", "2024", "--emit", "stdout"], { input: source, encoding: "utf8" });
  if (result.error) fail(`rustfmt could not start: ${result.error.message}`);
  if (result.status !== 0) fail(`rustfmt rejected the generated ${path}: ${result.stderr}`);
  return result.stdout;
}

function renderWorkerHostTests(root: string, manifests: readonly PluginManifest[], cargo: readonly PluginCargoFacts[]): string {
  const modules: string[] = [];
  const drivers: string[] = [];
  const recorders: string[] = [];
  for (const manifest of [...manifests].sort((left, right) => left.id.localeCompare(right.id))) {
    const entry = `${nativeCrate(manifest.id)}/host_tests/mod.rs`;
    if (!existsSync(join(root, entry))) continue;
    const module = "plugin_" + manifest.id.replaceAll("-", "_");
    const feature = `#[cfg(feature = ${rustString("plugin-" + manifest.id)})]\n`;
    const path = relative(dirname(OUTPUTS.workerHostTests), entry).replaceAll("\\", "/");
    modules.push(feature + `#[path = ${rustString(path)}]\npub(crate) mod ${module};\n`);
    drivers.push(feature + `${rustString(manifest.id)} => ${module}::driver(),\n`);
    if (existsSync(join(root, nativeCrate(manifest.id), "host_tests/recording.rs"))) {
      recorders.push(feature + `${rustString(manifest.id)} => ${module}::recorder().map_or(RecordingPlan::Skip, RecordingPlan::Custom),\n`);
    }
  }
  const support = cargo.filter((plugin) => plugin.testSupport).map(({ id }) => `feature = ${rustString(`plugin-${id}`)}`);
  const supportGuard = support.length === 0 ? "" :
    `#[cfg(all(not(feature = "test-support"), any(${support.join(", ")})))]\n`
    + 'compile_error!("The selected Worker Host tests require `--features test-support`.");\n\n';
  const source = "// @generated by scripts/format-plugins.ts; do not edit.\n"
    + "// Run `bun run format-plugins:write` after changing a Host test or recording entry or native Cargo feature.\n"
    + "// Plugin-owned Host tests are compiled only by the Worker test target.\n\n"
    + supportGuard
    + modules.join("") + "\n"
    + "use crate::host_query_tests::plugin_test_support::{Driver, RecordingPlan};\n\n"
    + "pub(crate) fn driver(plugin: &str) -> Option<Driver> {\nmatch plugin {\n"
    + drivers.join("") + "_ => None,\n}\n}\n\n"
    + "pub(crate) fn recorder(plugin: &str) -> RecordingPlan {\nmatch plugin {\n"
    + recorders.join("") + "_ => RecordingPlan::Driver,\n}\n}\n";
  return rustfmt(source, OUTPUTS.workerHostTests);
}

function renderCargoBlock(
  source: string,
  label: string,
  generated: readonly string[],
  owns: (lines: readonly string[]) => boolean,
): string {
  const lines = source.split("\n");
  const markers = lines.map((line) => line.trim());
  const begin = `# BEGIN GENERATED ${label}`;
  const end = `# END GENERATED ${label}`;
  const beginAt = markers.indexOf(begin);
  const endAt = markers.indexOf(end);
  if (beginAt < 0 || endAt <= beginAt || beginAt !== markers.lastIndexOf(begin) || endAt !== markers.lastIndexOf(end)) {
    fail(`expected one ordered pair of Cargo markers for ${label}`);
  }
  if (!owns(markers.slice(beginAt + 1, endAt))) fail(`Cargo block ${label} contains a hand-written entry or table`);
  lines.splice(beginAt + 1, endAt - beginAt - 1, ...generated);
  return lines.join("\n");
}

function hasOnlyCargoEntries(lines: readonly string[], owns: (name: string, value: unknown) => boolean): boolean {
  return !lines.some((line) => line.startsWith("#"))
    && Object.entries(cargoToml(lines.join("\n"), "generated Worker Cargo block")).every(([name, value]) => owns(name, value));
}

function ownsWorkerFeature(name: string): boolean {
  return name === "generate" || name === "test-support" || name === "remote-sources"
    || (name.startsWith("plugin-") && PLUGIN_ID.test(name.slice("plugin-".length)));
}

function ownsWorkerDependency(name: string, value: unknown): boolean {
  const prefix = "prisena-plugin-";
  const id = name.slice(prefix.length);
  return name.startsWith(prefix) && PLUGIN_ID.test(id) && value !== null && typeof value === "object"
    && "path" in value && value.path === posix.relative(WORKER_ROOT, nativeCrate(id));
}

function cargoFeature(name: string, members: readonly string[]): string[] {
  const quoted = members.map((member) => JSON.stringify(member));
  if (quoted.length <= 1) return [`${name} = [${quoted.join("")}]`];
  return [`${name} = [`, ...quoted.map((member) => `    ${member},`), "]"];
}

function renderWorkerCargo(root: string, plugins: readonly PluginCargoFacts[]): GeneratedFile {
  const source = repositoryFile(root, OUTPUTS.workerCargo, "Worker manifest");
  const features = [
    ...cargoFeature("generate", plugins.filter((plugin) => plugin.generate).map(({ id }) => `${nativePackage(id)}?/generate`)),
    ...cargoFeature("remote-sources", plugins.filter((plugin) => plugin.remoteSources).map(({ id }) => `${nativePackage(id)}?/remote-sources`)),
    ...cargoFeature("test-support", plugins.filter((plugin) => plugin.testSupport).map(({ id }) => `${nativePackage(id)}?/test-support`)),
    ...plugins.flatMap(({ id }) => cargoFeature(`plugin-${id}`, [`dep:${nativePackage(id)}`])),
  ];
  const dependencies = plugins.map(({ id }) =>
    `${nativePackage(id)} = { path = ${JSON.stringify(posix.relative(WORKER_ROOT, nativeCrate(id)))}, optional = true }`);
  const withFeatures = (entries: readonly string[]) =>
    renderCargoBlock(source, "PLUGIN FEATURES", entries, (lines) => hasOnlyCargoEntries(lines, ownsWorkerFeature));
  const withDependencies = (text: string, entries: readonly string[]) =>
    renderCargoBlock(text, "PLUGIN DEPENDENCIES", entries, (lines) => hasOnlyCargoEntries(lines, ownsWorkerDependency));
  const featureSentinel = "__prisena_generated_feature_block__";
  const dependencySentinel = "__prisena_generated_dependency_block__";
  const probe = withDependencies(withFeatures([`${featureSentinel} = []`]), [`${dependencySentinel} = {}`]);
  const manifest = cargoToml(probe, OUTPUTS.workerCargo);
  const featureTable = objectRecord(manifest.features, "Worker Cargo features");
  const dependencyTable = objectRecord(manifest.dependencies, "Worker Cargo dependencies");
  if (!Object.hasOwn(featureTable, featureSentinel) || !Object.hasOwn(dependencyTable, dependencySentinel)) {
    fail("Worker Cargo markers must be inside their features and dependencies tables");
  }
  const content = withDependencies(withFeatures(features), dependencies);
  cargoToml(content, OUTPUTS.workerCargo);
  return { path: OUTPUTS.workerCargo, content, original: source };
}

function renderWorkspaceCargo(root: string, plugins: readonly PluginCargoFacts[]): GeneratedFile {
  const source = repositoryFile(root, OUTPUTS.workspaceCargo, "workspace manifest");
  const leafMember = `"${PLUGIN_ROOT}/*/${LEAF_CRATE}",`;
  const owns = (lines: readonly string[]) => lines.every((line) => line === "" || line === leafMember);
  // Probe placement even when Cargo would reject an empty leaf glob.
  const sentinel = "__prisena_generated_leaf_member__";
  const withSentinel = renderCargoBlock(source, "PLUGIN LEAF MEMBERS", [`    "${sentinel}",`], owns);
  const workspace = objectRecord(cargoToml(withSentinel, OUTPUTS.workspaceCargo).workspace, "Cargo workspace");
  if (!Array.isArray(workspace.members) || !workspace.members.includes(sentinel)) {
    fail("Cargo leaf markers must be inside workspace.members");
  }
  const members = plugins.some((plugin) => plugin.leaf) ? [`    ${leafMember}`] : [];
  return { path: OUTPUTS.workspaceCargo, content: renderCargoBlock(source, "PLUGIN LEAF MEMBERS", members, owns), original: source };
}

function catalogBuildSelectionPaths(root: string): string[] {
  const configDirectory = dirname(OUTPUTS.allFormatsDevelopment);
  const configRoot = join(root, configDirectory);
  if (!existsSync(configRoot)) return [];
  if (!existsSync(join(root, ".git"))) {
    // Source archives contain only the published build configurations.
    return readdirSync(configRoot).filter((name) => name.endsWith(".json"))
      .map((name) => `${configDirectory}/${name}`);
  }
  const tracked = spawnSync("git", ["ls-files", "-z", "--", `:(glob)${configDirectory}/*.json`], {
    cwd: root, encoding: "utf8",
  });
  if (tracked.status !== 0) {
    fail(`Could not list versioned build configurations: ${tracked.error?.message ?? tracked.stderr.trim()}`);
  }
  return tracked.stdout.split("\0")
    .filter((path) => path !== "" && lstatSync(join(root, path), { throwIfNoEntry: false }) !== undefined);
}

function renderFormatCatalog(
  root: string, manifests: readonly PluginManifest[], allFormats: BuildSelectionDocument,
): string {
  const selections = catalogBuildSelectionPaths(root)
    .filter((path) => path !== OUTPUTS.allFormatsDevelopment)
    .map((path) => {
      const source = repositoryFile(root, path, "Build configuration");
      try {
        return { path, plugins: parseBuildSelection(JSON.parse(source), manifests).plugins };
      } catch (error) {
        return fail(`${path}: ${error instanceof Error ? error.message : String(error)}`);
      }
    });
  selections.push({ path: OUTPUTS.allFormatsDevelopment, plugins: allFormats.plugins });
  selections.sort((left, right) => left.path.localeCompare(right.path, "en"));

  const lines = [
    "# Format catalog",
    "",
    "<!-- Generated by scripts/format-plugins.ts. Run bun run format-plugins:write. -->",
    "",
    "Declarations supply target shapes, capabilities and Functions. The linked",
    "build configurations select which plugins and capabilities to compile.",
    "Each plugin's guide owns its supported profiles and acceptance.",
    "[Build selection](BUILD.md#selection)",
    "",
  ];
  for (const manifest of byOpenOrder(manifests)) {
    const path = `${PLUGIN_ROOT}/${manifest.id}`;
    const readme = `${path}/README.md`;
    const guide = lstatSync(join(root, readme), { throwIfNoEntry: false })?.isFile()
      ? `[Plugin guide](../${readme})` : `[Plugin directory](../${path})`;
    const builds = selections.filter(({ plugins }) => plugins.includes(manifest.id))
      .map(({ path }) => {
        const name = posix.basename(path);
        return `[\`${name}\`](../${posix.dirname(path)}/${encodeURIComponent(name)})`;
      })
      .join(",\n  ");
    lines.push(
      `## ${manifest.id}`, "",
      `[Declaration](../${path}/plugin.json) · ${guide}`, "",
      `- Target \`${manifest.targetShape}\` (\`${manifest.targetKind}\`)`,
      `- Capabilities ${manifest.capabilities.map((capability) => `\`${capability}\``).join(", ")}`,
      `- Build selections ${builds}`,
      "",
      "| Function | Class |",
      "| --- | --- |",
      ...manifest.functions.map((id) => `| \`${id}\` | \`${manifest.functionClasses[id]}\` |`),
      "",
    );
  }
  return lines.join("\n");
}

/** Validate every declaration, then render every owned output in memory. */
export function renderOutputs(root: string, manifests: readonly PluginManifest[] = loadManifests(root)): GeneratedFile[] {
  const cargo = validateManifests(root, manifests);
  const allFormats = developmentSelectionDocument(byOpenOrder(manifests).map(({ id }) => id), manifests);
  return [
    renderWorkspaceCargo(root, cargo),
    renderWorkerCargo(root, cargo),
    { path: OUTPUTS.allFormatsDevelopment, content: JSON.stringify(allFormats, null, 2) + "\n" },
    { path: OUTPUTS.catalog, content: renderFormatCatalog(root, manifests, allFormats) },
    { path: OUTPUTS.manifests, content: renderManifests(manifests) },
    { path: OUTPUTS.buildSelection, content: renderBuildSelection(manifests) },
    { path: OUTPUTS.plugins, content: renderPlugins(manifests) },
    { path: OUTPUTS.generators, content: renderGenerators(manifests) },
    { path: OUTPUTS.messages, content: renderMessages(manifests) },
    { path: OUTPUTS.workerFactories, content: renderWorkerFactories(manifests) },
    { path: OUTPUTS.workerHostTests, content: renderWorkerHostTests(root, manifests, cargo) },
    ...manifests.map((manifest) => ({ path: declarationOutput(manifest.id), content: renderDeclaration(manifest) })),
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
      if (file.original !== undefined && repositoryFile(root, file.path, "Cargo manifest") !== file.original) {
        fail(`${file.path} changed while generating plugin registration; rerun format-plugins:write`);
      }
      renameSync(temporary, destination);
    } catch (error) {
      rmSync(temporary, { force: true });
      throw error;
    }
  }
  return changed;
}

function main(): void {
  const mode = process.argv[2];
  if ((mode !== "write" && mode !== "check") || process.argv.length !== 3) {
    console.error("usage: bun run scripts/format-plugins.ts <write|check>");
    process.exit(2);
  }
  const root = resolve(import.meta.dir, "..");
  try {
    const files = renderOutputs(root);
    if (mode === "check") {
      const stale = staleOutputs(root, files);
      if (stale.length > 0) {
        console.error(`format-plugins: generated outputs are stale; run \`bun run format-plugins:write\`:\n  ${stale.join("\n  ")}`);
        process.exit(1);
      }
      console.log(`format-plugins: ${files.length} generated outputs match ${PLUGIN_ROOT}`);
    } else {
      const changed = writeOutputs(root, files);
      console.log(changed.length === 0
        ? "format-plugins: generated outputs are current"
        : `format-plugins: wrote ${changed.join(", ")}`);
    }
  } catch (error) {
    if (error instanceof PluginManifestError) {
      console.error(`format-plugins: ${error.message}`);
      process.exit(1);
    }
    throw error;
  }
}

if (import.meta.main) main();
