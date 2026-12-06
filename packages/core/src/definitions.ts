/**
 * Minimal schema contract so definitions can carry runtime validation and static
 * types without committing to a specific validation library yet.
 */
export interface Schema<T> {
  parse(input: unknown): T;
}

export type Infer<S> = S extends Schema<infer T> ? T : never;

export interface ActionDefinition<Name extends string = string, Input = unknown> {
  readonly type: "action";
  readonly name: Name;
  readonly input: Schema<Input>;
  readonly description?: string;
}

export interface EventDefinition<Name extends string = string, Payload = unknown> {
  readonly type: "event";
  readonly name: Name;
  readonly payload: Schema<Payload>;
  readonly description?: string;
}

export function defineAction<const Name extends string, Input>(spec: {
  name: Name;
  input: Schema<Input>;
  description?: string;
}): ActionDefinition<Name, Input> {
  return { type: "action", ...spec };
}

export function defineEvent<const Name extends string, Payload>(spec: {
  name: Name;
  payload: Schema<Payload>;
  description?: string;
}): EventDefinition<Name, Payload> {
  return { type: "event", ...spec };
}
