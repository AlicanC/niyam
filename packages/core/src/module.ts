import { collectRefs } from "@niyam/rupa";

import { type Definition, isVersioned, schemasAt, versionsOf } from "./definitions.js";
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

  for (const definition of module.definitions) {
    for (const version of versionsOf(definition)) {
      for (const schema of Object.values(schemasAt(definition, version))) {
        for (const ref of collectRefs(schema)) {
          const target = visible.get(ref.target.name);
          if (target === undefined) {
            throw new DefinitionError(
              `${module.name}: ${definition.name} v${version} references ${ref.target.name} v${ref.version}, ` +
                `which is neither defined in this module nor imported`,
            );
          }
          if (!isVersioned(target) || target.at(ref.version) !== ref.target.at(ref.version)) {
            throw new DefinitionError(
              `${module.name}: ${definition.name} v${version} references a different "${ref.target.name}" than the one in scope`,
            );
          }
        }
      }
    }
  }
  return module;
}
