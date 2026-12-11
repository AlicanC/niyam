# Versioning

Every type, resource, credential, action and event in niyam is a **versioned history**: an
append-only list of schemas. The type system underneath is [rupa](../packages/rupa).

## Defining versions

```ts
export const publishPost = defineAction("news.post.publish")
  .version(1, { input: v1Input, output }, { since: Release.Launch })
  .version(
    2,
    { input: v2Input, output },
    {
      since: Release.Winter,
      input: {
        up: ({ body, ...rest }) => ({ ...rest, content: body }),
        down: ({ content, tags: _tags, ...rest }) => ({ ...rest, body: content }),
      },
    },
  );
```

Each new version must convert **to and from** the previous one:

- rupa first tries to derive each direction from the two schemas. This works for fields added
  with a default or as optional, removed fields, enum values added, relaxed constraints,
  `integer` → `number`, wrapping in `nullable`, and refs to another version of the same type.
- When it can't (a rename, a type change, a new required field without a default, an enum value
  removed), you must write that direction (`up` or `down`) yourself. Without it the definition
  throws `IncompatibleVersionError` at import time, listing every problem and its path.

Explicit migration output is validated against the target schema.

## Types are embedded by version

`Money.v(1)` inside an event pins that event to `Money` v1. When `Money` gets a v2 with its own
migrations, an event version that switches to `Money.v(2)` needs no migration: the conversion is
derived from `Money`'s history (see `store.game.purchase` in the Supernova example).

## Releases

A platform declares ordered release labels (Supernova uses dates). A definition version joins a
release through `since`; a version without `since` is a **draft**, reachable only by explicit
pins. Types have no `since`: they are released through whatever embeds them.

A client speaks a `VersionSelection`: a release, optionally with per-definition pins. The
platform converts at the boundaries:

| Flow                    | Conversion                                                |
| ----------------------- | --------------------------------------------------------- |
| action input            | client version → latest, so handlers only know the latest |
| action output           | latest → client version                                   |
| events (subscribe / on) | recorded version → subscriber's version                   |
| event log               | stored at the version emitted; converted on read          |

Events that don't exist in a subscriber's release are not delivered to it.

## Lock file

`createLock(platform)` captures every released version's schema, the type versions they
reference, and each release's contents. `compareLock(previous, current)` reports **violations**
(released history changed or removed) and **additions**. Supernova's lock test fails on any
violation, even when updating, so a published version can never be edited in place.

## Not yet decided

- Version numbering for the event envelope and the principal itself (currently fixed at v1).
- Codegen (GraphQL / REST / JSON Schema / Rust) from `SchemaNode`s.
- Whether rupa should support partial migrations (hand-write one field, derive the rest).
