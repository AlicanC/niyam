import { type AnySchema, type Converter, deriveConverter, r } from "./index.js";

function converter(from: AnySchema, to: AnySchema): Converter {
  const result = deriveConverter(from, to);
  if (!result.ok) throw new Error(result.problems.map((p) => p.message).join("; "));
  return result.convert;
}

function problems(
  from: Parameters<typeof deriveConverter>[0],
  to: Parameters<typeof deriveConverter>[1],
) {
  const result = deriveConverter(from, to);
  return result.ok ? [] : result.problems.map((p) => `${p.path}: ${p.message}`);
}

describe("deriveConverter", () => {
  const v1 = r.object({ title: r.string(), status: r.enum(["draft", "live"]) });

  it("adds defaulted and optional fields, drops removed ones", () => {
    const v2 = r.object({
      title: r.string(),
      tags: r.array(r.string()).default([]),
      summary: r.string().optional(),
    });
    expect(converter(v1, v2)({ title: "a", status: "live" })).toEqual({ title: "a", tags: [] });
  });

  it("rejects a required field without a source", () => {
    const v2 = r.object({ title: r.string(), body: r.string() });
    expect(problems(v1, v2)).toEqual([
      "$.body: required field has no source; give it a default or write a migration",
    ]);
  });

  it("allows widening enums but not narrowing them", () => {
    const wider = r.object({ title: r.string(), status: r.enum(["draft", "live", "archived"]) });
    expect(problems(v1, wider)).toEqual([]);
    expect(problems(wider, v1)).toEqual(["$.status: enum values removed: archived"]);
  });

  it("rejects type changes and tightened constraints", () => {
    expect(problems(r.string(), r.number())).toEqual(["$: type changed from string to number"]);
    expect(problems(r.number(), r.integer())).toEqual(["$: number narrowed to integer"]);
    expect(problems(r.string(), r.string({ maxLength: 10 }))).toEqual([
      "$: maxLength lowered to 10",
    ]);
    expect(problems(r.nullable(r.string()), r.string())).toEqual([
      "$: value may be null, but the target is not nullable",
    ]);
  });

  it("converts nested arrays and unions", () => {
    const from = r.array(r.union("t", { a: r.object({ x: r.number() }) }));
    const to = r.array(
      r.union("t", { a: r.object({ x: r.number(), y: r.number().default(0) }), b: r.object({}) }),
    );
    expect(converter(from, to)([{ t: "a", x: 1 }])).toEqual([{ t: "a", x: 1, y: 0 }]);
    expect(problems(to, from)).toEqual(['$[0]: variant "b" removed']);
  });
});
