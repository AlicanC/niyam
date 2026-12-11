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
crates/
  lokasetu/                the Lokasetu host (Rust): NDL parser, deploy, HTTP/3 + HTTPS serving,
                           Let's Encrypt certificates via Cloudflare DNS
  lokasetu-provider/       the Provider trait and what providers hand out (machines, addresses)
  lokasetu-provider-fake/  a provider that runs everything on this machine
  ndl-lsp/                 the NDL language server and formatter (Rust), on Lokasetu's parser and checks
editors/
  vscode/      the NDL extension for VS Code: highlighting, plus a client for ndl-lsp
examples/
  supernova/     a Steam-like platform built on niyam (v1 of its packages)
    core-v1/     @supernova/core-v1 — shared actors, credentials, types (Money) and releases
    services/    @supernova/{accounts,news,store}-v1 — each extends core with its own actions/events
    platform-v1/ @supernova/platform-v1 — composes the services; holds niyam.lock.json
    apps/
      admin-v1/  @supernova/admin-v1 — admin panel (TanStack Start); depends on platform-v1 only
      portal-v1/ @supernova/portal-v1 — web portal (Next.js); depends on platform-v1 only
  supernova-2/   Supernova defined in NDL (platform.ndl), for Lokasetu
tests/         end-to-end scenarios against the public package APIs
docs/          design notes: docs/versioning.md, docs/entities-and-relations.md,
               docs/humans-and-accountability.md
```

## Lokasetu

A Lokasetu project is a directory with a `platform.ndl`. `examples/supernova-2` declares a fake
provider (made-up regions and zones, everything on this machine, a loopback address range per
region) with a limit of one machine and one address, and a platform with one HTTP service that
responds `hello world`. Its `domain dev.mantra.sh` names the service
`hello.supernova.dev.mantra.sh` and gets it a Let's Encrypt certificate through Cloudflare DNS.

```sh
# once per machine start (macOS): the address the fake provider hands out
sudo ifconfig lo0 alias 127.0.1.1 up
# once: map the name to it
printf '127.0.1.1 hello.supernova.dev.mantra.sh\n' | sudo tee -a /etc/hosts

cd examples/supernova-2 && cargo run -p lokasetu -- deploy
#   hello  https://hello.supernova.dev.mantra.sh:8443/   <- open it in a browser
cargo run -p lokasetu -- get https://hello.supernova.dev.mantra.sh:8443/   # the same over HTTP/3
cargo test                            # also in CI, with cargo fmt --check and clippy -D warnings
```

- Deploy checks what the platform needs against the provider's `limit` lines before allocating
  anything. A resource without a limit can't be allocated.
- Let's Encrypt settings come from `.env.local` (the nearest one up from the project; the
  environment wins): `CF_Token` (a Cloudflare token that can edit the zone's DNS), `CF_Zone_ID`,
  `LE_EMAIL`, optionally `ACME_DNS_API=dns_cf`. `LOKASETU_ACME=staging` uses Let's Encrypt's
  staging environment. Certificates are cached in `~/.lokasetu/certs` and renewed after 30 days.
- Services listen on one port for HTTP/3 (UDP) and HTTPS (TCP), which advertises HTTP/3 with
  `alt-svc`. With a public certificate, browsers switch to HTTP/3 on a later request.
- Without a `domain`, services get certificates from a development root in `~/.lokasetu/ca`
  (`lokasetu ca` shows how to trust it), name-constrained to localhost, 127.0.0.0/8 and ::1.
  Without an address range, each service gets a port on 127.0.0.1.

### Editing NDL

`crates/ndl-lsp` is a language server for `.ndl` files: diagnostics from Lokasetu's parser and
project checks (across imports, from unsaved buffers), completion, hover, go to definition,
outline, folding and formatting. `editors/vscode` is the VS Code extension that runs it and
highlights NDL. Formatting is canonical (four-space indents, one statement per line, `{` on the
statement's line) and runs on save.

```sh
cargo build -p ndl-lsp   # then run "NDL extension" from VS Code's Run and Debug view
cd editors/vscode && ./scripts/package.mjs   # or build a .vsix for this machine, then:
code --install-extension editors/vscode/ndl-vscode-0.0.0.vsix
cargo run -p ndl-lsp -- fmt --check examples/supernova-2/*.ndl   # also in CI; drop --check to fix
```

The extension runs the server it was packaged with, else `target/{release,debug}/ndl-lsp` in the
workspace (whichever is newer), else `ndl-lsp` on `PATH`; `ndl.server.path` overrides all three.
After rebuilding the server, run **NDL: Restart Language Server**.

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
