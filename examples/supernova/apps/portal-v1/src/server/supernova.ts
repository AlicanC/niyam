import { createSupernova } from "@supernova/platform-v1";

/** The portal's platform instance. Server-only: import it from route handlers and server components. */
export const supernova = createSupernova();
