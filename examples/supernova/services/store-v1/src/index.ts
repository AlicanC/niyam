import {
  ActorRef,
  defineAction,
  defineEvent,
  defineModule,
  defineService,
  handle,
  type InferInput,
  r,
  type Service,
} from "@niyam/core";
import { Money, Release, supernovaCore } from "@supernova/core-v1";

/**
 * Buy a game. v2 (Winter) only moves the price to `Money` v2; no migration is written
 * here because the conversion is derived from `Money`'s own history.
 */
export const purchaseGame = defineAction("store.game.purchase")
  .version(
    1,
    {
      input: r.object({ gameId: r.string({ minLength: 1 }) }),
      output: r.object({ purchaseId: r.string(), price: Money.v(1) }),
    },
    { since: Release.Launch },
  )
  .version(
    2,
    {
      input: r.object({ gameId: r.string({ minLength: 1 }) }),
      output: r.object({ purchaseId: r.string(), price: Money.v(2) }),
    },
    { since: Release.Winter },
  );

export const purchaseCompleted = defineEvent("store.purchase.completed")
  .version(
    1,
    r.object({
      purchaseId: r.string(),
      gameId: r.string(),
      buyer: ActorRef.v(1),
      price: Money.v(1),
    }),
    { since: Release.Launch },
  )
  .version(
    2,
    r.object({
      purchaseId: r.string(),
      gameId: r.string(),
      buyer: ActorRef.v(1),
      price: Money.v(2),
    }),
    { since: Release.Winter },
  );

export const storeModule = defineModule({
  name: "supernova.store",
  imports: [supernovaCore],
  definitions: [purchaseGame, purchaseCompleted],
});

const moneyV2 = Money.v(2);
export type Price = InferInput<typeof moneyV2>;

export interface Store {
  readonly service: Service;
}

export function createStoreService(options: {
  readonly catalog: Readonly<Record<string, Price>>;
}): Store {
  let nextId = 1;
  const service = defineService({
    module: storeModule,
    handlers: [
      handle(purchaseGame, (input, ctx) => {
        const price = options.catalog[input.gameId];
        if (price === undefined) throw new RangeError(`unknown game ${input.gameId}`);
        const purchaseId = `purchase_${nextId++}`;
        ctx.emit(purchaseCompleted, { purchaseId, gameId: input.gameId, buyer: ctx.actor, price });
        return { purchaseId, price };
      }),
    ],
  });
  return { service };
}
