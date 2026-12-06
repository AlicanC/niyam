import {
  actor,
  ActorRef,
  compareLock,
  createLock,
  defineAction,
  defineActor,
  DefinitionError,
  defineEvent,
  defineModule,
  definePlatform,
  defineService,
  defineType,
  type EventEnvelope,
  handle,
  niyamCore,
  NotPermittedError,
  r,
  VersionUnavailableError,
} from "./index.js";

const Person = defineActor("test.person", { human: true }).version(
  1,
  r.object({ name: r.string() }),
  {
    since: "r1",
  },
);
const Robot = defineActor("test.robot", { human: false }).version(1, r.object({}), { since: "r1" });

const greet = defineAction("test.greet")
  .version(
    1,
    { input: r.object({ name: r.string() }), output: r.object({ text: r.string() }) },
    { since: "r1" },
  )
  .version(
    2,
    {
      input: r.object({ name: r.string(), excited: r.boolean().default(false) }),
      output: r.object({ text: r.string(), length: r.integer().default(0) }),
    },
    { since: "r2" },
  );

const greeted = defineEvent("test.greeted")
  .version(1, r.object({ text: r.string(), by: ActorRef.v(1) }), { since: "r1" })
  .version(2, r.object({ text: r.string(), by: ActorRef.v(1), loud: r.boolean().default(false) }), {
    since: "r2",
  });

const draft = defineEvent("test.draft").version(1, r.object({}));

const testModule = defineModule({
  name: "test",
  imports: [niyamCore],
  definitions: [Person, Robot, greet, greeted, draft],
});

const service = defineService({
  module: testModule,
  handlers: [
    handle(greet, (input, ctx) => {
      const text = `hello ${input.name}${input.excited ? "!" : ""}`;
      ctx.emit(greeted, { text, by: ctx.attributedTo, loud: input.excited });
      return { text, length: text.length };
    }),
  ],
});

const alice = actor(Person, "alice");
const principal = { actor: alice };

function createPlatform() {
  return definePlatform({ name: "test", releases: ["r1", "r2"], services: [service] });
}

describe("modules", () => {
  it("rejects references to types that are not imported", () => {
    expect(() => defineModule({ name: "orphan", definitions: [greeted] })).toThrow(
      /references niyam.ActorRef v1, which is neither defined in this module nor imported/,
    );
  });

  it("requires every action to be handled", () => {
    expect(() => defineService({ module: testModule, handlers: [] })).toThrow(
      /test.greet has no handler/,
    );
  });
});

describe("platform", () => {
  it("resolves releases from each version's `since`, excluding drafts", () => {
    const platform = createPlatform();
    expect(Object.fromEntries(platform.release("r1"))).toEqual({
      "test.greet": 1,
      "test.greeted": 1,
      "test.person": 1,
      "test.robot": 1,
    });
    expect(platform.release("r2").get("test.greet")).toBe(2);
    expect(() => platform.resolveVersion(draft, { release: "r2" })).toThrow(
      VersionUnavailableError,
    );
    expect(platform.resolveVersion(draft)).toBe(1);
  });

  it("rejects versions released in unknown releases", () => {
    expect(() => definePlatform({ name: "x", releases: ["r1"], services: [service] })).toThrow(
      /test.greet v2 is released in unknown release "r2"/,
    );
  });

  it("serves old clients by converting input up and output down", async () => {
    const platform = createPlatform();
    const v1 = await platform.perform(greet, { name: "bob" }, { principal, version: 1 });
    expect(v1).toEqual({ text: "hello bob" });

    const latest = await platform.perform(greet, { name: "bob", excited: true }, { principal });
    expect(latest).toEqual({ text: "hello bob!", length: 10 });

    const viaRelease = await platform.perform(
      greet,
      { name: "bob" },
      { principal, selection: { release: "r1" } },
    );
    expect(viaRelease).toEqual({ text: "hello bob" });
  });

  it("delivers events in each subscriber's version", async () => {
    const platform = createPlatform();
    const old: unknown[] = [];
    const current: unknown[] = [];
    const releaseOne: EventEnvelope[] = [];
    platform.on(greeted, (payload) => old.push(payload), { version: 1 });
    platform.on(greeted, (payload) => current.push(payload));
    platform.subscribe({ release: "r1" }, (envelope) => releaseOne.push(envelope));

    await platform.perform(greet, { name: "bob", excited: true }, { principal });

    expect(old).toEqual([{ text: "hello bob!", by: alice }]);
    expect(current).toEqual([{ text: "hello bob!", by: alice, loud: true }]);
    expect(releaseOne.map((e) => [e.name, e.version])).toEqual([["test.greeted", 1]]);
    expect(platform.events()[0]?.version).toBe(2);
  });

  it("requires a human behind every action and emits nothing on failure", async () => {
    const platform = createPlatform();
    await expect(
      platform.perform(greet, { name: "x" }, { principal: { actor: actor(Robot, "r2d2") } }),
    ).rejects.toThrow(NotPermittedError);
    const denied = definePlatform({
      name: "test",
      releases: ["r1", "r2"],
      services: [service],
      authorize: () => {
        throw new NotPermittedError("no");
      },
    });
    await expect(denied.perform(greet, { name: "x" }, { principal })).rejects.toThrow(
      NotPermittedError,
    );
    expect(denied.events()).toEqual([]);
  });

  it("rejects duplicate definition names across modules", () => {
    const Other = defineType("niyam.ActorRef").version(1, r.string());
    const clash = defineModule({ name: "clash", definitions: [Other] });
    expect(() =>
      definePlatform({
        name: "x",
        releases: ["r1", "r2"],
        services: [service, { module: clash, handlers: [] }],
      }),
    ).toThrow(DefinitionError);
  });
});

describe("lock", () => {
  it("records released versions and the types they reference", () => {
    const lock = createLock(createPlatform());
    expect(Object.keys(lock.definitions)).toEqual([
      "niyam.ActorRef",
      "test.greet",
      "test.greeted",
      "test.person",
      "test.robot",
    ]);
    expect(lock.releases["r1"]).toEqual({
      "test.greet": 1,
      "test.greeted": 1,
      "test.person": 1,
      "test.robot": 1,
    });
  });

  it("flags changes to published history and lists additions", () => {
    const lock = createLock(createPlatform());
    const edited = structuredClone(lock);
    const greetV1 = edited.definitions["test.greet"]?.versions["1"];
    if (greetV1 !== undefined) Object.assign(greetV1, { input: { kind: "unknown" } });
    const { r2: _r2, ...olderReleases } = lock.releases;

    expect(compareLock(edited, lock).violations).toEqual(["test.greet v1 was changed"]);
    expect(compareLock({ ...lock, releases: olderReleases }, lock)).toEqual({
      violations: [],
      additions: ["release r2"],
    });
  });
});
