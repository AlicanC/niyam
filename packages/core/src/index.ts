export * from "@niyam/rupa";
export {
  ActionDefinition,
  type ActionVersionOptions,
  type AnyAction,
  type AnyEvent,
  defineAction,
  defineActor,
  defineCredential,
  defineEvent,
  defineResource,
  defineType,
  type Definition,
  type Described,
  type EventMeta,
  type InputOf,
  type OutputOf,
  type ParsedInputOf,
  type PayloadOf,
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
  type Service,
  type VersionSelection,
} from "./platform.js";
