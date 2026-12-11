#!/usr/bin/env node
// Verifies every built workspace package is ESM-only and still loads from CommonJS via require(esm).
// Checks: "type": "module", no "require" export condition, no .cjs output, no CommonJS in dist/**/*.js,
// and that `import()` and `require()` of each entry expose the same exports. Run after `pnpm build`.
// Usage: ./scripts/check-dist.mjs

import { existsSync, globSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

const root = path.resolve(import.meta.dirname, "..");
const require = createRequire(import.meta.url);
const COMMONJS = /\brequire\(|\bmodule\.exports\b|\bexports\.[\w$]+\s*=|__esModule/;

const manifests = globSync(["packages/*/package.json", "examples/**/package.json"], {
  cwd: root,
  exclude: (name) => name.includes("node_modules"),
});

const failures = [];
const entries = [];

// Pass 1: static checks on every package, before running any built code.
for (const manifest of manifests) {
  const dir = path.join(root, path.dirname(manifest));
  const pkg = JSON.parse(readFileSync(path.join(root, manifest), "utf8"));
  const entry = pkg.exports?.["."];
  if (entry === undefined) continue;
  const fail = (message) => failures.push(`${pkg.name}: ${message}`);

  if (pkg.type !== "module") fail(`"type" is ${JSON.stringify(pkg.type)}, expected "module"`);
  if (typeof entry === "object" && "require" in entry)
    fail(`exports "." has a "require" condition`);

  const target = typeof entry === "string" ? entry : entry.default;
  const file = path.join(dir, target);
  if (!existsSync(file)) {
    fail(`${target} does not exist; run \`pnpm build\` first`);
    continue;
  }
  for (const output of globSync("dist/**/*.{js,cjs}", { cwd: dir })) {
    if (output.endsWith(".cjs")) fail(`${output} is CommonJS`);
    else if (COMMONJS.test(readFileSync(path.join(dir, output), "utf8")))
      fail(`${output} contains CommonJS`);
  }
  entries.push({ name: pkg.name, file });
}

// Pass 2: load each entry both ways (only if the static checks passed).
if (failures.length === 0) {
  await Promise.all(
    entries.map(async ({ name, file }) => {
      const load = async (how, fn) => {
        try {
          return Object.keys(await fn()).toSorted();
        } catch (error) {
          failures.push(
            `${name}: ${how} failed: ${error instanceof Error ? error.message : String(error)}`,
          );
          return undefined;
        }
      };
      const imported = await load("import()", () => import(pathToFileURL(file).href));
      const required = await load("require()", () => require(file));
      if (imported && required && imported.join() !== required.join()) {
        failures.push(`${name}: import() and require() expose different exports`);
      }
    }),
  );
}

if (failures.length > 0) {
  console.error(`dist check failed:\n  ${failures.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `dist check passed: ${entries.length} packages are ESM-only and load via import() and require()`,
);
