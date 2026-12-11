import type { NextConfig } from "next";

const config: NextConfig = {
  // Types are checked by `pnpm typecheck` (tsrs), not by Next's own checker.
  typescript: { ignoreBuildErrors: true },
  // With the TypeScript CLI off, Next accepts `@typescript/native-preview` (aliased to tsrs in
  // package.json) instead of auto-installing the `typescript` package.
  experimental: { useTypeScriptCli: false },
};

export default config;
