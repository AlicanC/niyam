# Entities and relations

## Types vs entities

rupa has two kinds of named histories:

- **Types** (`defineType`, rupa `versioned`) are plain data such as `Money`. They have no identity
  and are embedded by version: `Money.v(1)`.
- **Entities** (rupa `entity`; in niyam `defineActor`, `defineResource`, `defineCredential`) have an
  **id schema** next to their versioned state. Ids never change across versions, so the id schema
  is not versioned; the lock file freezes it once anything released depends on it.

```ts
export const User = defineActor("supernova.user", {
  human: true,
  id: r.string({ minLength: 2, maxLength: 64 }),
}).version(1, r.object({ displayName: r.string() }), { since: Release.Launch });
```

Entities are referenced **by id**, not embedded:

| Expression                  | Value                                       |
| --------------------------- | ------------------------------------------- |
| `User.ref()`                | schema for `{ kind: "supernova.user", id }` |
| `r.ref(User, Organization)` | either kind, each id checked by its schema  |
| `User.refTo("jc")`          | a validated reference value                 |

A reference may widen between versions (accept more entity kinds) but not narrow.

The platform validates principals with the same schemas: every actor in `actor`/`via` must be a
registered actor kind with a valid id, and a `credential` must be a registered credential kind.
`ActorRef` v1 carries ids as strings, so actor id schemas should accept strings.

## Relations

A relation is a directed edge kind between two entities, with versioned **edge data**:

```ts
// @supernova/core-v1: in core so every service can check it; only accounts writes it.
export const OrganizationMember = defineRelation("supernova.organization.member", {
  from: Organization,
  to: User,
}).version(1, r.object({ role: r.enum(["owner", "admin", "member"]) }), { since: Release.Spring });
```

- One edge per `(from, to)` pair; writing again replaces its data.
- `defineInverse(name, relation)` gives the reverse direction (e.g. `supernova.user.organization`,
  User → Organization). It stores nothing itself: it reads and writes the forward relation's
  edges, shares its versions and releases, and the lock records which relation it inverts.
- Handlers write with `ctx.relate(relation, from, to, data)` and `ctx.unrelate(relation, from, to)`.
  Writes apply only if the action succeeds, like events; reads in the same action don't see them.
- Anyone reads with `related(relation, from, to)` (data or `undefined`) and
  `edges(relation, { from?, to? })`, on the platform, the action context, or the `platform` passed
  to `authorize`. Pass `{ version }` to read edge data in an older version.
- Relations are released like actions and events, and the lock records their endpoints.

Supernova uses `supernova.organization.member` for "may this user act as this organization" in its
`authorize` hook, and for "may this member manage members" inside `accounts.organization.member.add`.

## Not yet decided

- Edge events (created/removed) for notifications and audit, instead of each service emitting its own.
- Relation-level policies (e.g. "admins of X may …") evaluated by niyam rather than by handlers.
- Persistence: edges are in memory, like the rest of the example platform.
