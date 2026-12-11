import { collectReferences, type EntityTarget, trust } from "@niyam/rupa";

import {
  type Definition,
  isVersioned,
  type RelationMeta,
  schemasAt,
  versionsOf,
} from "./definitions.js";
import { DefinitionError } from "./errors.js";

/** A named group of definitions that may build on the definitions of other modules. */
export interface Module {
  readonly name: string;
  readonly imports: readonly Module[];
  readonly definitions: readonly Definition[];
}

/** Every definition visible from `module`: its own and everything it imports, transitively. */
export function visibleDefinitions(module: Module): Map<string, Definition> {
  const visible = new Map<string, Definition>();
  const seen = new Set<Module>();
  const visit = (current: Module): void => {
    if (seen.has(current)) return;
    seen.add(current);
    for (const imported of current.imports) visit(imported);
    for (const definition of current.definitions) {
      const existing = visible.get(definition.name);
      if (existing !== undefined && existing !== definition) {
        throw new DefinitionError(
          `${module.name}: two different definitions are named "${definition.name}"`,
        );
      }
      visible.set(definition.name, definition);
    }
  };
  visit(module);
  return visible;
}

/**
 * Groups definitions into a module. Every type a definition references must come from
 * this module or one it imports, so a service can only build on what it depends on.
 */
export function defineModule(spec: {
  readonly name: string;
  readonly imports?: readonly Module[];
  readonly definitions: readonly Definition[];
}): Module {
  const module: Module = {
    name: spec.name,
    imports: spec.imports ?? [],
    definitions: spec.definitions,
  };
  const visible = visibleDefinitions(module);
  const fail = (message: string): never => {
    throw new DefinitionError(`${module.name}: ${message}`);
  };
  const requireEntity = (where: string, entity: EntityTarget): void => {
    const target = visible.get(entity.name);
    if (target === undefined) {
      fail(
        `${where} references entity ${entity.name}, which is neither defined in this module nor imported`,
      );
    } else if (!isVersioned(target) || target.identity !== entity.identity) {
      fail(`${where} references a different "${entity.name}" than the one in scope`);
    }
  };

  for (const definition of module.definitions) {
    if (isVersioned(definition) && definition.kind === "relation") {
      const { from, to, inverseOf } = trust<RelationMeta>(definition.meta);
      requireEntity(`${definition.name} (from)`, from);
      requireEntity(`${definition.name} (to)`, to);
      if (inverseOf !== undefined && visible.get(inverseOf.name) !== inverseOf) {
        fail(`${definition.name} inverts ${inverseOf.name}, which is not in scope`);
      }
    }
    for (const version of versionsOf(definition)) {
      const where = `${definition.name} v${version}`;
      for (const schema of Object.values(schemasAt(definition, version))) {
        const { versions, entities } = collectReferences(schema);
        for (const ref of versions) {
          const target = visible.get(ref.target.name);
          if (target === undefined) {
            fail(
              `${where} references ${ref.target.name} v${ref.version}, which is neither defined in this module nor imported`,
            );
          } else if (
            !isVersioned(target) ||
            target.at(ref.version) !== ref.target.at(ref.version)
          ) {
            fail(`${where} references a different "${ref.target.name}" than the one in scope`);
          }
        }
        for (const entity of entities) requireEntity(where, entity);
      }
    }
  }
  return module;
}
