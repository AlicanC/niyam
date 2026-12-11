#!/usr/bin/env node
// Packages the extension as a .vsix for this machine: builds ndl-lsp in release mode, puts it in
// server/, bundles the extension and runs vsce. Install the result with
// `code --install-extension editors/vscode/ndl-vscode-0.0.0.vsix`.
// Usage: ./scripts/package.mjs   (from editors/vscode, or `pnpm --filter ndl-vscode package`)

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";

const dir = path.resolve(import.meta.dirname, "..");
const root = path.resolve(dir, "../..");
const binary = process.platform === "win32" ? "ndl-lsp.exe" : "ndl-lsp";
const run = (command, args, cwd) => execFileSync(command, args, { cwd, stdio: "inherit" });

run("cargo", ["build", "--release", "--locked", "-p", "ndl-lsp"], root);
mkdirSync(path.join(dir, "server"), { recursive: true });
copyFileSync(path.join(root, "target", "release", binary), path.join(dir, "server", binary));
run("pnpm", ["build"], dir);
// The bundle already contains vscode-languageclient; pnpm's node_modules layout confuses vsce.
run("pnpm", ["exec", "vsce", "package", "--no-dependencies"], dir);
