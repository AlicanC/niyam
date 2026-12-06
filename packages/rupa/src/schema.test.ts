import { type Infer, type InferInput, r, SchemaError } from "./index.js";

describe("schemas", () => {
  const profile = r.object({
    name: r.string({ minLength: 1 }),
    age: r.integer({ min: 0 }).optional(),
    tags: r.array(r.string()).default([]),
    role: r.enum(["admin", "member"]),
  });

  it("parses, applies defaults and strips unknown fields", () => {
    expect(profile.parse({ name: "jc", role: "admin", extra: true })).toEqual({
      name: "jc",
      tags: [],
      role: "admin",
    });
  });

  it("reports every issue with its path", () => {
    const result = profile.safeParse({ name: "", age: 1.5, tags: [1], role: "owner" });
    expect(result.ok).toBe(false);
    expect(result.ok ? [] : result.issues.map((i) => i.path.join("."))).toEqual([
      "name",
      "age",
      "tags.0",
      "role",
    ]);
    expect(() => profile.parse(null)).toThrow(SchemaError);
  });

  it("infers parsed and input types", () => {
    const parsed: Infer<typeof profile> = { name: "jc", tags: [], role: "member" };
    const input: InferInput<typeof profile> = { name: "jc", role: "member" };
    // @ts-expect-error -- tags is required after parsing
    const missing: Infer<typeof profile> = { name: "jc", role: "member" };
    expect([parsed, input, missing]).toHaveLength(3);
  });

  it("parses discriminated unions", () => {
    const shape = r.union("type", {
      circle: r.object({ radius: r.number() }),
      square: r.object({ side: r.number() }),
    });
    const value: Infer<typeof shape> = shape.parse({ type: "circle", radius: 2 });
    expect(value).toEqual({ type: "circle", radius: 2 });
    expect(shape.safeParse({ type: "triangle" }).ok).toBe(false);
    expect(shape.safeParse({ type: "constructor" }).ok).toBe(false);
  });

  it("extends object schemas", () => {
    const base = r.object({ id: r.string() });
    const extended = base.extend({ name: r.string() });
    expect(extended.parse({ id: "1", name: "x" })).toEqual({ id: "1", name: "x" });
  });

  it("serializes to a portable node", () => {
    expect(
      r.object({ id: r.string({ format: "uuid" }), n: r.integer().default(1) }).toNode(),
    ).toEqual({
      kind: "object",
      fields: {
        id: { schema: { kind: "string", format: "uuid" } },
        n: { schema: { kind: "number", integer: true }, default: 1 },
      },
    });
  });
});
