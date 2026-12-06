import { deriveConverter, entity, type Infer, r, versioned } from "./index.js";

const User = entity("User", { id: r.string({ minLength: 2 }) }).version(
  1,
  r.object({ name: r.string() }),
);
const Team = entity("Team", { id: r.integer({ min: 1 }) }).version(1, r.object({}));

describe("entities", () => {
  it("validates references with the entity's id schema", () => {
    const ref = User.ref();
    expect(ref.parse({ kind: "User", id: "jc" })).toEqual({ kind: "User", id: "jc" });
    expect(ref.safeParse({ kind: "User", id: "j" }).ok).toBe(false);
    expect(ref.safeParse({ kind: "Team", id: "jc" }).ok).toBe(false);
  });

  it("types references by kind and id", () => {
    const either = r.ref(User, Team);
    const value: Infer<typeof either> = either.parse({ kind: "Team", id: 7 });
    expect(value).toEqual({ kind: "Team", id: 7 });
    // @ts-expect-error -- a Team id is a number
    const wrong: Infer<typeof either> = { kind: "Team", id: "7" };
    expect(wrong.kind).toBe("Team");
    expect(User.refTo("jc")).toEqual({ kind: "User", id: "jc" });
    expect(() => User.refTo("j")).toThrow(/at least 2 characters/);
  });

  it("keeps the id outside the versioned state", () => {
    const v2 = User.version(2, r.object({ name: r.string(), bio: r.string().default("") }));
    expect(v2.identity).toBe(User.identity);
    expect(v2.ref().parse({ kind: "User", id: "jc" })).toEqual({ kind: "User", id: "jc" });
  });

  it("serializes references by entity name", () => {
    expect(r.object({ owner: r.ref(User, Team) }).toNode()).toEqual({
      kind: "object",
      fields: { owner: { schema: { kind: "entity-ref", entities: ["User", "Team"] } } },
    });
  });

  it("only lets references widen", () => {
    const narrow = r.ref(User);
    const wide = r.ref(User, Team);
    expect(deriveConverter(narrow, wide).ok).toBe(true);
    const narrowing = deriveConverter(wide, narrow);
    expect(narrowing.ok ? [] : narrowing.problems.map((p) => p.message)).toEqual([
      'may reference "Team", which the target does not accept',
    ]);
  });

  it("does not give plain types references", () => {
    const Money = versioned("Money").version(1, r.integer());
    // @ts-expect-error -- Money has no identity
    expect(() => Money.ref()).toThrow(/"Money" is not an entity/);
    expect(Money.identity).toBeUndefined();
  });
});
