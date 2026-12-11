export * from "@niyam/rupa";
export {
  ActionDefinition,
  type ActionVersionOptions,
  type AnyAction,
  type AnyEvent,
  type AnyRelation,
  defineAction,
  defineActor,
  defineCredential,
  defineEvent,
  defineInverse,
  defineRelation,
  defineResource,
  defineType,
  type Definition,
  type Described,
  type EventMeta,
  type InputOf,
  type OutputOf,
  type ParsedInputOf,
  type PayloadOf,
  type RelationMeta,
  type ResourceMeta,
} from "./definitions.js";
export { DefinitionError, NotPermittedError, VersionUnavailableError } from "./errors.js";
export { compareLock, createLock, type Lock, type LockComparison } from "./lock.js";
export {
  actor,
  ActorRef,
  type ActorRefValue,
  CredentialRef,
  niyamCore,
  parsePrincipal,
  Policy,
  Principal,
  type PrincipalInput,
  type PrincipalValue,
  sameActor,
} from "./model.js";
export { defineModule, type Module } from "./module.js";
export type { Edge } from "./relations.js";
export {
  type ActionContext,
  type ActionHandler,
  type AuthorizationRequest,
  definePlatform,
  defineService,
  type EventEnvelope,
  handle,
  type HandlerRegistration,
  Platform,
  type PlatformSpec,
  type RelationReader,
  type Service,
  type VersionSelection,
} from "./platform.js";
