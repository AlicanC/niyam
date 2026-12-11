import { type Def, type FieldDef, formatPath, isPlainObject, type Path, Schema } from "./schema.js";
import type { AnySchema } from "./schema.js";

export interface Problem {
  readonly path: string;
  readonly message: string;
}

export type Converter = (value: unknown) => unknown;

export type Derivation =
  | { readonly ok: true; readonly convert: Converter }
  | { readonly ok: false; readonly problems: readonly Problem[] };

const identity: Converter = (value) => value;

/**
 * Derives a function converting any valid `from` value into a valid `to` value, or
 * explains why that is impossible without a hand-written migration.
 *
 * Automatic conversions: fields added with a default or as optional, fields removed,
 * enum values added, constraints relaxed, `integer` to `number`, wrapping in
 * `nullable`, and refs to another version of the same named type (via its history).
 */
export function deriveConverter(from: AnySchema, to: AnySchema): Derivation {
  const problems: Problem[] = [];
  const convert = derive(from.def, to.def, [], problems);
  return problems.length === 0 ? { ok: true, convert } : { ok: false, problems };
}

function derive(from: Def, to: Def, path: Path, problems: Problem[]): Converter {
  const problem = (message: string): Converter => {
    problems.push({ path: formatPath(path), message });
    return identity;
  };
  const mismatch = (): Converter => problem(`type changed from ${from.kind} to ${to.kind}`);

  if (from.kind === "ref" && to.kind === "ref" && from.target.name === to.target.name) {
    const [a, b] = [from.target, to.target];
    const history = a.latest >= b.latest ? a : b;
    if (
      history.at(from.version) !== a.at(from.version) ||
      history.at(to.version) !== b.at(to.version)
    ) {
      return problem(`conflicting definitions named "${a.name}"`);
    }
    if (from.version === to.version) return identity;
    return (value) => history.convertUnchecked(value, from.version, to.version);
  }
  if (from.kind === "ref") return derive(from.target.at(from.version).def, to, path, problems);
  if (to.kind === "ref") return derive(from, to.target.at(to.version).def, path, problems);

  if (to.kind === "unknown") return identity;
  if (to.kind === "nullable") {
    if (from.kind !== "nullable") return derive(from, to.inner.def, path, problems);
    const inner = derive(from.inner.def, to.inner.def, path, problems);
    return (value) => (value === null ? null : inner(value));
  }
  if (from.kind === "nullable") return problem("value may be null, but the target is not nullable");
  if (from.kind === "literal") {
    return new Schema(to).safeParse(from.value).ok
      ? identity
      : problem(`${JSON.stringify(from.value)} is not accepted by the target`);
  }

  switch (to.kind) {
    case "string": {
      if (from.kind === "enum") {
        const target = new Schema(to);
        const rejected = from.values.filter((value) => !target.safeParse(value).ok);
        return rejected.length === 0
          ? identity
          : problem(`enum values not accepted: ${rejected.join(", ")}`);
      }
      if (from.kind !== "string") return mismatch();
      if ((to.minLength ?? 0) > (from.minLength ?? 0))
        problem(`minLength raised to ${to.minLength}`);
      if (to.maxLength !== undefined && (from.maxLength ?? Infinity) > to.maxLength) {
        problem(`maxLength lowered to ${to.maxLength}`);
      }
      if (to.format !== undefined && to.format !== from.format)
        problem(`format "${to.format}" added`);
      return identity;
    }
    case "number": {
      if (from.kind !== "number") return mismatch();
      if (to.integer === true && from.integer !== true) problem("number narrowed to integer");
      if (to.min !== undefined && (from.min ?? -Infinity) < to.min)
        problem(`min raised to ${to.min}`);
      if (to.max !== undefined && (from.max ?? Infinity) > to.max)
        problem(`max lowered to ${to.max}`);
      return identity;
    }
    case "boolean":
      return from.kind === "boolean" ? identity : mismatch();
    case "literal":
      return problem(`cannot narrow ${from.kind} to literal ${JSON.stringify(to.value)}`);
    case "enum": {
      if (from.kind !== "enum") return mismatch();
      const removed = from.values.filter((value) => !to.values.includes(value));
      return removed.length === 0
        ? identity
        : problem(`enum values removed: ${removed.join(", ")}`);
    }
    case "array": {
      if (from.kind !== "array") return mismatch();
      const items = derive(from.items.def, to.items.def, [...path, 0], problems);
      return items === identity
        ? identity
        : (value) => (Array.isArray(value) ? value.map(items) : value);
    }
    case "record": {
      if (from.kind !== "record") return mismatch();
      const values = derive(from.values.def, to.values.def, [...path, "*"], problems);
      if (values === identity) return identity;
      return (value) =>
        isPlainObject(value)
          ? Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, values(inner)]))
          : value;
    }
    case "object":
      return from.kind === "object"
        ? deriveObject(from.fields, to.fields, path, problems)
        : mismatch();
    case "entity-ref": {
      if (from.kind !== "entity-ref") return mismatch();
      for (const source of from.targets) {
        const target = to.targets.find((t) => t.name === source.name);
        if (target === undefined)
          problem(`may reference "${source.name}", which the target does not accept`);
        else if (target.identity !== source.identity)
          problem(`conflicting definitions named "${source.name}"`);
      }
      return identity;
    }
    case "union": {
      if (from.kind !== "union") return mismatch();
      if (from.discriminator !== to.discriminator) {
        return problem(
          `discriminator changed from "${from.discriminator}" to "${to.discriminator}"`,
        );
      }
      const converters = new Map<string, Converter>();
      for (const [tag, variant] of Object.entries(from.variants)) {
        const target = Object.hasOwn(to.variants, tag) ? to.variants[tag] : undefined;
        if (target === undefined) {
          problem(`variant "${tag}" removed`);
          continue;
        }
        converters.set(tag, derive(variant.def, target.def, path, problems));
      }
      const discriminator = to.discriminator;
      return (value) => {
        if (!isPlainObject(value)) return value;
        const tag = value[discriminator];
        const convert = typeof tag === "string" ? converters.get(tag) : undefined;
        if (convert === undefined) return value;
        const converted = convert(value);
        return isPlainObject(converted) ? { [discriminator]: tag, ...converted } : converted;
      };
    }
  }
}

interface FieldStep {
  readonly key: string;
  readonly target: FieldDef;
  readonly convert: Converter | undefined;
}

function deriveObject(
  from: Readonly<Record<string, FieldDef>>,
  to: Readonly<Record<string, FieldDef>>,
  path: Path,
  problems: Problem[],
): Converter {
  const steps: FieldStep[] = [];
  for (const [key, target] of Object.entries(to)) {
    const source = Object.hasOwn(from, key) ? from[key] : undefined;
    const fieldPath = [...path, key];
    if (source === undefined) {
      if (target.mode === "required") {
        problems.push({
          path: formatPath(fieldPath),
          message: "required field has no source; give it a default or write a migration",
        });
      }
      steps.push({ key, target, convert: undefined });
      continue;
    }
    if (source.mode === "optional" && target.mode === "required") {
      problems.push({
        path: formatPath(fieldPath),
        message: "optional field became required; give it a default or write a migration",
      });
    }
    steps.push({
      key,
      target,
      convert: derive(source.schema.def, target.schema.def, fieldPath, problems),
    });
  }

  return (value) => {
    if (!isPlainObject(value)) return value;
    const out: Record<string, unknown> = {};
    for (const { key, target, convert } of steps) {
      const raw = convert === undefined ? undefined : value[key];
      if (raw === undefined || convert === undefined) {
        if (target.mode === "default") out[key] = structuredClone(target.defaultValue);
        continue;
      }
      out[key] = convert(raw);
    }
    return out;
  };
}
