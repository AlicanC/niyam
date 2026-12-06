# niyam

Authorization primitives — **actors**, **actions**, **events**, **state** — with rulesets, roles,
approvals, auditing and notifications built on top. First consumer: Starnova.

See [docs/brief.md](docs/brief.md) for the original problem statement.

## Layout

```
packages/
  core/        @niyam/core — primitives (TypeScript)
tests/         end-to-end scenarios against the public package APIs
docs/          design notes
```

A Rust implementation is planned; it will live under `crates/` alongside `packages/`.

## Development

Requires Node 24+ and pnpm 12.

```sh
pnpm install
pnpm check      # fmt:check + lint + typecheck + test
pnpm build      # tsc -b (project references)
pnpm test       # jest (all packages + e2e)
pnpm test:e2e   # only the scenarios in tests/e2e
pnpm lint       # oxlint, type-aware (via oxlint-tsgolint)
pnpm fmt        # oxfmt
```

### Adding a package

1. Create `packages/<name>/` with `package.json` (`@niyam/<name>`), `tsconfig.json` extending
   `../../tsconfig.base.json`, and `src/index.ts`. Include the `"@niyam/source": "./src/index.ts"`
   export condition so the workspace resolves it from source.
2. Add it to `references` in the root `tsconfig.json`.
3. Add a project entry in `jest.config.js`.

Packages import each other as `@niyam/<name>`. TypeScript and oxlint resolve these to source via the
`@niyam/source` export condition, and Jest maps them to source too, so nothing needs a build first.

### End-to-end tests

`tests/` is a private workspace package. Scenarios live in `tests/e2e/*.e2e.test.ts` and may only
import packages by their public name (`@niyam/core`), the way a real consumer would.
