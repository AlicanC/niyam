/** Something that can take actions and observe events: a user, an organization, a service. */
export interface ActorRef<Kind extends string = string> {
  readonly kind: Kind;
  readonly id: string;
}

/**
 * The full chain of who is acting. `actor` is who the action is performed *as*;
 * `via` records every hop that led there (e.g. user -> api key -> org), so every
 * action can be traced back to one or more humans.
 */
export interface Principal {
  readonly actor: ActorRef;
  readonly via: readonly ActorRef[];
}

export function actor<Kind extends string>(kind: Kind, id: string): ActorRef<Kind> {
  return { kind, id };
}
