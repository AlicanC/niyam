/**
 * A tiny in-memory "app" built on @niyam/core's public API, standing in for a real
 * consumer like Starnova. It is test scaffolding: as core grows authorization,
 * approvals and auditing, this harness should shrink to wiring only.
 */
import type { ActionDefinition, ActorRef, EventDefinition, Principal } from "@niyam/core";

export interface EmittedEvent<Payload = unknown> {
  readonly name: string;
  readonly payload: Payload;
  /** Who the action was performed as. */
  readonly actor: ActorRef;
  /** Who is shown as the author. */
  readonly attributedTo: ActorRef;
  /** Every human behind the action. */
  readonly users: readonly ActorRef[];
}

export class NotPermittedError extends Error {
  override readonly name = "NotPermittedError";
}

export class Platform {
  readonly events: EmittedEvent[] = [];
  readonly #memberships = new Map<string, Set<string>>();

  addMember(org: ActorRef<"org">, user: ActorRef<"user">): void {
    const members = this.#memberships.get(org.id) ?? new Set<string>();
    members.add(user.id);
    this.#memberships.set(org.id, members);
  }

  perform<Input, Payload>(
    principal: Principal,
    action: ActionDefinition<string, Input>,
    rawInput: unknown,
    effect: { event: EventDefinition<string, Payload>; toPayload: (input: Input) => Payload },
    options: { attributeTo?: "actor" | "user" } = {},
  ): EmittedEvent<Payload> {
    const input = action.input.parse(rawInput);
    const users = this.#humans(principal);
    const [initiator] = users;
    if (initiator === undefined) {
      throw new NotPermittedError("action cannot be traced back to a user");
    }
    this.#assertMayActAs(principal.actor, initiator);

    const emitted: EmittedEvent<Payload> = {
      name: effect.event.name,
      payload: effect.event.payload.parse(effect.toPayload(input)),
      actor: principal.actor,
      attributedTo: options.attributeTo === "user" ? initiator : principal.actor,
      users,
    };
    this.events.push(emitted);
    return emitted;
  }

  #humans(principal: Principal): ActorRef[] {
    return [principal.actor, ...principal.via].filter((ref) => ref.kind === "user");
  }

  #assertMayActAs(target: ActorRef, user: ActorRef): void {
    if (target.kind === "user" && target.id === user.id) return;
    if (target.kind === "org" && this.#memberships.get(target.id)?.has(user.id) === true) return;
    throw new NotPermittedError(
      `${user.kind}:${user.id} may not act as ${target.kind}:${target.id}`,
    );
  }
}
