import path from "node:path";

const root = import.meta.dirname;

const swcTransform = [
  "@swc/jest",
  {
    jsc: { parser: { syntax: "typescript" }, target: "es2024" },
    module: { type: "commonjs" },
  },
];

/** @type {import('jest').Config} */
const shared = {
  testEnvironment: "node",
  // Workspace packages resolve to their TypeScript source, so tests never need a build.
  testEnvironmentOptions: { customExportConditions: ["@niyam/source", "node", "node-addons"] },
  transform: { "^.+\\.ts$": swcTransform },
  // Source uses NodeNext-style `./foo.js` specifiers; resolve them to the `.ts` file.
  moduleNameMapper: { "^(\\.{1,2}/.*)\\.js$": "$1" },
};

/** @type {(name: string, dir: string, testMatch?: string) => import('jest').Config} */
const project = (name, dir, testMatch = "<rootDir>/src/**/*.test.ts") => ({
  ...shared,
  displayName: name,
  rootDir: path.join(root, dir),
  testMatch: [testMatch],
});

/** @type {import('jest').Config} */
export default {
  projects: [
    project("rupa", "packages/rupa"),
    project("core", "packages/core"),
    project("supernova", "examples/supernova/platform-v1"),
    project("e2e", "tests", "<rootDir>/e2e/**/*.e2e.test.ts"),
  ],
  collectCoverageFrom: ["packages/*/src/**/*.ts", "examples/**/src/**/*.ts", "!**/*.test.ts"],
};
