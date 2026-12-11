import { type Infer, type InferInput, r } from "@niyam/rupa";

import { defineType } from "./definitions.js";
import { defineModule } from "./module.js";

/** Points at an actor: `kind` is the actor definition's name. */
export const ActorRef = defineType("niyam.ActorRef", {
  description: "A reference to an actor, e.g. a user or an organization.",
}).version(1, r.object({ kind: r.string({ minLength: 1 }), id: r.string({ minLength: 1 }) }));

/** Points at a credential: `kind` is the credential definition's name. */
export const CredentialRef = defineType("niyam.CredentialRef").version(
  1,
  r.object({ kind: r.string({ minLength: 1 }), id: r.string({ minLength: 1 }) }),
);

/**
 * Who is acting. `actor` is who the action is performed as; `via` is every actor that
 * led there, initiator first (e.g. a user acting as an org), so actions always trace
 * back to humans. `credential` is how the principal authenticated.
 */
export const Principal = defineType("niyam.Principal").version(
  1,
  r.object({
    actor: ActorRef.v(1),
    via: r.array(ActorRef.v(1)).default([]),
    credential: CredentialRef.v(1).optional(),
  }),
);

/** A rule restricting what a principal may do. Evaluation is not implemented yet. */
export const Policy = defineType("niyam.Policy").version(
  1,
  r.object({
    effect: r.enum(["allow", "deny"]),
    actions: r.array(r.string({ minLength: 1 })),
  }),
);

export const niyamCore = defineModule({
  name: "niyam.core",
  definitions: [ActorRef, CredentialRef, Principal, Policy],
});

const actorRefV1 = ActorRef.v(1);
const principalV1 = Principal.v(1);
export type ActorRefValue = Infer<typeof actorRefV1>;
export type PrincipalValue = Infer<typeof principalV1>;
export type PrincipalInput = InferInput<typeof principalV1>;

export function parsePrincipal(input: PrincipalInput): PrincipalValue {
  return principalV1.parse(input);
}

export function actor(kind: string | { readonly name: string }, id: string): ActorRefValue {
  return { kind: typeof kind === "string" ? kind : kind.name, id };
}

export function sameActor(a: ActorRefValue, b: ActorRefValue): boolean {
  return a.kind === b.kind && a.id === b.id;
}
