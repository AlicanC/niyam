export class NotPermittedError extends Error {
  override readonly name = "NotPermittedError";
}

/** A definition is malformed, or definitions don't fit together. */
export class DefinitionError extends Error {
  override readonly name = "DefinitionError";
}

/** The requested version or release of a definition does not exist. */
export class VersionUnavailableError extends Error {
  override readonly name = "VersionUnavailableError";
}
