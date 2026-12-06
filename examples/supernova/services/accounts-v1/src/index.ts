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
import { Organization, Release, supernovaCore, User } from "@supernova/core-v1";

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

export const addMember = defineAction("accounts.organization.member.add", {
  description: "Add a user to the organization being acted as.",
}).version(
  1,
  { input: r.object({ userId: r.string({ minLength: 1 }) }), output: r.object({}) },
  { since: Release.Launch },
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
  isMember(organizationId: string, userId: string): boolean;
}

export function createAccountsService(): Accounts {
  const profiles = new Map<string, { displayName: string; avatarUrl?: string }>();
  const organizations = new Map<string, { name: string; members: Set<string> }>();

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
        if (organizations.has(input.slug))
          throw new Error(`organization ${input.slug} already exists`);
        organizations.set(input.slug, { name: input.name, members: new Set([ctx.initiator.id]) });
        const organization = actor(Organization, input.slug);
        ctx.emit(organizationCreated, {
          organization,
          name: input.name,
          slug: input.slug,
          owner: ctx.initiator,
        });
        return { organization };
      }),
      handle(addMember, (input, ctx) => {
        const organizationId = requireKind(ctx.actor, Organization, "adding a member");
        organizations.get(organizationId)?.members.add(input.userId);
        ctx.emit(memberAdded, { organization: ctx.actor, member: actor(User, input.userId) });
        return {};
      }),
    ],
  });

  return {
    service,
    isMember: (organizationId, userId) =>
      organizations.get(organizationId)?.members.has(userId) === true,
  };
}
