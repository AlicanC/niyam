---
name: nodejs-scripts
description: Conventions for standalone Node.js scripts (JS or TS), such as test harnesses, probes and deploy helpers under scripts/. Use when creating, editing or running a .mjs/.js/.ts script meant to be executed directly (not app or library code).
---

# Node.js scripts

Standalone scripts (smoke tests, probes, deploy helpers, one-off tools) follow these rules. They do not apply to app or library code (e.g. under `src/`, `apps/` or `packages/`), or to entry files loaded by a runtime or bundler, such as Worker scripts.

## Rules

1. **First line is exactly the shebang:**

   ```js
   #!/usr/bin/env node
   ```

   It applies to both JS (`.mjs`) and TS (`.ts`) scripts. Nothing goes before it: no blank line, no BOM, no comment.

2. **The file is executable**, and git records that:

   ```bash
   chmod +x scripts/my-script.mjs
   ```

   Check that git sees mode `100755`:

   ```bash
   git ls-files -s scripts/my-script.mjs
   ```

   If the filesystem doesn't carry the exec bit (e.g. some Windows checkouts), set it in the index instead:

   ```bash
   git update-index --chmod=+x scripts/my-script.mjs
   ```

3. **Run scripts directly**, not through `node`: `./scripts/my-script.mjs args`. `package.json` scripts and docs use the same form.

4. **A header comment right after the shebang** says what the script does and how to run it:

   ```js
   #!/usr/bin/env node
   // Measures ping RTT and snapshot cadence against a game server.
   // Usage: ./scripts/latency-probe.mjs [ws-base]
   ```

## Language

- **JavaScript:** use `.mjs` (ES modules), with Node built-ins imported via the `node:` prefix (`import { readFileSync } from "node:fs"`).
- **TypeScript:** `.ts` runs directly on Node 22.18+ / 23.6+, which strips types natively, so no flags and no `tsx`. Check the project's pinned Node version (`.nvmrc`, `.node-version`, `package.json` `engines`) supports it; if not, write the script as `.mjs`. Stick to erasable syntax only:
  - no `enum`, `namespace` or constructor parameter properties;
  - use `import type` for types;
  - write relative imports with the `.ts` extension.
- Prefer Node built-ins and the project's existing dependencies. Don't add a dependency for a script without a good reason.

## Behaviour

- **Exit codes:** exit non-zero on failure (`process.exit(1)` or an uncaught error) so CI and `&&` chains notice.
- **Arguments:** read them from `process.argv` or `node:util` `parseArgs`. Configuration comes from env vars (e.g. `CLOUDFLARE_API_TOKEN`), never hard-coded secrets.
- **Sandbox network:** in the cloud sandbox, Node's `fetch` and `WebSocket` only use the HTTPS proxy with `NODE_USE_ENV_PROXY=1` set.

## Checklist for a new script

- [ ] First line `#!/usr/bin/env node`
- [ ] `chmod +x`, and `git ls-files -s` shows `100755`
- [ ] Header comment with purpose and `Usage: ./scripts/...`
- [ ] Referenced as `./scripts/...` in `package.json` and docs
- [ ] Exits non-zero on failure
