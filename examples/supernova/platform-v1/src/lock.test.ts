import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";

import { compareLock, createLock, type Lock, trust } from "@niyam/core";

import { createSupernova } from "./index.js";

/**
 * Released API versions are immutable. This test fails when a published version or
 * release changes, and when new ones haven't been recorded yet. Record additions with:
 *
 *   UPDATE_NIYAM_LOCK=1 pnpm test
 */
describe("niyam.lock.json", () => {
  it("keeps every released version unchanged", async () => {
    // oxlint-disable-next-line jest/no-conditional-expect -- reads the test path, not an assertion
    const testPath = expect.getState().testPath ?? "";
    const lockPath = path.join(path.dirname(testPath), "..", "niyam.lock.json");
    const current = createLock(createSupernova().platform);
    const previous = await readLock(lockPath);
    const { violations, additions } = compareLock(
      previous ?? { ...current, releases: {}, definitions: {} },
      current,
    );

    expect(violations).toEqual([]);
    if (additions.length > 0) {
      if (process.env["UPDATE_NIYAM_LOCK"] !== "1") {
        throw new Error(
          `unrecorded additions (run with UPDATE_NIYAM_LOCK=1):\n  ${additions.join("\n  ")}`,
        );
      }
      await writeFile(lockPath, `${JSON.stringify(current, null, 2)}\n`);
    }
  });
});

async function readLock(file: string): Promise<Lock | undefined> {
  try {
    return trust<Lock>(JSON.parse(await readFile(file, "utf8")));
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && error.code === "ENOENT")
      return undefined;
    throw error;
  }
}
