import { actor, defineAction, defineEvent, type Principal, type Schema } from "./index.js";

const postInput: Schema<{ gameId: string; body: string }> = {
  parse(input) {
    if (
      typeof input !== "object" ||
      input === null ||
      !("gameId" in input) ||
      !("body" in input) ||
      typeof input.gameId !== "string" ||
      typeof input.body !== "string"
    ) {
      throw new TypeError("invalid news post input");
    }
    return { gameId: input.gameId, body: input.body };
  },
};

describe("definitions", () => {
  it("defines actions with a literal name and a validating schema", () => {
    const publishNews = defineAction({ name: "news.publish", input: postInput });

    expect(publishNews.type).toBe("action");
    expect(publishNews.name).toBe("news.publish");
    expect(publishNews.input.parse({ gameId: "g1", body: "hi" })).toEqual({
      gameId: "g1",
      body: "hi",
    });
    expect(() => publishNews.input.parse({ gameId: 1 })).toThrow(TypeError);
  });

  it("defines events", () => {
    const published = defineEvent({ name: "news.published", payload: postInput });
    expect(published).toMatchObject({ type: "event", name: "news.published" });
  });

  it("models acting as an organization through an api key", () => {
    const principal: Principal = {
      actor: actor("org", "starnova"),
      via: [actor("user", "jc"), actor("api_key", "key_123")],
    };
    expect(principal.via[0]).toEqual({ kind: "user", id: "jc" });
  });
});
