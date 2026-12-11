# niyam

Authorization primitives — **actors**, **actions**, **events**, **state** — with rulesets, roles,
approvals, auditing and notifications built on top. First consumer: Starnova.

See [docs/brief.md](docs/brief.md) for the original problem statement.

## Layout

```
packages/
  rupa/        @niyam/rupa — the type system: introspectable schemas, versioned histories, entities
               with ids and typed references, derived compatibility migrations (no niyam dependency)
  core/        @niyam/core — actors, credentials, actions, events, relations, modules, platforms,
               lock files
examples/
  supernova/     a Steam-like platform built on niyam (v1 of its packages)
    core-v1/     @supernova/core-v1 — shared actors, credentials, types (Money) and releases
    services/    @supernova/{accounts,news,store}-v1 — each extends core with its own actions/events
    platform-v1/ @supernova/platform-v1 — composes the services; holds niyam.lock.json
    apps/
      admin-v1/  @supernova/admin-v1 — admin panel (TanStack Start); depends on platform-v1 only
      portal-v1/ @supernova/portal-v1 — web portal (Next.js); depends on platform-v1 only
tests/         end-to-end scenarios against the public package APIs
docs/          design notes: docs/versioning.md, docs/entities-and-relations.md,
               docs/humans-and-accountability.md
```

A Rust implementation is planned; it will live under `crates/` alongside `packages/`.

## Development

Requires Node 24+ and pnpm 12.

```sh
pnpm install
pnpm check      # fmt:check + lint + typecheck + test
pnpm build      # tsrs -b (project references)
pnpm test       # jest (all packages + e2e)
pnpm test:e2e   # only the scenarios in tests/e2e
pnpm lint       # oxlint, type-aware (on tsrs-lint)
pnpm fmt        # oxfmt
pnpm check:dist # after build: dist is ESM-only and loads via import() and require()
pnpm build:apps # after build: production builds of the example apps
```

A husky pre-commit hook runs `fmt:check`, `lint` and `typecheck` on the whole working tree (about a second); `pnpm
install` sets it up. Fix what it reports rather than skipping it with `--no-verify`.

TypeScript tooling runs on [tsrs](https://github.com/oxc-project/tsrs), the Rust port of TypeScript 7: `tsrs` compiles
and typechecks, oxlint's type-aware rules run on `tsrs-lint`, and VS Code's language server is tsrs. There is no
`typescript` package.

Open the repo in VS Code and install the recommended extensions: oxc formats every file type oxfmt supports and
applies safe lint fixes on save; TypeScript (Native Preview) runs the tsrs language server from `node_modules`.

### Modules

Every package is `"type": "module"` and builds to ESM only; there is no CommonJS output and no `require` export
condition. CommonJS consumers still work through Node's `require(esm)` (Node 20.19+ / 22.12+), which needs packages to
avoid top-level `await`. oxlint rejects `require`/`module.exports` everywhere except `.cjs`/`.cts` files, which stay
available for tooling but are never compiled into `dist` (tsconfigs include only `*.ts`). `pnpm check:dist` verifies
all of this against the built output, including loading each package both ways.

### Apps

The example apps consume `@supernova/platform-v1` only. pnpm makes undeclared packages unresolvable, and oxlint
rejects imports of `@niyam/*` or other `@supernova/*` packages from `examples/supernova/apps/**`; anything an app needs
should be exported by the platform package. Apps import the platform's built `dist`, so run `pnpm build` first (or
`tsrs -b --watch` while developing). Each has a server-only `GET /api/health` that reads from the platform; pages
render nothing yet.

Next.js wants a `typescript` package it would install on its own. The portal instead aliases
`@typescript/native-preview` to tsrs and sets `experimental.useTypeScriptCli: false`, so Next accepts tsrs and the repo
keeps one TypeScript implementation; type errors are caught by `pnpm typecheck`, not `next build`.

### Adding a package

1. Create `packages/<name>/` (or a directory under `examples/`, listed in `pnpm-workspace.yaml`) with `package.json` (`@niyam/<name>`), `tsconfig.json` extending
   `../../tsconfig.base.json`, and `src/index.ts`. Include the `"@niyam/source": "./src/index.ts"`
   export condition so the workspace resolves it from source.
2. Add it to `references` in the root `tsconfig.json`.
3. If it has tests, add a project entry in `jest.config.js`.

Packages import each other as `@niyam/<name>`. TypeScript and oxlint resolve these to source via the
`@niyam/source` export condition, and Jest maps them to source too, so nothing needs a build first.

### End-to-end tests

`tests/` is a private workspace package. Scenarios live in `tests/e2e/*.e2e.test.ts` and may only
import packages by their public name (`@niyam/core`, `@supernova/platform-v1`), the way a real consumer
would.

### Lock file

`examples/supernova/platform-v1/niyam.lock.json` records every released API version. Its test fails
if a released version changes, and when new versions or releases haven't been recorded yet. Record
additions with `UPDATE_NIYAM_LOCK=1 pnpm test`.
