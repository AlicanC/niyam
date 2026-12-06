import type { SchemaNode, StringFormat } from "./ir.js";

export type Path = readonly (string | number)[];

export interface Issue {
  readonly path: Path;
  readonly message: string;
}

export function formatPath(path: Path): string {
  return path.reduce<string>(
    (out, segment) => (typeof segment === "number" ? `${out}[${segment}]` : `${out}.${segment}`),
    "$",
  );
}

export class SchemaError extends Error {
  override readonly name = "SchemaError";
  readonly issues: readonly Issue[];

  constructor(issues: readonly Issue[]) {
    super(issues.map((issue) => `${formatPath(issue.path)}: ${issue.message}`).join("; "));
    this.issues = issues;
  }
}

export type ParseResult<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly issues: readonly Issue[] };

/** Something a `ref` can point at: a named, versioned schema history. */
export interface RefTarget {
  readonly name: string;
  readonly latest: number;
  at(version: number): AnySchema;
  /** Converts an already-valid value between two versions of this history. */
  convertUnchecked(value: unknown, from: number, to: number): unknown;
}

/**
 * Something with an identity: a named history whose instances are addressed by an id
 * that never changes across versions. Plain types have no id.
 */
export interface EntityTarget {
  readonly name: string;
  readonly identity: AnySchema;
}

/** An entity as seen by the type system, with its name and id types preserved. */
export interface AnyEntity extends EntityTarget {
  readonly "~id": AnySchema;
}

/** The value of a reference to one of the entities in `E`. */
export type RefValue<E> = E extends AnyEntity ? { kind: E["name"]; id: Infer<E["~id"]> } : never;
export type RefInput<E> = E extends AnyEntity
  ? { kind: E["name"]; id: InferInput<E["~id"]> }
  : never;

export type FieldMode = "required" | "optional" | "default";

export interface FieldDef {
  readonly schema: AnySchema;
  readonly mode: FieldMode;
  readonly defaultValue?: unknown;
}

export interface StringOptions {
  readonly format?: StringFormat;
  readonly minLength?: number;
  readonly maxLength?: number;
}

export interface NumberOptions {
  readonly min?: number;
  readonly max?: number;
}

/** A schema's structure, with live links to child schemas and ref targets. */
export type Def =
  | ({ readonly kind: "string" } & StringOptions)
  | ({ readonly kind: "number"; readonly integer?: true } & NumberOptions)
  | { readonly kind: "boolean" }
  | { readonly kind: "literal"; readonly value: string | number | boolean }
  | { readonly kind: "enum"; readonly values: readonly string[] }
  | { readonly kind: "array"; readonly items: AnySchema }
  | { readonly kind: "record"; readonly values: AnySchema }
  | { readonly kind: "object"; readonly fields: Readonly<Record<string, FieldDef>> }
  | {
      readonly kind: "union";
      readonly discriminator: string;
      readonly variants: Readonly<Record<string, AnySchema>>;
    }
  | { readonly kind: "nullable"; readonly inner: AnySchema }
  | { readonly kind: "ref"; readonly target: RefTarget; readonly version: number }
  | { readonly kind: "entity-ref"; readonly targets: readonly EntityTarget[] }
  | { readonly kind: "unknown" };

/**
 * A runtime schema. `Out` is the parsed type; `In` is what parsing accepts (fields
 * with defaults may be omitted).
 */
export class Schema<Out = unknown, In = Out> {
  declare readonly "~types": { readonly out: Out; readonly in: In } | undefined;
  readonly def: Def;

  constructor(def: Def) {
    this.def = def;
  }

  parse(input: unknown): Out {
    const result = this.safeParse(input);
    if (!result.ok) throw new SchemaError(result.issues);
    return result.value;
  }

  safeParse(input: unknown): ParseResult<Out> {
    const issues: Issue[] = [];
    const value = check(this.def, input, [], issues);
    return issues.length > 0 ? { ok: false, issues } : { ok: true, value: trust<Out>(value) };
  }

  /** Marks this schema as an optional object field. */
  optional(): Field<this, "optional"> {
    return new Field(this, "optional", undefined);
  }

  /** Marks this schema as an object field that is filled with `value` when missing. */
  default(value: Out): Field<this, "default"> {
    return new Field(this, "default", this.parse(value));
  }

  /** The serializable form of this schema. */
  toNode(): SchemaNode {
    return toNode(this.def);
  }

  toJSON(): SchemaNode {
    return this.toNode();
  }
}

export type AnySchema = Schema;
export type Infer<S> = S extends Schema<infer Out, unknown> ? Out : never;
export type InferInput<S> = S extends Schema<unknown, infer In> ? In : never;

export class Field<
  S extends AnySchema = AnySchema,
  M extends "optional" | "default" = "optional" | "default",
> {
  readonly schema: S;
  readonly mode: M;
  readonly defaultValue: unknown;

  constructor(schema: S, mode: M, defaultValue: unknown) {
    this.schema = schema;
    this.mode = mode;
    this.defaultValue = defaultValue;
  }
}

export type Shape = Readonly<Record<string, AnySchema | Field>>;

type Simplify<T> = { [K in keyof T]: T[K] };
type EntrySchema<E> = E extends Field<infer S> ? S : E;
type OptionalOutKeys<Sh> = {
  [K in keyof Sh]: Sh[K] extends Field<AnySchema, "optional"> ? K : never;
}[keyof Sh];
type OptionalInKeys<Sh> = { [K in keyof Sh]: Sh[K] extends Field ? K : never }[keyof Sh];

export type ShapeOut<Sh extends Shape> = Simplify<
  { [K in Exclude<keyof Sh, OptionalOutKeys<Sh>>]: Infer<EntrySchema<Sh[K]>> } & {
    [K in OptionalOutKeys<Sh>]?: Infer<EntrySchema<Sh[K]>>;
  }
>;

export type ShapeIn<Sh extends Shape> = Simplify<
  { [K in Exclude<keyof Sh, OptionalInKeys<Sh>>]: InferInput<EntrySchema<Sh[K]>> } & {
    [K in OptionalInKeys<Sh>]?: InferInput<EntrySchema<Sh[K]>>;
  }
>;

export class ObjectSchema<Sh extends Shape> extends Schema<ShapeOut<Sh>, ShapeIn<Sh>> {
  readonly shape: Sh;

  constructor(shape: Sh) {
    super({
      kind: "object",
      fields: Object.fromEntries(
        Object.entries(shape).map(([key, entry]) => [key, toFieldDef(entry)]),
      ),
    });
    this.shape = shape;
  }

  /** A new object schema with `more` fields added (or replaced). */
  extend<More extends Shape>(more: More): ObjectSchema<Omit<Sh, keyof More> & More> {
    return new ObjectSchema(trust<Omit<Sh, keyof More> & More>({ ...this.shape, ...more }));
  }
}

export type AnyObjectSchema = ObjectSchema<Shape>;

type UnionOut<D extends string, V extends Readonly<Record<string, AnyObjectSchema>>> = {
  [K in keyof V & string]: Simplify<{ [P in D]: K } & Infer<V[K]>>;
}[keyof V & string];

type UnionIn<D extends string, V extends Readonly<Record<string, AnyObjectSchema>>> = {
  [K in keyof V & string]: Simplify<{ [P in D]: K } & InferInput<V[K]>>;
}[keyof V & string];

function toFieldDef(entry: AnySchema | Field): FieldDef {
  if (entry instanceof Field) {
    return entry.mode === "default"
      ? { schema: entry.schema, mode: "default", defaultValue: entry.defaultValue }
      : { schema: entry.schema, mode: "optional" };
  }
  return { schema: entry, mode: "required" };
}

/** Schema builders. */
export const r = {
  string(options: StringOptions = {}): Schema<string> {
    return new Schema({ kind: "string", ...options });
  },
  number(options: NumberOptions = {}): Schema<number> {
    return new Schema({ kind: "number", ...options });
  },
  integer(options: NumberOptions = {}): Schema<number> {
    return new Schema({ kind: "number", integer: true, ...options });
  },
  boolean(): Schema<boolean> {
    return new Schema({ kind: "boolean" });
  },
  literal<const V extends string | number | boolean>(value: V): Schema<V> {
    return new Schema({ kind: "literal", value });
  },
  enum<const V extends readonly [string, ...string[]]>(values: V): Schema<V[number]> {
    return new Schema({ kind: "enum", values });
  },
  array<S extends AnySchema>(items: S): Schema<Infer<S>[], InferInput<S>[]> {
    return new Schema({ kind: "array", items });
  },
  record<S extends AnySchema>(
    values: S,
  ): Schema<Record<string, Infer<S>>, Record<string, InferInput<S>>> {
    return new Schema({ kind: "record", values });
  },
  object<Sh extends Shape>(shape: Sh): ObjectSchema<Sh> {
    return new ObjectSchema(shape);
  },
  /** A discriminated union. Variants must not declare the discriminator themselves. */
  union<const D extends string, V extends Readonly<Record<string, AnyObjectSchema>>>(
    discriminator: D,
    variants: V,
  ): Schema<UnionOut<D, V>, UnionIn<D, V>> {
    for (const [tag, variant] of Object.entries(variants)) {
      if (Object.hasOwn(variant.shape, discriminator)) {
        throw new Error(`union variant "${tag}" must not declare discriminator "${discriminator}"`);
      }
    }
    return new Schema({ kind: "union", discriminator, variants });
  },
  /** A reference `{ kind, id }` to an instance of one of `targets`, validated with its id schema. */
  ref<const E extends readonly [AnyEntity, ...AnyEntity[]]>(
    ...targets: E
  ): Schema<RefValue<E[number]>, RefInput<E[number]>> {
    const names = new Set<string>();
    for (const target of targets) {
      if (!(target.identity instanceof Schema)) {
        throw new TypeError(`r.ref: "${target.name}" is not an entity (it has no id schema)`);
      }
      if (names.has(target.name)) throw new Error(`r.ref: "${target.name}" is listed twice`);
      names.add(target.name);
    }
    return new Schema({ kind: "entity-ref", targets });
  },
  nullable<S extends AnySchema>(inner: S): Schema<Infer<S> | null, InferInput<S> | null> {
    return new Schema({ kind: "nullable", inner });
  },
  unknown(): Schema {
    return new Schema({ kind: "unknown" });
  },
};

/** Narrows `unknown` to a type the caller has already verified. */
// oxlint-disable-next-line typescript/no-unnecessary-type-parameters -- the parameter is the point
export function trust<T>(value: unknown): T {
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion -- callers have validated `value`
  return value as T;
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const FORMATS: Readonly<Record<StringFormat, (value: string) => boolean>> = {
  email: (value) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value),
  uri: (value) => URL.canParse(value),
  uuid: (value) => /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value),
  "date-time": (value) => /^\d{4}-\d{2}-\d{2}T/.test(value) && !Number.isNaN(Date.parse(value)),
};

function describe(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

function check(def: Def, value: unknown, path: Path, issues: Issue[]): unknown {
  const fail = (message: string): undefined => {
    issues.push({ path, message });
    return undefined;
  };

  switch (def.kind) {
    case "string": {
      if (typeof value !== "string") return fail(`expected string, got ${describe(value)}`);
      if (def.minLength !== undefined && value.length < def.minLength) {
        fail(`must be at least ${def.minLength} characters`);
      }
      if (def.maxLength !== undefined && value.length > def.maxLength) {
        fail(`must be at most ${def.maxLength} characters`);
      }
      if (def.format !== undefined && !FORMATS[def.format](value)) fail(`expected ${def.format}`);
      return value;
    }
    case "number": {
      if (typeof value !== "number" || !Number.isFinite(value)) {
        return fail(`expected number, got ${describe(value)}`);
      }
      if (def.integer === true && !Number.isInteger(value)) fail("expected integer");
      if (def.min !== undefined && value < def.min) fail(`must be >= ${def.min}`);
      if (def.max !== undefined && value > def.max) fail(`must be <= ${def.max}`);
      return value;
    }
    case "boolean":
      return typeof value === "boolean" ? value : fail(`expected boolean, got ${describe(value)}`);
    case "literal":
      return value === def.value ? value : fail(`expected ${JSON.stringify(def.value)}`);
    case "enum":
      return typeof value === "string" && def.values.includes(value)
        ? value
        : fail(`expected one of ${def.values.map((v) => JSON.stringify(v)).join(", ")}`);
    case "array":
      if (!Array.isArray(value)) return fail(`expected array, got ${describe(value)}`);
      return value.map((item, index) => check(def.items.def, item, [...path, index], issues));
    case "record":
      if (!isPlainObject(value)) return fail(`expected object, got ${describe(value)}`);
      return Object.fromEntries(
        Object.entries(value).map(([key, inner]) => [
          key,
          check(def.values.def, inner, [...path, key], issues),
        ]),
      );
    case "object": {
      if (!isPlainObject(value)) return fail(`expected object, got ${describe(value)}`);
      const out: Record<string, unknown> = {};
      for (const [key, field] of Object.entries(def.fields)) {
        const raw = value[key];
        if (raw === undefined) {
          if (field.mode === "default") out[key] = structuredClone(field.defaultValue);
          else if (field.mode === "required")
            issues.push({ path: [...path, key], message: "required" });
          continue;
        }
        out[key] = check(field.schema.def, raw, [...path, key], issues);
      }
      return out;
    }
    case "union": {
      if (!isPlainObject(value)) return fail(`expected object, got ${describe(value)}`);
      const tag = value[def.discriminator];
      const variant =
        typeof tag === "string" && Object.hasOwn(def.variants, tag) ? def.variants[tag] : undefined;
      if (variant === undefined) {
        issues.push({
          path: [...path, def.discriminator],
          message: `expected one of ${Object.keys(def.variants)
            .map((v) => JSON.stringify(v))
            .join(", ")}`,
        });
        return undefined;
      }
      const parsed = check(variant.def, value, path, issues);
      return isPlainObject(parsed) ? { [def.discriminator]: tag, ...parsed } : parsed;
    }
    case "nullable":
      return value === null ? null : check(def.inner.def, value, path, issues);
    case "ref":
      return check(def.target.at(def.version).def, value, path, issues);
    case "entity-ref": {
      if (!isPlainObject(value)) return fail(`expected reference, got ${describe(value)}`);
      const kind = value["kind"];
      const target = def.targets.find((t) => t.name === kind);
      if (target === undefined) {
        issues.push({
          path: [...path, "kind"],
          message: `expected one of ${def.targets.map((t) => JSON.stringify(t.name)).join(", ")}`,
        });
        return undefined;
      }
      return { kind, id: check(target.identity.def, value["id"], [...path, "id"], issues) };
    }
    case "unknown":
      return value;
  }
}

export function toNode(def: Def): SchemaNode {
  switch (def.kind) {
    case "string":
    case "number":
    case "boolean":
    case "literal":
    case "enum":
    case "unknown":
      return def;
    case "array":
      return { kind: "array", items: toNode(def.items.def) };
    case "record":
      return { kind: "record", values: toNode(def.values.def) };
    case "object":
      return {
        kind: "object",
        fields: Object.fromEntries(
          Object.entries(def.fields).map(([key, field]) => [
            key,
            {
              schema: toNode(field.schema.def),
              ...(field.mode === "optional" ? { optional: true as const } : {}),
              ...(field.mode === "default" ? { default: field.defaultValue } : {}),
            },
          ]),
        ),
      };
    case "union":
      return {
        kind: "union",
        discriminator: def.discriminator,
        variants: Object.fromEntries(
          Object.entries(def.variants).map(([tag, variant]) => [tag, toNode(variant.def)]),
        ),
      };
    case "nullable":
      return { kind: "nullable", inner: toNode(def.inner.def) };
    case "ref":
      return { kind: "ref", name: def.target.name, version: def.version };
    case "entity-ref":
      return { kind: "entity-ref", entities: def.targets.map((t) => t.name) };
  }
}

export interface References {
  /** Versioned schemas embedded by version (`Money.v(1)`). */
  readonly versions: { target: RefTarget; version: number }[];
  /** Entities referenced by id (`r.ref(User)`). */
  readonly entities: EntityTarget[];
}

/** Every `ref` directly inside `schema` (not following into the referenced schemas). */
export function collectRefs(schema: AnySchema): { target: RefTarget; version: number }[] {
  return collectReferences(schema).versions;
}

/** Every version ref and entity ref directly inside `schema`. */
export function collectReferences(schema: AnySchema): References {
  const refs: { target: RefTarget; version: number }[] = [];
  const entities: EntityTarget[] = [];
  const walk = (def: Def): void => {
    switch (def.kind) {
      case "array":
        return walk(def.items.def);
      case "record":
        return walk(def.values.def);
      case "nullable":
        return walk(def.inner.def);
      case "object":
        for (const field of Object.values(def.fields)) walk(field.schema.def);
        return;
      case "union":
        for (const variant of Object.values(def.variants)) walk(variant.def);
        return;
      case "ref":
        refs.push({ target: def.target, version: def.version });
        return;
      case "entity-ref":
        entities.push(...def.targets);
        return;
      case "string":
      case "number":
      case "boolean":
      case "literal":
      case "enum":
      case "unknown":
        return;
    }
  };
  walk(schema.def);
  return { versions: refs, entities };
}
