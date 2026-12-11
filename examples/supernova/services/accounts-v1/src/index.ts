import {
  actor,
  ActorRef,
  type ActorRefValue,
  defineAction,
  defineEvent,
  defineModule,
  defineService,
  handle,
  NotPermittedError,
  r,
  type Service,
} from "@niyam/core";
import { Organization, OrganizationMember, Release, supernovaCore, User } from "@supernova/core-v1";

export const updateProfile = defineAction("accounts.profile.update", {
  description: "Change the acting user's display name or avatar.",
}).version(
  1,
  {
    input: r.object({
      displayName: r.string({ minLength: 1, maxLength: 64 }).optional(),
      avatarUrl: r.string({ format: "uri" }).optional(),
    }),
    output: User.v(1),
  },
  { since: Release.Launch },
);

export const profileUpdated = defineEvent("accounts.profile.updated", { source: User }).version(
  1,
  r.object({ user: ActorRef.v(1), profile: User.v(1) }),
  { since: Release.Launch },
);

export const createOrganization = defineAction("accounts.organization.create").version(
  1,
  {
    input: r.object({
      slug: r.string({ minLength: 2, maxLength: 40 }),
      name: r.string({ minLength: 1 }),
    }),
    output: r.object({ organization: ActorRef.v(1) }),
  },
  { since: Release.Launch },
);

export const organizationCreated = defineEvent("accounts.organization.created", {
  source: Organization,
}).version(
  1,
  r.object({
    organization: ActorRef.v(1),
    name: r.string(),
    slug: r.string(),
    owner: ActorRef.v(1),
  }),
  { since: Release.Launch },
);

/**
 * Add a user to the organization being acted as. v2 (Spring) takes a typed user reference
 * instead of a bare id, which needs a hand-written migration, and an optional role.
 */
export const addMember = defineAction("accounts.organization.member.add")
  .version(
    1,
    { input: r.object({ userId: r.string({ minLength: 1 }) }), output: r.object({}) },
    { since: Release.Launch },
  )
  .version(
    2,
    {
      input: r.object({ member: User.ref(), role: r.enum(["admin", "member"]).default("member") }),
      output: r.object({}),
    },
    {
      since: Release.Spring,
      input: {
        up: ({ userId }) => ({ member: { kind: User.name, id: userId } }),
        down: ({ member }) => ({ userId: member.id }),
      },
    },
  );

export const memberAdded = defineEvent("accounts.organization.member.added", {
  source: Organization,
}).version(1, r.object({ organization: ActorRef.v(1), member: ActorRef.v(1) }), {
  since: Release.Launch,
});

export const accountsModule = defineModule({
  name: "supernova.accounts",
  imports: [supernovaCore],
  definitions: [
    updateProfile,
    profileUpdated,
    createOrganization,
    organizationCreated,
    addMember,
    memberAdded,
  ],
});

function requireKind(ref: ActorRefValue, kind: { readonly name: string }, what: string): string {
  if (ref.kind !== kind.name) {
    throw new NotPermittedError(`${what} must be performed as a ${kind.name}`);
  }
  return ref.id;
}

export interface Accounts {
  readonly service: Service;
}

export function createAccountsService(): Accounts {
  const profiles = new Map<string, { displayName: string; avatarUrl?: string }>();
  const organizations = new Map<string, { name: string }>();

  const service = defineService({
    module: accountsModule,
    handlers: [
      handle(updateProfile, (input, ctx) => {
        const userId = requireKind(ctx.actor, User, "updating a profile");
        const profile = { displayName: userId, ...profiles.get(userId), ...input };
        profiles.set(userId, profile);
        ctx.emit(profileUpdated, { user: ctx.actor, profile });
        return profile;
      }),
      handle(createOrganization, (input, ctx) => {
        if (organizations.has(input.slug)) {
          throw new Error(`organization ${input.slug} already exists`);
        }
        organizations.set(input.slug, { name: input.name });
        const organization = actor(Organization, input.slug);
        ctx.relate(
          OrganizationMember,
          Organization.refTo(input.slug),
          User.refTo(ctx.initiator.id),
          {
            role: "owner",
          },
        );
        ctx.emit(organizationCreated, {
          organization,
          name: input.name,
          slug: input.slug,
          owner: ctx.initiator,
        });
        return { organization };
      }),
      handle(addMember, (input, ctx) => {
        const organization = Organization.refTo(
          requireKind(ctx.actor, Organization, "adding a member"),
        );
        const role = ctx.related(
          OrganizationMember,
          organization,
          User.refTo(ctx.initiator.id),
        )?.role;
        if (role !== "owner" && role !== "admin") {
          throw new NotPermittedError(
            `${ctx.initiator.id} may not manage members of ${organization.id}`,
          );
        }
        ctx.relate(OrganizationMember, organization, input.member, { role: input.role });
        ctx.emit(memberAdded, { organization: ctx.actor, member: actor(User, input.member.id) });
        return {};
      }),
    ],
  });

  return { service };
}
