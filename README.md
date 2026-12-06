# niyam

Authorization primitives — **actors**, **actions**, **events**, **state** — with rulesets, roles,
approvals, auditing and notifications built on top. First consumer: Starnova.

See [docs/brief.md](docs/brief.md) for the original problem statement.

## Layout

```
packages/
  rupa/        @niyam/rupa — the type system: introspectable schemas, versioned histories,
               derived compatibility migrations (no niyam dependency)
  core/        @niyam/core — actors, credentials, actions, events, modules, platforms, lock files
examples/
  supernova/   a Steam-like platform built on niyam
    core/      @supernova/core — shared actors, credentials, types (Money) and releases
    services/  @supernova/{accounts,news,store} — each extends core with its own actions/events
    platform/  @supernova/platform — composes the services; holds niyam.lock.json
tests/         end-to-end scenarios against the public package APIs
docs/          design notes (start with docs/versioning.md)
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
```

A husky pre-commit hook runs `fmt:check`, `lint` and `typecheck` on the whole working tree (about a second); `pnpm
install` sets it up. Fix what it reports rather than skipping it with `--no-verify`.

TypeScript tooling runs on [tsrs](https://github.com/oxc-project/tsrs), the Rust port of TypeScript 7: `tsrs` compiles
and typechecks, oxlint's type-aware rules run on `tsrs-lint`, and VS Code's language server is tsrs. There is no
`typescript` package.

Open the repo in VS Code and install the recommended extensions: oxc formats every file type oxfmt supports and
applies safe lint fixes on save; TypeScript (Native Preview) runs the tsrs language server from `node_modules`.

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
import packages by their public name (`@niyam/core`, `@supernova/platform`), the way a real consumer
would.

### Lock file

`examples/supernova/platform/niyam.lock.json` records every released API version. Its test fails
if a released version changes, and when new versions or releases haven't been recorded yet. Record
additions with `UPDATE_NIYAM_LOCK=1 pnpm test`.
