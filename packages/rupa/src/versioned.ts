import { type Converter, deriveConverter, type Problem } from "./convert.js";
import {
  type AnySchema,
  type Infer,
  type InferInput,
  type RefTarget,
  Schema,
  trust,
} from "./schema.js";

export type Versions = Readonly<Record<number, AnySchema>>;
// oxlint-disable-next-line typescript/no-generated-empty-object-type -- the empty starting point of a history
export type NoVersions = Readonly<Record<never, never>>;

export interface Migration<Prev, Next> {
  /** Converts the previous version into this one. Derived automatically when omitted. */
  readonly up?: (value: Prev) => Next;
  /** Converts this version into the previous one. Derived automatically when omitted. */
  readonly down?: (value: Next) => Prev;
}

export interface VersionOptions<Prev, Next> extends Migration<Prev, Next> {
  /**
   * The release this version became public in. Versions without `since` are drafts.
   * Releases are opaque, ordered labels to rupa (e.g. dates); consumers give them meaning.
   */
  readonly since?: string;
}

export type MigrationMode = "auto" | "explicit";

export interface VersionStep {
  readonly version: number;
  readonly schema: AnySchema;
  readonly since: string | undefined;
  /** From the previous version to this one; undefined for version 1. */
  readonly up: Converter | undefined;
  /** From this version to the previous one; undefined for version 1. */
  readonly down: Converter | undefined;
  readonly upMode: MigrationMode | undefined;
  readonly downMode: MigrationMode | undefined;
}

export class IncompatibleVersionError extends Error {
  override readonly name = "IncompatibleVersionError";
  readonly problems: readonly (Problem & { readonly direction: "up" | "down" })[];

  constructor(
    name: string,
    from: number,
    to: number,
    problems: readonly (Problem & { readonly direction: "up" | "down" })[],
  ) {
    const lines = problems.map(
      (p) =>
        `  ${p.direction === "up" ? `v${from} -> v${to}` : `v${to} -> v${from}`} ${p.path}: ${p.message}`,
    );
    super(
      `${name} v${to} is not automatically compatible with v${from}; ` +
        `provide ${[...new Set(problems.map((p) => `"${p.direction}"`))].join(" and ")}:\n${lines.join("\n")}`,
    );
    this.problems = problems;
  }
}

/** The shape every versioned history has, independent of its type parameters. */
export interface AnyVersioned extends RefTarget {
  readonly "~versions": Versions;
  readonly "~latest": number;
  readonly kind: string;
  readonly meta: unknown;
  readonly steps: readonly VersionStep[];
  since(version: number): string | undefined;
  convert(value: unknown, from: number, to: number): unknown;
}

export type LatestOf<D extends { readonly "~latest": number }> = D["~latest"];
export type SchemaAt<
  D extends { readonly "~versions": Versions },
  N extends number,
> = D["~versions"][N];

/**
 * An append-only history of schemas. Each new version must be convertible to and from
 * the previous one: rupa derives the conversion when it can and otherwise requires an
 * explicit `up`/`down`, failing at definition time.
 *
 * Instances are immutable; `version()` returns a new history.
 */
export class Versioned<
  K extends string = string,
  Name extends string = string,
  M = unknown,
  V extends Versions = NoVersions,
  L extends number = never,
> implements AnyVersioned {
  declare readonly "~versions": V;
  declare readonly "~latest": L;
  readonly kind: K;
  readonly name: Name;
  readonly meta: M;
  readonly steps: readonly VersionStep[];

  constructor(kind: K, name: Name, meta: M, steps: readonly VersionStep[] = []) {
    this.kind = kind;
    this.name = name;
    this.meta = meta;
    this.steps = steps;
  }

  get latest(): L {
    if (this.steps.length === 0) throw new Error(`${this.name} has no versions`);
    return trust<L>(this.steps.length);
  }

  version<N extends number, S extends AnySchema>(
    version: N,
    schema: S,
    options: VersionOptions<Infer<V[L]>, InferInput<S>> = {},
  ): Versioned<K, Name, M, V & Readonly<Record<N, S>>, N> {
    const step = buildStep(this.name, this.steps, version, schema, {
      up: options.up === undefined ? undefined : (value) => options.up?.(trust(value)),
      down: options.down === undefined ? undefined : (value) => options.down?.(trust(value)),
      since: options.since,
    });
    return new Versioned(this.kind, this.name, this.meta, [...this.steps, step]);
  }

  /** A schema referencing version `version` of this history. */
  v<N extends keyof V & number>(version: N): Schema<Infer<V[N]>, InferInput<V[N]>> {
    this.at(version);
    return new Schema({ kind: "ref", target: this, version });
  }

  at(version: number): AnySchema {
    const step = this.steps[version - 1];
    if (step === undefined) throw new RangeError(`${this.name} has no version ${version}`);
    return step.schema;
  }

  since(version: number): string | undefined {
    return this.steps[version - 1]?.since;
  }

  /** Validates `value` as version `from` and converts it to a valid version `to`. */
  convert(value: unknown, from: number, to: number): unknown {
    const parsed = this.at(from).parse(value);
    return this.at(to).parse(this.convertUnchecked(parsed, from, to));
  }

  convertUnchecked(value: unknown, from: number, to: number): unknown {
    this.at(from);
    this.at(to);
    let current = value;
    for (let n = from + 1; n <= to; n++) current = this.#step(n).up?.(current);
    for (let n = from; n > to; n--) current = this.#step(n).down?.(current);
    return current;
  }

  #step(version: number): VersionStep {
    const step = this.steps[version - 1];
    if (step === undefined) throw new RangeError(`${this.name} has no version ${version}`);
    return step;
  }
}

/** Creates an empty history. */
export function versioned<const Name extends string>(
  name: Name,
): Versioned<"versioned", Name, undefined> {
  return new Versioned("versioned", name, undefined);
}

/**
 * Validates and builds the next step of a history. Shared by every kind of history
 * so they all enforce the same rules.
 */
export function buildStep(
  name: string,
  steps: readonly VersionStep[],
  version: number,
  schema: AnySchema,
  options: { up: Converter | undefined; down: Converter | undefined; since: string | undefined },
): VersionStep {
  const expected = steps.length + 1;
  if (version !== expected)
    throw new Error(`${name}: expected version ${expected}, got ${version}`);

  const prev = steps.at(-1);
  if (prev === undefined) {
    if (options.up !== undefined || options.down !== undefined) {
      throw new Error(`${name}: version 1 cannot have migrations`);
    }
    return {
      version,
      schema,
      since: options.since,
      up: undefined,
      down: undefined,
      upMode: undefined,
      downMode: undefined,
    };
  }

  if (options.since !== undefined) {
    if (prev.since === undefined) {
      throw new Error(`${name}: v${version} cannot be released while v${prev.version} is a draft`);
    }
    if (options.since < prev.since) {
      throw new Error(
        `${name}: v${version} is released (${options.since}) before v${prev.version} (${prev.since})`,
      );
    }
  }

  const problems: (Problem & { direction: "up" | "down" })[] = [];
  const resolve = (
    direction: "up" | "down",
    explicit: Converter | undefined,
    source: AnySchema,
    target: AnySchema,
  ): [Converter | undefined, MigrationMode] => {
    if (explicit !== undefined) return [(value) => target.parse(explicit(value)), "explicit"];
    const derived = deriveConverter(source, target);
    if (derived.ok) return [derived.convert, "auto"];
    for (const p of derived.problems)
      problems.push({ path: p.path, message: p.message, direction });
    return [undefined, "auto"];
  };

  const [up, upMode] = resolve("up", options.up, prev.schema, schema);
  const [down, downMode] = resolve("down", options.down, schema, prev.schema);
  if (problems.length > 0)
    throw new IncompatibleVersionError(name, prev.version, version, problems);
  return { version, schema, since: options.since, up, down, upMode, downMode };
}
