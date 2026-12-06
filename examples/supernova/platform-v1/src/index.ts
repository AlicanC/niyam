import { definePlatform, NotPermittedError, type Platform, sameActor } from "@niyam/core";
import { type Accounts, createAccountsService } from "@supernova/accounts-v1";
import { Organization, OrganizationMember, releases, User } from "@supernova/core-v1";
import { createNewsService } from "@supernova/news-v1";
import { createStoreService, type Price } from "@supernova/store-v1";

export interface Supernova {
  readonly platform: Platform;
  readonly accounts: Accounts;
}

export function createSupernova(
  options: { readonly catalog?: Readonly<Record<string, Price>> } = {},
): Supernova {
  const accounts = createAccountsService();
  const news = createNewsService();
  const store = createStoreService({ catalog: options.catalog ?? {} });

  const platform = definePlatform({
    name: "supernova",
    releases,
    services: [accounts.service, news.service, store.service],
    authorize: ({ platform: self, principal, initiators }) => {
      const [initiator] = initiators;
      if (initiator === undefined) throw new NotPermittedError("no human initiator");
      const { actor } = principal;
      if (actor.kind === User.name && !sameActor(actor, initiator)) {
        throw new NotPermittedError(`${initiator.id} may not act as user ${actor.id}`);
      }
      if (actor.kind === Organization.name) {
        const membership = self.related(
          OrganizationMember,
          Organization.refTo(actor.id),
          User.refTo(initiator.id),
        );
        if (membership === undefined) {
          throw new NotPermittedError(`${initiator.id} is not a member of ${actor.id}`);
        }
      }
    },
  });

  return { platform, accounts };
}
