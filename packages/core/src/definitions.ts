import {
  type AnySchema,
  type AnyVersioned,
  buildStep,
  type Infer,
  type InferInput,
  type Migration,
  type NoVersions,
  trust,
  Versioned,
  type VersionOptions,
  type Versions,
} from "@niyam/rupa";

export interface Described {
  readonly description?: string;
}

export interface ResourceMeta extends Described {
  /** Set when instances of this resource can act. */
  readonly actor?: { readonly human: boolean };
}

export interface EventMeta extends Described {
  /** The kind of resource the event is about, for routing and muting by source. */
  readonly source?: AnyVersioned;
}

/** A reusable data type. Types are embedded by version (`Money.v(1)`), never released alone. */
export function defineType<const Name extends string>(
  name: Name,
  meta: Described = {},
): Versioned<"type", Name, Described> {
  return new Versioned("type", name, meta);
}

/** Something with an id and state that actions operate on. Versions describe its state. */
export function defineResource<const Name extends string>(
  name: Name,
  meta: ResourceMeta = {},
): Versioned<"resource", Name, ResourceMeta> {
  return new Versioned("resource", name, meta);
}

/** A resource that can act: a user, an organization, a service account. */
export function defineActor<const Name extends string>(
  name: Name,
  meta: Described & { readonly human: boolean },
): Versioned<"resource", Name, ResourceMeta> {
  const { human, ...rest } = meta;
  return new Versioned("resource", name, { ...rest, actor: { human } });
}

/** How a principal proves who it is (session, api key). Versions describe its claims. */
export function defineCredential<const Name extends string>(
  name: Name,
  meta: Described = {},
): Versioned<"credential", Name, Described> {
  return new Versioned("credential", name, meta);
}

/** Something that happened. Versions describe its payload. */
export function defineEvent<const Name extends string>(
  name: Name,
  meta: EventMeta = {},
): Versioned<"event", Name, EventMeta> {
  return new Versioned("event", name, meta);
}

export interface ActionVersionOptions<PrevIn, NextIn, PrevOut, NextOut> {
  readonly since?: string;
  readonly input?: Migration<PrevIn, NextIn>;
  readonly output?: Migration<PrevOut, NextOut>;
}

/**
 * Something an actor can do. Each version has an input and an output schema, which
 * evolve together under one version number.
 */
export class ActionDefinition<
  Name extends string = string,
  VI extends Versions = NoVersions,
  VO extends Versions = NoVersions,
  L extends number = never,
> {
  declare readonly "~latest": L;
  readonly kind = "action";
  readonly name: Name;
  readonly meta: Described;
  readonly input: Versioned<"action.input", `${Name}#input`, Described, VI, L>;
  readonly output: Versioned<"action.output", `${Name}#output`, Described, VO, L>;

  constructor(
    name: Name,
    meta: Described,
    input: Versioned<"action.input", `${Name}#input`, Described, VI, L>,
    output: Versioned<"action.output", `${Name}#output`, Described, VO, L>,
  ) {
    this.name = name;
    this.meta = meta;
    this.input = input;
    this.output = output;
  }

  get latest(): L {
    return this.input.latest;
  }

  since(version: number): string | undefined {
    return this.input.since(version);
  }

  version<N extends number, I extends AnySchema, O extends AnySchema>(
    version: N,
    schemas: { readonly input: I; readonly output: O },
    options: ActionVersionOptions<Infer<VI[L]>, InferInput<I>, Infer<VO[L]>, InferInput<O>> = {},
  ): ActionDefinition<Name, VI & Readonly<Record<N, I>>, VO & Readonly<Record<N, O>>, N> {
    const extend = (
      history: Versioned<string, string, Described, Versions, number>,
      schema: AnySchema,
      migration: Migration<unknown, unknown> | undefined,
      part: string,
    ) =>
      buildStep(`${this.name} (${part})`, history.steps, version, schema, {
        up: migration?.up === undefined ? undefined : (value) => migration.up?.(value),
        down: migration?.down === undefined ? undefined : (value) => migration.down?.(value),
        since: options.since,
      });

    const inputStep = extend(this.input, schemas.input, trust(options.input), "input");
    const outputStep = extend(this.output, schemas.output, trust(options.output), "output");
    return new ActionDefinition(
      this.name,
      this.meta,
      new Versioned("action.input", this.input.name, this.meta, [...this.input.steps, inputStep]),
      new Versioned("action.output", this.output.name, this.meta, [
        ...this.output.steps,
        outputStep,
      ]),
    );
  }
}

export function defineAction<const Name extends string>(
  name: Name,
  meta: Described = {},
): ActionDefinition<Name> {
  return new ActionDefinition(
    name,
    meta,
    new Versioned("action.input", `${name}#input`, meta),
    new Versioned("action.output", `${name}#output`, meta),
  );
}

export interface AnyAction {
  readonly kind: "action";
  readonly name: string;
  readonly meta: Described;
  readonly "~latest": number;
  readonly latest: number;
  readonly input: AnyVersioned;
  readonly output: AnyVersioned;
  since(version: number): string | undefined;
}

export type AnyEvent = AnyVersioned & { readonly kind: "event" };
export type Definition = AnyVersioned | AnyAction;

/** Kinds that clients address directly and that therefore take part in releases. */
export const RELEASED_KINDS: ReadonlySet<string> = new Set([
  "action",
  "event",
  "resource",
  "credential",
]);

export function isAction(definition: Definition): definition is AnyAction {
  return definition instanceof ActionDefinition;
}

export function isVersioned(definition: Definition): definition is AnyVersioned {
  return definition instanceof Versioned;
}

export function versionsOf(definition: Definition): number[] {
  const length = isAction(definition) ? definition.input.steps.length : definition.steps.length;
  return Array.from({ length }, (_, i) => i + 1);
}

/** Schemas making up one version of a definition, keyed by part. */
export function schemasAt(definition: Definition, version: number): Record<string, AnySchema> {
  if (isAction(definition)) {
    return { input: definition.input.at(version), output: definition.output.at(version) };
  }
  return { schema: definition.at(version) };
}

export type InputOf<A extends AnyAction, N extends number = A["~latest"]> = InferInput<
  A["input"]["~versions"][N]
>;
export type ParsedInputOf<A extends AnyAction, N extends number = A["~latest"]> = Infer<
  A["input"]["~versions"][N]
>;
export type OutputOf<A extends AnyAction, N extends number = A["~latest"]> = Infer<
  A["output"]["~versions"][N]
>;
export type OutputInputOf<A extends AnyAction, N extends number = A["~latest"]> = InferInput<
  A["output"]["~versions"][N]
>;
export type PayloadOf<E extends AnyVersioned, N extends number = E["~latest"]> = Infer<
  E["~versions"][N]
>;
export type PayloadInputOf<E extends AnyVersioned, N extends number = E["~latest"]> = InferInput<
  E["~versions"][N]
>;
export type { VersionOptions };
