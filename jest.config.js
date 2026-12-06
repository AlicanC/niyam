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
  transform: { "^.+\\.ts$": swcTransform },
  moduleNameMapper: {
    // Source uses NodeNext-style `./foo.js` specifiers; resolve them to the `.ts` file.
    "^(\\.{1,2}/.*)\\.js$": "$1",
    // Workspace packages resolve to source, so tests never need a build first.
    "^@niyam/([^/]+)$": path.join(root, "packages/$1/src/index.ts"),
  },
};

/** @type {import('jest').Config} */
export default {
  projects: [
    {
      ...shared,
      displayName: "core",
      rootDir: path.join(root, "packages/core"),
      testMatch: ["<rootDir>/src/**/*.test.ts"],
    },
    {
      ...shared,
      displayName: "e2e",
      rootDir: path.join(root, "tests"),
      testMatch: ["<rootDir>/e2e/**/*.e2e.test.ts"],
    },
  ],
  collectCoverageFrom: ["packages/*/src/**/*.ts", "!**/*.test.ts"],
};
