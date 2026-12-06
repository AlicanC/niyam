import {
  defineActor,
  defineCredential,
  defineModule,
  defineType,
  niyamCore,
  Policy,
  r,
} from "@niyam/core";

/** Supernova's public API releases, oldest first. Versions join a release via `since`. */
export const Release = {
  Launch: "2026-11-01",
  Winter: "2026-12-01",
} as const;
export const releases: readonly string[] = Object.values(Release);

export const User = defineActor("supernova.user", {
  human: true,
  description: "A person.",
}).version(
  1,
  r.object({
    displayName: r.string({ minLength: 1, maxLength: 64 }),
    avatarUrl: r.string({ format: "uri" }).optional(),
  }),
  { since: Release.Launch },
);

export const Organization = defineActor("supernova.organization", {
  human: false,
  description: "A studio or publisher that users act on behalf of.",
}).version(
  1,
  r.object({
    name: r.string({ minLength: 1, maxLength: 100 }),
    slug: r.string({ minLength: 2, maxLength: 40 }),
  }),
  { since: Release.Launch },
);

export const ApiKey = defineCredential("supernova.api_key", {
  description: "Acts as a user or organization, optionally further restricted.",
}).version(
  1,
  r.object({ label: r.string({ minLength: 1 }), restrictions: r.array(Policy.v(1)).default([]) }),
  { since: Release.Launch },
);

/**
 * Prices. v1 stored integer cents with free-form currency codes; v2 uses decimal
 * strings and a closed set of currencies. The rename needs explicit migrations, which
 * every definition embedding `Money` then reuses automatically.
 */
export const Money = defineType("supernova.Money")
  .version(
    1,
    r.object({
      amountCents: r.integer({ min: 0 }),
      currency: r.string({ minLength: 3, maxLength: 3 }),
    }),
  )
  .version(
    2,
    r.object({
      amount: r.string({ minLength: 1 }),
      currency: r.enum(["USD", "EUR", "GBP", "TRY"]),
    }),
    {
      up: ({ amountCents, currency }) => ({
        amount: (amountCents / 100).toFixed(2),
        currency: toCurrency(currency),
      }),
      down: ({ amount, currency }) => ({ amountCents: Math.round(Number(amount) * 100), currency }),
    },
  );

function toCurrency(code: string): "USD" | "EUR" | "GBP" | "TRY" {
  const upper = code.toUpperCase();
  if (upper === "USD" || upper === "EUR" || upper === "GBP" || upper === "TRY") return upper;
  throw new RangeError(`unsupported currency ${code}`);
}

export const supernovaCore = defineModule({
  name: "supernova.core",
  imports: [niyamCore],
  definitions: [User, Organization, ApiKey, Money],
});
