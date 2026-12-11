import { actor, type EventEnvelope } from "@niyam/core";
import { Release, User } from "@supernova/core-v1";
import { postPublished, publishPost } from "@supernova/news-v1";
import { createSupernova } from "@supernova/platform-v1";
import { purchaseCompleted, purchaseGame } from "@supernova/store-v1";

const jc = { actor: actor(User, "jc") };
const launch = { release: Release.Launch };

describe("versioning across releases", () => {
  it("serves a Launch client posting v1 news to a handler written for v2", async () => {
    const { platform } = createSupernova();
    const launchWebhook: EventEnvelope[] = [];
    const winterWebhook: EventEnvelope[] = [];
    platform.subscribe(launch, (e) => launchWebhook.push(e));
    platform.subscribe({ release: Release.Winter }, (e) => winterWebhook.push(e));

    // Typed against v1: `body`, no `tags`.
    await platform.perform(
      publishPost,
      { gameId: "g1", title: "Hello", body: "First post" },
      { principal: jc, version: 1 },
    );

    const author = jc.actor;
    expect(launchWebhook.map((e) => [e.version, e.payload])).toEqual([
      [1, { postId: "post_1", gameId: "g1", title: "Hello", body: "First post", author }],
    ]);
    expect(winterWebhook.map((e) => [e.version, e.payload])).toEqual([
      [
        2,
        { postId: "post_1", gameId: "g1", title: "Hello", content: "First post", tags: [], author },
      ],
    ]);
  });

  it("gives typed handlers the version they ask for", async () => {
    const { platform } = createSupernova();
    const bodies: string[] = [];
    platform.on(postPublished, (payload) => bodies.push(payload.body), { version: 1 });

    await platform.perform(
      publishPost,
      { gameId: "g1", title: "Hi", content: "v2 content", tags: ["patch"] },
      { principal: jc },
    );

    expect(bodies).toEqual(["v2 content"]);
  });

  it("derives price conversions from Money's history without service-level migrations", async () => {
    const { platform } = createSupernova({ catalog: { g1: { amount: "19.99", currency: "EUR" } } });

    const launchResult = await platform.perform(
      purchaseGame,
      { gameId: "g1" },
      { principal: jc, selection: launch },
    );
    const latest = await platform.perform(purchaseGame, { gameId: "g1" }, { principal: jc });

    expect(launchResult).toEqual({
      purchaseId: "purchase_1",
      price: { amountCents: 1999, currency: "EUR" },
    });
    expect(latest.price).toEqual({ amount: "19.99", currency: "EUR" });
    expect(purchaseGame.output.steps[1]?.downMode).toBe("auto");

    const first = platform.events(launch).find((e) => e.name === purchaseCompleted.name);
    expect(first?.payload).toMatchObject({ price: { amountCents: 1999, currency: "EUR" } });
  });

  it("lets a client pin one definition ahead of its release", async () => {
    const { platform } = createSupernova();
    const pinned = await platform.perform(
      publishPost,
      { gameId: "g1", title: "Hi", content: "pinned to v2" },
      { principal: jc, selection: { release: Release.Launch, pins: { [publishPost.name]: 2 } } },
    );
    expect(pinned).toEqual({ postId: "post_1" });
  });
});
