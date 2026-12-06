import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/api/health")({
  server: {
    handlers: {
      GET: async () => {
        // Imported here so the platform only ever loads on the server.
        const { supernova } = await import("../../server/supernova");
        return Response.json({
          app: "admin-v1",
          platform: supernova.platform.name,
          releases: supernova.platform.releases,
        });
      },
    },
  },
});
