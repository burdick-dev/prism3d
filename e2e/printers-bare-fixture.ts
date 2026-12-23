import { once } from "node:events";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { builtFixture } from "./printers-bare-assets";

export type Role = "guest" | "admin";

const model = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  description: "Enclosed four-toolhead",
  protocol: "moonraker",
  drawing: "toolchanger",
};

const bench = {
  id: "bare-main",
  name: "Bench Printer",
  address: "http://printer-fixture.invalid:7125",
  status: "connected",
  job_state: "printing",
  job_name: "bracket.gcode",
  job_progress: 0.4,
  nozzle_temp: 205,
  bed_temp: 60,
  model,
  toolheads: [],
  chamber_temp: null,
  print_duration: 600,
  remaining_seconds: 900,
  slots: [
    {
      index: 3,
      loaded: true,
      material: "PLA",
      color: "#FF6A13",
      tag: { kind: "bambu_rfid", value: "A1B2C3D4E5F60718293A4B5C6D7E8F90" },
    },
  ],
  light_on: false,
  has_token: false,
};

function json(response: ServerResponse, body: unknown) {
  response.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(body));
}

type Row = typeof bench;

class WorkshopApi {
  readonly controls: unknown[] = [];
  private readonly streams = new Set<ServerResponse>();
  private readonly rows = new Map([[bench.id, bench]]);

  constructor(private readonly role: Role) {}

  serve(request: IncomingMessage, response: ServerResponse, path: string) {
    const key = `${request.method} ${path}`;
    if (key === "GET /api/session/permissions") return json(response, this.permissions());
    if (key === "GET /api/printers") return json(response, [...this.rows.values()]);
    if (key === "GET /api/printer-models") return json(response, [model]);
    if (key === "GET /api/home-assistant/power/readings") return json(response, { readings: [] });
    if (key === "GET /api/printers/events") return this.stream(response);
    if (key === `POST /api/printers/${bench.id}/controls`) return this.control(request, response);
    response.writeHead(404).end();
  }

  private permissions() {
    return this.role === "guest" ? { role: this.role } : { role: this.role, profile: "local-fixture", version: 1 };
  }

  private stream(response: ServerResponse) {
    response.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" });
    response.write(": fixture ready\n\n");
    this.streams.add(response);
    response.once("close", () => this.streams.delete(response));
  }

  private async control(request: IncomingMessage, response: ServerResponse) {
    if (this.role !== "admin") {
      response.writeHead(403).end();
      return;
    }
    const chunks: Uint8Array[] = [];
    for await (const chunk of request) chunks.push(chunk);
    const body: unknown = JSON.parse(Buffer.concat(chunks).toString("utf8"));
    this.controls.push(body);
    if (typeof body !== "object" || body === null || !("control" in body) || body.control !== "stop") {
      response.writeHead(422).end();
      return;
    }
    const current = this.rows.get(bench.id);
    if (!current) throw new Error("Missing control target");
    const stopped = { ...current, job_state: "cancelled" };
    this.rows.set(stopped.id, stopped);
    this.publish(stopped);
    response.writeHead(204).end();
  }

  private publish(row: Row) {
    const message = `event: printer\ndata: ${JSON.stringify(row)}\n\n`;
    for (const listener of this.streams) listener.write(message);
  }

  addFirst() {
    // Keep the GET snapshot unchanged so a poll cannot make the SSE proof pass.
    if (!this.streams.size) throw new Error("The fleet did not subscribe to native SSE");
    this.publish({ ...bench, id: "bare-first", name: "Ahead Printer", slots: [] });
  }
}

export async function servePrinters(role: Role) {
  const { files, html } = builtFixture();
  const api = new WorkshopApi(role);
  const server = createServer((request, response) => {
    const pathname = new URL(request.url ?? "/", "http://127.0.0.1").pathname;
    if (request.method === "GET" && pathname === "/") {
      response.writeHead(200, { "Content-Type": "text/html; charset=utf-8" }).end(html);
      return;
    }
    const asset = files.get(pathname);
    if (request.method === "GET" && asset) {
      response.writeHead(200, { "Content-Type": asset.mimeType }).end(asset.contents());
      return;
    }
    void Promise.resolve(api.serve(request, response, pathname)).catch(() => response.writeHead(500).end());
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("Fixture must listen on a loopback TCP port");
  return {
    origin: `http://127.0.0.1:${address.port}`,
    api,
    close() {
      return new Promise<void>((done, reject) => {
        server.close((error) => (error ? reject(error) : done()));
        server.closeAllConnections();
      });
    },
  };
}
