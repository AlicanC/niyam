/**
 * The serializable form of a schema. This is the contract shared with other
 * implementations (e.g. Rust), stored in lock files, and used for code generation.
 */
export type SchemaNode =
  | StringNode
  | NumberNode
  | { readonly kind: "boolean" }
  | { readonly kind: "literal"; readonly value: string | number | boolean }
  | { readonly kind: "enum"; readonly values: readonly string[] }
  | { readonly kind: "array"; readonly items: SchemaNode }
  | { readonly kind: "record"; readonly values: SchemaNode }
  | { readonly kind: "object"; readonly fields: Readonly<Record<string, FieldNode>> }
  | {
      readonly kind: "union";
      readonly discriminator: string;
      readonly variants: Readonly<Record<string, SchemaNode>>;
    }
  | { readonly kind: "nullable"; readonly inner: SchemaNode }
  | { readonly kind: "ref"; readonly name: string; readonly version: number }
  /** A reference to an entity by id: `{ kind, id }` where `kind` is one of `entities`. */
  | { readonly kind: "entity-ref"; readonly entities: readonly string[] }
  | { readonly kind: "unknown" };

export type StringFormat = "email" | "uri" | "uuid" | "date-time";

export interface StringNode {
  readonly kind: "string";
  readonly format?: StringFormat;
  readonly minLength?: number;
  readonly maxLength?: number;
}

export interface NumberNode {
  readonly kind: "number";
  readonly integer?: true;
  readonly min?: number;
  readonly max?: number;
}

export interface FieldNode {
  readonly schema: SchemaNode;
  readonly optional?: true;
  readonly default?: unknown;
}

/** JSON with object keys sorted, so equal values always serialize identically. */
export function canonicalJson(value: unknown): string {
  return JSON.stringify(sortKeys(value));
}

function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortKeys);
  if (typeof value === "object" && value !== null) {
    return Object.fromEntries(
      Object.entries(value)
        .toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([key, inner]) => [key, sortKeys(inner)]),
    );
  }
  return value;
}
