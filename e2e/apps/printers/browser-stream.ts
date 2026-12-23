import { once } from "node:events";
import { createServer, type ServerResponse } from "node:http";
import { test as base } from "@playwright/test";

type BrowserStream = {
  url: string;
  publish: (event: string, data: object) => void;
};

// Routing can redirect to an actual streaming response, but cannot fulfill one
// incrementally. The browser still controls its real EventSource connection.
export const test = base.extend<{ stream: BrowserStream }>({
  stream: async ({ baseURL }, use) => {
    if (!baseURL) throw new Error("Missing bare host URL for the streaming fixture");
    const subscribers = new Set<ServerResponse>();
    const server = createServer((_request, response) => {
      response.writeHead(200, {
        "Access-Control-Allow-Origin": new URL(baseURL).origin,
        "Cache-Control": "no-cache",
        "Content-Type": "text/event-stream",
      });
      response.write(": ready\n\n");
      subscribers.add(response);
      response.once("close", () => subscribers.delete(response));
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    try {
      const address = server.address();
      if (!address || typeof address === "string") throw new Error("Missing loopback browser fixture address");
      await use({
        url: `http://127.0.0.1:${address.port}/stream`,
        publish(event, data) {
          for (const subscriber of subscribers) subscriber.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
        },
      });
    } finally {
      const closed = once(server, "close");
      server.close();
      server.closeAllConnections();
      await closed;
    }
  },
});
