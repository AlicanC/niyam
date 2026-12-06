import { actor, defineAction, defineEvent, type Schema } from "@niyam/core";

import { NotPermittedError, Platform } from "./support/platform.js";

interface NewsPost {
  gameId: string;
  title: string;
}

const newsPost: Schema<NewsPost> = {
  parse(input) {
    if (
      typeof input !== "object" ||
      input === null ||
      !("gameId" in input) ||
      !("title" in input) ||
      typeof input.gameId !== "string" ||
      typeof input.title !== "string" ||
      input.title.length === 0
    ) {
      throw new TypeError("invalid news post");
    }
    return { gameId: input.gameId, title: input.title };
  },
};

const publishNews = defineAction({ name: "news.publish", input: newsPost });
const newsPublished = defineEvent({ name: "news.published", payload: newsPost });
const effect = { event: newsPublished, toPayload: (post: NewsPost) => post };

const jc = actor("user", "jc");
const mallory = actor("user", "mallory");
const starnova = actor("org", "starnova");
const post = { gameId: "game_1", title: "Patch 1.2 is live" };

describe("news feed", () => {
  let platform: Platform;

  beforeEach(() => {
    platform = new Platform();
    platform.addMember(starnova, jc);
  });

  it("a user posts a news update as themselves", () => {
    const event = platform.perform({ actor: jc, via: [] }, publishNews, post, effect);

    expect(event).toEqual({
      name: "news.published",
      payload: post,
      actor: jc,
      attributedTo: jc,
      users: [jc],
    });
  });

  it("a user posts a news update as an organization they belong to", () => {
    const event = platform.perform({ actor: starnova, via: [jc] }, publishNews, post, effect);

    expect(event.actor).toEqual(starnova);
    expect(event.attributedTo).toEqual(starnova);
    // Acting as the org never hides the human behind it.
    expect(event.users).toEqual([jc]);
  });

  it("a user acts as the organization but attributes the post to themselves", () => {
    const event = platform.perform({ actor: starnova, via: [jc] }, publishNews, post, effect, {
      attributeTo: "user",
    });

    expect(event.actor).toEqual(starnova);
    expect(event.attributedTo).toEqual(jc);
  });

  it("an org api key still traces back to the user who created it", () => {
    const key = actor("api_key", "key_123");
    const event = platform.perform({ actor: starnova, via: [jc, key] }, publishNews, post, effect);

    expect(event.users).toEqual([jc]);
  });

  it("rejects acting as an organization the user does not belong to", () => {
    expect(() =>
      platform.perform({ actor: starnova, via: [mallory] }, publishNews, post, effect),
    ).toThrow(NotPermittedError);
    expect(platform.events).toHaveLength(0);
  });

  it("rejects invalid input before anything is emitted", () => {
    expect(() =>
      platform.perform({ actor: jc, via: [] }, publishNews, { gameId: "game_1" }, effect),
    ).toThrow(TypeError);
    expect(platform.events).toHaveLength(0);
  });
});
