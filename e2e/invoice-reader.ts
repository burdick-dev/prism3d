// Only the external provider is simulated. Filament must discover the models,
// persist each user's choices, try the backup and verify the invoice itself.
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";

const models = [
  { id: "first", name: "First reader" },
  { id: "second", name: "Second reader" },
];

const found = {
  purchase: true,
  seller: "Invented Store",
  order_number: "ORDER-493",
  order_date: null,
  invoice_date: "2026-12-02",
  currency: "usd",
  lines: [
    {
      name: "PLA Basic",
      detail: "Red",
      sku: null,
      quantity: 1,
      total: 19.99,
      gift: false,
      filament: {
        brand: "Bambu Lab",
        product: "PLA Basic",
        color: "Red",
        code: "10200",
        bought_as: "spool",
        net_grams: 1000,
        pack: null,
        bundle: false,
      },
    },
  ],
};

async function complete(request: IncomingMessage, response: ServerResponse) {
  let body = "";
  for await (const chunk of request) body += chunk;
  const { model } = JSON.parse(body);
  if (model === "first") return response.writeHead(503).end("{}");
  if (model !== "second") return response.writeHead(404).end("{}");
  response.end(JSON.stringify({ choices: [{ message: { content: JSON.stringify(found) } }] }));
  return undefined;
}

createServer((request, response) => {
  if (request.headers.authorization || request.headers.cookie) return response.writeHead(403).end();
  response.setHeader("Content-Type", "application/json");
  if (request.method === "GET" && request.url === "/v1/models") return response.end(JSON.stringify({ data: models }));
  if (request.method === "POST" && request.url === "/v1/chat/completions") {
    return complete(request, response).catch(() => response.writeHead(400).end("{}"));
  }
  response.writeHead(404).end();
  return undefined;
}).listen(11434, "0.0.0.0");
