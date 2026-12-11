import { type AnyVersioned, r, type RefInput, type RefValue, trust } from "@niyam/rupa";

import {
  type AnyAction,
  type AnyEvent,
  type AnyRelation,
  type Definition,
  type InputOf,
  type OutputInputOf,
  type OutputOf,
  type ParsedInputOf,
  type PayloadInputOf,
  type PayloadOf,
  isAction,
  isVersioned,
  RELEASED_KINDS,
  type ResourceMeta,
  versionsOf,
} from "./definitions.js";
import { DefinitionError, NotPermittedError, VersionUnavailableError } from "./errors.js";
import {
  type ActorRefValue,
  parsePrincipal,
  type PrincipalInput,
  type PrincipalValue,
} from "./model.js";
import { type Module, visibleDefinitions } from "./module.js";
import { type Edge, RelationStore } from "./relations.js";

type FromOf<R extends AnyRelation> = R["meta"]["from"];
type ToOf<R extends AnyRelation> = R["meta"]["to"];

/** Read access to relation edges, converted to the requested version of each relation. */
export interface RelationReader {
  /** The data of the edge `from -relation-> to`, or undefined when they are not related. */
  related<R extends AnyRelation, N extends number = R["~latest"]>(
    relation: R,
    from: RefInput<FromOf<R>>,
    to: RefInput<ToOf<R>>,
    options?: { readonly version?: N },
  ): PayloadOf<R, N> | undefined;
  /** Every edge of `relation` matching `query` (all edges when it is empty). */
  edges<R extends AnyRelation, N extends number = R["~latest"]>(
    relation: R,
    query?: { readonly from?: RefInput<FromOf<R>>; readonly to?: RefInput<ToOf<R>> },
    options?: { readonly version?: N },
  ): Edge<RefValue<FromOf<R>>, RefValue<ToOf<R>>, PayloadOf<R, N>>[];
}

export interface ActionContext extends RelationReader {
  readonly principal: PrincipalValue;
  /** Who the action is performed as. */
  readonly actor: ActorRefValue;
  /** The first human in the principal chain. */
  readonly initiator: ActorRefValue;
  /** Every human in the principal chain. */
  readonly initiators: readonly ActorRefValue[];
  /** Who the action's effects are shown as authored by. */
  readonly attributedTo: ActorRefValue;
  readonly now: Date;
  /** Records an event at its latest version; delivered only if the action succeeds. */
  emit<E extends AnyEvent>(event: E, payload: PayloadInputOf<E>): void;
  /**
   * Creates or replaces the edge `from -relation-> to` with `data` at the relation's latest
   * version. Applied only if the action succeeds; reads in the same action don't see it.
   */
  relate<R extends AnyRelation>(
    relation: R,
    from: RefInput<FromOf<R>>,
    to: RefInput<ToOf<R>>,
    data: PayloadInputOf<R>,
  ): void;
  /** Removes the edge `from -relation-> to`, if any, when the action succeeds. */
  unrelate<R extends AnyRelation>(
    relation: R,
    from: RefInput<FromOf<R>>,
    to: RefInput<ToOf<R>>,
  ): void;
}

export type ActionHandler<A extends AnyAction> = (
  input: ParsedInputOf<A>,
  context: ActionContext,
) => OutputInputOf<A> | Promise<OutputInputOf<A>>;

export interface HandlerRegistration {
  readonly action: AnyAction;
  readonly handle: (input: unknown, context: ActionContext) => unknown;
}

/** Implements `action` against its latest version. Older clients are converted automatically. */
export function handle<A extends AnyAction>(
  action: A,
  handler: ActionHandler<A>,
): HandlerRegistration {
  return { action, handle: trust<HandlerRegistration["handle"]>(handler) };
}

export interface Service {
  readonly module: Module;
  readonly handlers: readonly HandlerRegistration[];
}

export function defineService(service: Service): Service {
  const own = new Set(service.module.definitions.filter(isAction));
  for (const { action } of service.handlers) {
    if (!own.has(action)) {
      throw new DefinitionError(
        `${service.module.name}: handles ${action.name}, which it does not define`,
      );
    }
  }
  for (const action of own) {
    if (!service.handlers.some((h) => h.action === action)) {
      throw new DefinitionError(`${service.module.name}: ${action.name} has no handler`);
    }
  }
  return service;
}

export interface EventEnvelope<Payload = unknown> {
  readonly id: string;
  readonly name: string;
  /** The version `payload` is expressed in. */
  readonly version: number;
  readonly payload: Payload;
  readonly principal: PrincipalValue;
  readonly attributedTo: ActorRefValue;
  readonly initiators: readonly ActorRefValue[];
  readonly occurredAt: string;
}

/** Which versions a client speaks: a release, optionally overridden per definition. */
export interface VersionSelection {
  readonly release?: string;
  readonly pins?: Readonly<Record<string, number>>;
}

export interface AuthorizationRequest {
  readonly platform: Platform;
  readonly principal: PrincipalValue;
  readonly initiators: readonly ActorRefValue[];
  readonly action: AnyAction;
  readonly input: unknown;
}

export interface PlatformSpec {
  readonly name: string;
  /** Release labels, oldest first. A definition version joins a release via its `since`. */
  readonly releases: readonly string[];
  readonly services: readonly Service[];
  /** Throw (e.g. `NotPermittedError`) to reject a request. */
  readonly authorize?: (request: AuthorizationRequest) => void | Promise<void>;
  readonly clock?: () => Date;
  readonly ids?: () => string;
}

interface PerformBase {
  readonly principal: PrincipalInput;
  /** Attribute effects to the acting actor (default) or to the initiating human. */
  readonly attributeTo?: "actor" | "initiator";
}

type Subscriber = (envelope: EventEnvelope) => void;

/** A buffered relation write, already in storage orientation (see `#stored`). */
type EdgeWrite =
  | {
      readonly op: "set";
      readonly name: string;
      readonly from: Ref;
      readonly to: Ref;
      readonly version: number;
      readonly data: unknown;
    }
  | { readonly op: "delete"; readonly name: string; readonly from: Ref; readonly to: Ref };
type Ref = { readonly kind: string; readonly id: unknown };

export class Platform implements RelationReader {
  readonly name: string;
  readonly releases: readonly string[];
  readonly modules: readonly Module[];
  readonly definitions: ReadonlyMap<string, Definition>;

  readonly #spec: PlatformSpec;
  readonly #handlers = new Map<AnyAction, HandlerRegistration["handle"]>();
  readonly #releaseVersions = new Map<string, ReadonlyMap<string, number>>();
  readonly #log: EventEnvelope[] = [];
  readonly #subscribers = new Set<Subscriber>();
  readonly #relations = new RelationStore();
  #nextId = 1;

  constructor(spec: PlatformSpec) {
    this.#spec = spec;
    this.name = spec.name;
    this.releases = spec.releases;

    const root: Module = {
      name: spec.name,
      imports: spec.services.map((s) => s.module),
      definitions: [],
    };
    this.definitions = visibleDefinitions(root);
    this.modules = collectModules(root).filter((m) => m !== root);

    for (const service of spec.services) {
      for (const { action, handle: fn } of service.handlers) this.#handlers.set(action, fn);
    }
    this.#validateReleases();
  }

  /** The version of every released definition in `release`. */
  release(release: string): ReadonlyMap<string, number> {
    const cached = this.#releaseVersions.get(release);
    if (cached !== undefined) return cached;
    const index = this.releases.indexOf(release);
    if (index === -1) throw new VersionUnavailableError(`${this.name} has no release "${release}"`);

    const versions = new Map<string, number>();
    for (const definition of this.definitions.values()) {
      if (!RELEASED_KINDS.has(definition.kind)) continue;
      for (const version of versionsOf(definition)) {
        const since = definition.since(version);
        if (since !== undefined && this.releases.indexOf(since) <= index)
          versions.set(definition.name, version);
      }
    }
    this.#releaseVersions.set(release, versions);
    return versions;
  }

  /** The version of `definition` that `selection` speaks; latest when nothing is selected. */
  resolveVersion(definition: Definition, selection: VersionSelection = {}): number {
    const pinned = selection.pins?.[definition.name];
    if (pinned !== undefined) {
      if (!versionsOf(definition).includes(pinned)) {
        throw new VersionUnavailableError(`${definition.name} has no version ${pinned}`);
      }
      return pinned;
    }
    if (selection.release === undefined) return definition.latest;
    const version = this.release(selection.release).get(definition.name);
    if (version === undefined) {
      throw new VersionUnavailableError(
        `${definition.name} is not available in release ${selection.release}`,
      );
    }
    return version;
  }

  /** Performs an action as a specific version of it (latest by default). */
  perform<A extends AnyAction, N extends number = A["~latest"]>(
    action: A,
    input: InputOf<A, N>,
    options: PerformBase & { readonly version?: N; readonly selection?: never },
  ): Promise<OutputOf<A, N>>;
  /** Performs an action in whatever version `selection` resolves to. */
  perform(
    action: AnyAction,
    input: unknown,
    options: PerformBase & { readonly selection: VersionSelection; readonly version?: never },
  ): Promise<unknown>;
  async perform(
    action: AnyAction,
    input: unknown,
    options: PerformBase & { readonly version?: number; readonly selection?: VersionSelection },
  ): Promise<unknown> {
    const handler = this.#handlers.get(action);
    if (handler === undefined)
      throw new DefinitionError(`${this.name}: no handler for ${action.name}`);

    const version = options.version ?? this.resolveVersion(action, options.selection ?? {});
    const latest = action.latest;
    const principal = parsePrincipal(options.principal);
    this.#validatePrincipal(principal);
    const initiators = [...principal.via, principal.actor].filter((ref) => this.#isHuman(ref));
    const [initiator] = initiators;
    if (initiator === undefined)
      throw new NotPermittedError("action cannot be traced back to a human");

    const latestInput = action.input.convert(input, version, latest);
    await this.#spec.authorize?.({
      platform: this,
      principal,
      initiators,
      action,
      input: latestInput,
    });

    const pending: EventEnvelope[] = [];
    const writes: EdgeWrite[] = [];
    const now = this.#spec.clock?.() ?? new Date();
    const attributedTo = options.attributeTo === "initiator" ? initiator : principal.actor;
    const context: ActionContext = {
      principal,
      actor: principal.actor,
      initiator,
      initiators,
      attributedTo,
      now,
      related: (relation, from, to, opts) => this.related(relation, from, to, opts),
      edges: (relation, query, opts) => this.edges(relation, query, opts),
      relate: (relation, from, to, data) => {
        writes.push({
          op: "set",
          ...this.#stored(relation, from, to),
          version: relation.latest,
          data: relation.at(relation.latest).parse(data),
        });
      },
      unrelate: (relation, from, to) => {
        writes.push({ op: "delete", ...this.#stored(relation, from, to) });
      },
      emit: (event, payload) => {
        const registered = this.definitions.get(event.name);
        if (registered !== event)
          throw new DefinitionError(`${this.name}: unknown event ${event.name}`);
        pending.push({
          id: this.#spec.ids?.() ?? `evt_${this.#nextId++}`,
          name: event.name,
          version: event.latest,
          payload: event.at(event.latest).parse(payload),
          principal,
          attributedTo,
          initiators,
          occurredAt: now.toISOString(),
        });
      },
    };

    const output = action.output.at(latest).parse(await handler(latestInput, context));
    for (const write of writes) {
      if (write.op === "delete") this.#relations.delete(write.name, write.from, write.to);
      else {
        const { name, from, to, version: edgeVersion, data } = write;
        this.#relations.set(name, { from, to, version: edgeVersion, data });
      }
    }
    for (const envelope of pending) this.#publish(envelope);
    return action.output.convertUnchecked(output, latest, version);
  }

  related<R extends AnyRelation, N extends number = R["~latest"]>(
    relation: R,
    from: RefInput<FromOf<R>>,
    to: RefInput<ToOf<R>>,
    options: { readonly version?: N } = {},
  ): PayloadOf<R, N> | undefined {
    const stored = this.#stored(relation, from, to);
    const edge = this.#relations.get(stored.name, stored.from, stored.to);
    if (edge === undefined) return undefined;
    const version = options.version ?? relation.latest;
    return trust<PayloadOf<R, N>>(relation.convertUnchecked(edge.data, edge.version, version));
  }

  edges<R extends AnyRelation, N extends number = R["~latest"]>(
    relation: R,
    query: { readonly from?: RefInput<FromOf<R>>; readonly to?: RefInput<ToOf<R>> } = {},
    options: { readonly version?: N } = {},
  ): Edge<RefValue<FromOf<R>>, RefValue<ToOf<R>>, PayloadOf<R, N>>[] {
    this.#requireRelation(relation);
    const version = options.version ?? relation.latest;
    const from = query.from === undefined ? undefined : r.ref(relation.meta.from).parse(query.from);
    const to = query.to === undefined ? undefined : r.ref(relation.meta.to).parse(query.to);
    const forward = relation.meta.inverseOf;
    const stored =
      forward === undefined
        ? this.#relations.list(relation.name, { ...(from && { from }), ...(to && { to }) })
        : this.#relations.list(forward.name, {
            ...(to && { from: to }),
            ...(from && { to: from }),
          });
    return stored.map((edge) =>
      trust<Edge<RefValue<FromOf<R>>, RefValue<ToOf<R>>, PayloadOf<R, N>>>({
        relation: relation.name,
        from: forward === undefined ? edge.from : edge.to,
        to: forward === undefined ? edge.to : edge.from,
        version,
        data: relation.convertUnchecked(edge.data, edge.version, version),
      }),
    );
  }

  #requireRelation(relation: AnyRelation): void {
    if (this.definitions.get(relation.name) !== relation) {
      throw new DefinitionError(`${this.name}: unknown relation ${relation.name}`);
    }
  }

  /** Validated endpoints in storage orientation: an inverse's edges live under its forward relation. */
  #stored(relation: AnyRelation, from: unknown, to: unknown): { name: string; from: Ref; to: Ref } {
    this.#requireRelation(relation);
    const ends = {
      from: r.ref(relation.meta.from).parse(from),
      to: r.ref(relation.meta.to).parse(to),
    };
    const forward = relation.meta.inverseOf;
    return forward === undefined
      ? { name: relation.name, ...ends }
      : { name: forward.name, from: ends.to, to: ends.from };
  }

  /** Every actor in the chain must be a known actor kind with a valid id; likewise the credential. */
  #validatePrincipal(principal: PrincipalValue): void {
    for (const ref of [...principal.via, principal.actor]) {
      const definition = this.definitions.get(ref.kind);
      if (
        definition === undefined ||
        !isVersioned(definition) ||
        trust<ResourceMeta>(definition.meta).actor === undefined
      ) {
        throw new NotPermittedError(`"${ref.kind}" is not an actor kind`);
      }
      definition.identity?.parse(ref.id);
    }
    if (principal.credential !== undefined) {
      const definition = this.definitions.get(principal.credential.kind);
      if (
        definition === undefined ||
        !isVersioned(definition) ||
        definition.kind !== "credential"
      ) {
        throw new NotPermittedError(`"${principal.credential.kind}" is not a credential kind`);
      }
      definition.identity?.parse(principal.credential.id);
    }
  }

  /** Subscribes to one event, delivered in `version` (latest by default). */
  on<E extends AnyEvent, N extends number = E["~latest"]>(
    event: E,
    handler: (payload: PayloadOf<E, N>, envelope: EventEnvelope<PayloadOf<E, N>>) => void,
    options: { readonly version?: N } = {},
  ): () => void {
    const version = options.version ?? event.latest;
    event.at(version);
    return this.#subscribe((envelope) => {
      if (envelope.name !== event.name) return;
      const converted = this.#convertEnvelope(event, envelope, version);
      handler(trust<PayloadOf<E, N>>(converted.payload), trust(converted));
    });
  }

  /**
   * Subscribes to every event, delivered in the versions `selection` speaks. Events
   * that don't exist in the selected release are not delivered.
   */
  subscribe(selection: VersionSelection, handler: (envelope: EventEnvelope) => void): () => void {
    return this.#subscribe((envelope) => {
      const converted = this.#convertForSelection(envelope, selection);
      if (converted !== undefined) handler(converted);
    });
  }

  /** The event log, in the versions `selection` speaks (as recorded when omitted). */
  events(selection?: VersionSelection): EventEnvelope[] {
    if (selection === undefined) return [...this.#log];
    return this.#log.flatMap((envelope) => this.#convertForSelection(envelope, selection) ?? []);
  }

  #subscribe(subscriber: Subscriber): () => void {
    this.#subscribers.add(subscriber);
    return () => this.#subscribers.delete(subscriber);
  }

  #publish(envelope: EventEnvelope): void {
    this.#log.push(envelope);
    for (const subscriber of this.#subscribers) subscriber(envelope);
  }

  #convertForSelection(
    envelope: EventEnvelope,
    selection: VersionSelection,
  ): EventEnvelope | undefined {
    const event = this.definitions.get(envelope.name);
    if (event === undefined || !isVersioned(event) || event.kind !== "event") return undefined;
    let version: number;
    try {
      version = this.resolveVersion(event, selection);
    } catch (error) {
      if (error instanceof VersionUnavailableError) return undefined;
      throw error;
    }
    return this.#convertEnvelope(event, envelope, version);
  }

  #convertEnvelope(event: AnyVersioned, envelope: EventEnvelope, version: number): EventEnvelope {
    if (envelope.version === version) return envelope;
    return {
      ...envelope,
      version,
      payload: event.convertUnchecked(envelope.payload, envelope.version, version),
    };
  }

  #isHuman(ref: ActorRefValue): boolean {
    const definition = this.definitions.get(ref.kind);
    if (definition === undefined || !isVersioned(definition) || definition.kind !== "resource")
      return false;
    return trust<ResourceMeta>(definition.meta).actor?.human === true;
  }

  #validateReleases(): void {
    const seen = new Set<string>();
    for (const release of this.releases) {
      if (seen.has(release))
        throw new DefinitionError(`${this.name}: duplicate release "${release}"`);
      seen.add(release);
    }
    for (const definition of this.definitions.values()) {
      if (!RELEASED_KINDS.has(definition.kind)) continue;
      let previous = -1;
      for (const version of versionsOf(definition)) {
        const since = definition.since(version);
        if (since === undefined) continue;
        const index = this.releases.indexOf(since);
        if (index === -1) {
          throw new DefinitionError(
            `${definition.name} v${version} is released in unknown release "${since}"`,
          );
        }
        if (index < previous) {
          throw new DefinitionError(
            `${definition.name} v${version} is released before an earlier version`,
          );
        }
        previous = index;
      }
    }
  }
}

function collectModules(root: Module): Module[] {
  const seen = new Set<Module>();
  const visit = (module: Module): void => {
    if (seen.has(module)) return;
    seen.add(module);
    module.imports.forEach(visit);
  };
  visit(root);
  return [...seen];
}

export function definePlatform(spec: PlatformSpec): Platform {
  return new Platform(spec);
}
