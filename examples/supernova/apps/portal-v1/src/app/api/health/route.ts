import { supernova } from "../../../server/supernova";

export function GET(): Response {
  return Response.json({
    app: "portal-v1",
    platform: supernova.platform.name,
    releases: supernova.platform.releases,
  });
}
