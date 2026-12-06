import {
  type AnySchema,
  canonicalJson,
  collectReferences,
  type EntityTarget,
  type SchemaNode,
  trust,
} from "@niyam/rupa";

import {
  isVersioned,
  RELEASED_KINDS,
  type RelationMeta,
  schemasAt,
  versionsOf,
} from "./definitions.js";
import type { Platform } from "./platform.js";

export interface LockedDefinition {
  readonly kind: string;
  /** An entity's id schema; it never changes. */
  readonly id?: SchemaNode;
  /** A relation's endpoints, by entity name. */
  readonly from?: string;
  readonly to?: string;
  /** For an inverse relation, the relation it reverses. */
  readonly inverseOf?: string;
  readonly versions: Readonly<Record<string, Readonly<Record<string, SchemaNode | string>>>>;
}

/**
 * The published surface of a platform: every released definition version, every type
 * version those reference, and what each release contains. Once recorded, none of it
 * may change; new versions and releases may only be added.
 */
export interface Lock {
  readonly platform: string;
  readonly releases: Readonly<Record<string, Readonly<Record<string, number>>>>;
  readonly definitions: Readonly<Record<string, LockedDefinition>>;
}

export function createLock(platform: Platform): Lock {
  const definitions: Record<
    string,
    {
      kind: string;
      id?: SchemaNode;
      from?: string;
      to?: string;
      inverseOf?: string;
      versions: Record<string, Record<string, SchemaNode | string>>;
    }
  > = {};
  const entities = new Map<string, EntityTarget>();
  const record = (
    name: string,
    kind: string,
    version: number,
    entry: Record<string, SchemaNode | string>,
  ) => {
    definitions[name] ??= { kind, versions: {} };
    definitions[name].versions[String(version)] = entry;
  };

  const pendingRefs: AnySchema[] = [];
  for (const definition of platform.definitions.values()) {
    if (!RELEASED_KINDS.has(definition.kind)) continue;
    for (const version of versionsOf(definition)) {
      const since = definition.since(version);
      if (since === undefined) continue;
      const schemas = schemasAt(definition, version);
      const entry: Record<string, SchemaNode | string> = { since };
      for (const [part, schema] of Object.entries(schemas)) {
        entry[part] = schema.toNode();
        pendingRefs.push(schema);
      }
      record(definition.name, definition.kind, version, entry);
    }
  }

  const visited = new Set<string>();
  while (pendingRefs.length > 0) {
    const schema = pendingRefs.pop();
    if (schema === undefined) break;
    const references = collectReferences(schema);
    for (const entity of references.entities) entities.set(entity.name, entity);
    for (const { target, version } of references.versions) {
      const key = `${target.name}@${version}`;
      if (visited.has(key)) continue;
      visited.add(key);
      const typeSchema = target.at(version);
      const known = platform.definitions.get(target.name);
      record(
        target.name,
        known !== undefined && isVersioned(known) ? known.kind : "type",
        version,
        {
          schema: typeSchema.toNode(),
        },
      );
      pendingRefs.push(typeSchema);
    }
  }

  // Identity and endpoints: fixed for good once anything released depends on them.
  for (const definition of platform.definitions.values()) {
    if (!isVersioned(definition)) continue;
    const locked = definitions[definition.name];
    if (locked === undefined) continue;
    if (definition.kind === "relation") {
      const { from, to, inverseOf } = trust<RelationMeta>(definition.meta);
      locked.from = from.name;
      locked.to = to.name;
      if (inverseOf !== undefined) locked.inverseOf = inverseOf.name;
      entities.set(from.name, from).set(to.name, to);
    }
    if (definition.identity !== undefined) {
      entities.set(definition.name, { name: definition.name, identity: definition.identity });
    }
  }
  for (const entity of entities.values()) {
    const known = platform.definitions.get(entity.name);
    const locked = (definitions[entity.name] ??= { kind: known?.kind ?? "entity", versions: {} });
    locked.id = entity.identity.toNode();
  }

  const releases: Record<string, Record<string, number>> = {};
  for (const release of platform.releases) {
    releases[release] = Object.fromEntries(
      [...platform.release(release)].toSorted(([a], [b]) => (a < b ? -1 : 1)),
    );
  }

  return { platform: platform.name, releases, definitions: sortRecord(definitions) };
}

export interface LockComparison {
  /** Published history that changed or disappeared. These break existing clients. */
  readonly violations: readonly string[];
  /** New versions or releases that would be recorded by updating the lock. */
  readonly additions: readonly string[];
}

export function compareLock(previous: Lock, current: Lock): LockComparison {
  const violations: string[] = [];
  const additions: string[] = [];

  for (const [name, definition] of Object.entries(previous.definitions)) {
    for (const field of ["id", "from", "to", "inverseOf"] as const) {
      const before = definition[field];
      const now = current.definitions[name]?.[field];
      if (before !== undefined && canonicalJson(before) !== canonicalJson(now)) {
        violations.push(`${name} ${field} was changed`);
      }
    }
    for (const [version, entry] of Object.entries(definition.versions)) {
      const now = current.definitions[name]?.versions[version];
      if (now === undefined) violations.push(`${name} v${version} was removed`);
      else if (canonicalJson(now) !== canonicalJson(entry))
        violations.push(`${name} v${version} was changed`);
    }
  }
  for (const [name, definition] of Object.entries(current.definitions)) {
    for (const field of ["id", "from", "to", "inverseOf"] as const) {
      if (definition[field] !== undefined && previous.definitions[name]?.[field] === undefined) {
        additions.push(`${name} ${field}`);
      }
    }
    for (const version of Object.keys(definition.versions)) {
      if (previous.definitions[name]?.versions[version] === undefined)
        additions.push(`${name} v${version}`);
    }
  }
  for (const [release, versions] of Object.entries(previous.releases)) {
    const now = current.releases[release];
    if (now === undefined) violations.push(`release ${release} was removed`);
    else if (canonicalJson(now) !== canonicalJson(versions))
      violations.push(`release ${release} was changed`);
  }
  for (const release of Object.keys(current.releases)) {
    if (previous.releases[release] === undefined) additions.push(`release ${release}`);
  }
  return { violations, additions };
}

function sortRecord<T>(record: Record<string, T>): Record<string, T> {
  return Object.fromEntries(Object.entries(record).toSorted(([a], [b]) => (a < b ? -1 : 1)));
}
