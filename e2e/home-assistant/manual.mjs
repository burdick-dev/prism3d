// Preloaded into the existing sandbox mocks, never the Supervisor fixture.
import { homeAssistant } from "./core.mjs";

Bun.serve({
  port: 8123,
  fetch(request, server) {
    const { pathname } = new URL(request.url);
    // A replacement installation has the same device and entity IDs.
    if (["/api/websocket", "/replacement/api/websocket"].includes(pathname) && server.upgrade(request, { data: {} })) {
      return;
    }
    return new Response(null, { status: 404 });
  },
  websocket: homeAssistant().websocket,
});
