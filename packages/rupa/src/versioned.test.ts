import { IncompatibleVersionError, type Infer, r, trust, versioned } from "./index.js";

const Money = versioned("Money")
  .version(1, r.object({ cents: r.integer({ min: 0 }), currency: r.string() }))
  .version(2, r.object({ amount: r.string(), currency: r.enum(["USD", "EUR"]) }), {
    up: ({ cents, currency }) => ({
      amount: (cents / 100).toFixed(2),
      currency: currency === "EUR" ? ("EUR" as const) : ("USD" as const),
    }),
    down: ({ amount, currency }) => ({ cents: Math.round(Number(amount) * 100), currency }),
  });

const defineRenamedPost = () =>
  versioned("Post")
    .version(1, r.object({ body: r.string() }))
    .version(2, r.object({ content: r.string() }));

describe("versioned", () => {
  it("converts with explicit migrations in both directions", () => {
    expect(Money.convert({ cents: 1999, currency: "EUR" }, 1, 2)).toEqual({
      amount: "19.99",
      currency: "EUR",
    });
    expect(Money.convert({ amount: "5.00", currency: "USD" }, 2, 1)).toEqual({
      cents: 500,
      currency: "USD",
    });
  });

  it("fails at definition time when a change needs a migration", () => {
    expect(defineRenamedPost).toThrow(IncompatibleVersionError);
    expect(defineRenamedPost).toThrow(/v1 -> v2 \$\.content: required field has no source/);
    expect(defineRenamedPost).toThrow(/v2 -> v1 \$\.body: required field has no source/);
  });

  it("only requires the direction that cannot be derived", () => {
    const Post = versioned("Post")
      .version(1, r.object({ body: r.string() }))
      .version(2, r.object({ body: r.string(), tags: r.array(r.string()) }), {
        up: (post) => ({ ...post, tags: [] }),
      });
    expect(Post.steps[1]).toMatchObject({ upMode: "explicit", downMode: "auto" });
    expect(Post.convert({ body: "x", tags: ["a"] }, 2, 1)).toEqual({ body: "x" });
  });

  it("propagates type migrations through refs automatically", () => {
    const Order = versioned("Order")
      .version(1, r.object({ id: r.string(), total: Money.v(1) }))
      .version(2, r.object({ id: r.string(), total: Money.v(2) }));

    expect(Order.steps[1]).toMatchObject({ upMode: "auto", downMode: "auto" });
    const v2: Infer<ReturnType<typeof Order.v<2>>> = trust<{
      id: string;
      total: { amount: string; currency: "USD" | "EUR" };
    }>(Order.convert({ id: "o1", total: { cents: 250, currency: "USD" } }, 1, 2));
    expect(v2).toEqual({ id: "o1", total: { amount: "2.50", currency: "USD" } });
  });

  it("validates explicit migration output", () => {
    const Bad = versioned("Bad")
      .version(1, r.object({ n: r.number() }))
      .version(2, r.object({ s: r.string() }), {
        up: () => trust<{ s: string }>({ s: 1 }),
        down: () => ({ n: 1 }),
      });
    expect(() => Bad.convert({ n: 1 }, 1, 2)).toThrow(/expected string/);
  });

  it("enforces sequential versions and release order", () => {
    const one = versioned("X").version(1, r.string(), { since: "2026-02" });
    expect(() => one.version(trust<2>(3), r.string())).toThrow(/expected version 2/);
    expect(() => one.version(2, r.string(), { since: "2026-01" })).toThrow(/released .* before/);
    const draft = versioned("Y").version(1, r.string());
    expect(() => draft.version(2, r.string(), { since: "2026-01" })).toThrow(/is a draft/);
  });
});
