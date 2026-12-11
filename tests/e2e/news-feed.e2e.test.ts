import { actor, NotPermittedError, type Platform, SchemaError } from "@niyam/core";
import { createOrganization } from "@supernova/accounts-v1";
import { ApiKey, Organization, User } from "@supernova/core-v1";
import { postPublished, publishPost } from "@supernova/news-v1";
import { createSupernova } from "@supernova/platform-v1";

const jc = actor(User, "jc");
const mallory = actor(User, "mallory");
const starnova = actor(Organization, "starnova");
const post = { gameId: "game_1", title: "Patch 1.2 is live", content: "Bug fixes." };

describe("news feed", () => {
  let platform: Platform;

  beforeEach(async () => {
    ({ platform } = createSupernova());
    await platform.perform(
      createOrganization,
      { slug: "starnova", name: "Starnova" },
      { principal: { actor: jc } },
    );
  });

  it("a user posts a news update as themselves", async () => {
    const authors: unknown[] = [];
    platform.on(postPublished, (payload, envelope) =>
      authors.push([payload.author, envelope.initiators]),
    );

    await platform.perform(publishPost, post, { principal: { actor: jc } });

    expect(authors).toEqual([[jc, [jc]]]);
  });

  it("a user posts a news update as an organization they belong to", async () => {
    const seen: unknown[] = [];
    platform.on(postPublished, (payload, envelope) =>
      seen.push([payload.author, envelope.initiators]),
    );

    await platform.perform(publishPost, post, { principal: { actor: starnova, via: [jc] } });

    // Shown as the org, but never hiding the human behind it.
    expect(seen).toEqual([[starnova, [jc]]]);
  });

  it("acts as the organization but attributes the post to the user", async () => {
    const authors: unknown[] = [];
    platform.on(postPublished, (payload) => authors.push(payload.author));

    await platform.perform(publishPost, post, {
      principal: { actor: starnova, via: [jc] },
      attributeTo: "initiator",
    });

    expect(authors).toEqual([jc]);
  });

  it("records the api key a request was made with", async () => {
    await platform.perform(publishPost, post, {
      principal: { actor: starnova, via: [jc], credential: { kind: ApiKey.name, id: "key_123" } },
    });

    const [, published] = platform.events();
    expect(published?.principal.credential).toEqual({ kind: "supernova.api_key", id: "key_123" });
    expect(published?.initiators).toEqual([jc]);
  });

  it("rejects acting as an organization the user does not belong to", async () => {
    await expect(
      platform.perform(publishPost, post, { principal: { actor: starnova, via: [mallory] } }),
    ).rejects.toThrow(NotPermittedError);
    expect(platform.events().map((e) => e.name)).toEqual(["accounts.organization.created"]);
  });

  it("rejects invalid input before anything is emitted", async () => {
    const principal = { actor: jc };
    const perform = () =>
      // @ts-expect-error -- title is required
      platform.perform(publishPost, { gameId: "g", content: "" }, { principal });
    await expect(perform()).rejects.toThrow(SchemaError);
    expect(platform.events()).toHaveLength(1);
  });
});
