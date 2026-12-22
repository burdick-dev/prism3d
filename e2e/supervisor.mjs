// Bun supplies both the Core WebSocket and the streaming ingress proxy. Keep
// the Supervisor credential on the private listener, never in the browser.
import { homeAssistant, version } from "./home-assistant/core.mjs";

const token = process.env.SUPERVISOR_TOKEN;
if (!token) throw new Error("Missing disposable Supervisor token");
const sessions = new Map();
const core = homeAssistant({ token, accounts: () => Array.from(sessions.values(), (session) => session.account) });

Bun.serve({
  port: 80,
  fetch(request, server) {
    const { pathname } = new URL(request.url);
    if (request.method === "GET" && pathname === "/info") {
      if (request.headers.get("authorization") !== `Bearer ${token}`) return new Response(null, { status: 401 });
      return Response.json({ result: "ok", data: { supervisor: version } });
    }
    if (pathname === "/core/websocket" && server.upgrade(request, { data: {} })) return;
    return new Response(null, { status: 404 });
  },
  websocket: core.websocket,
});

// The forwarded group is a snapshot. Demote in Core first so a stale Admin
// header reaches the real service, then let the test refresh the snapshot.
function fixture(path) {
  const [, , action, id] = path.split("/");
  if (action === "sensors") return core.control(id);
  if (action === "admin" || action === "member") {
    const group = action === "admin" ? "system-admin" : "system-users";
    const account = {
      id: crypto.randomUUID().replaceAll("-", ""),
      name: "Alex Example",
      is_active: true,
      is_owner: false,
      system_generated: false,
      group_ids: [group],
    };
    const key = crypto.randomUUID();
    sessions.set(key, { account, group, expired: false });
    return Response.json({ key, id: account.id }, {
      headers: { "Set-Cookie": `ingress_session=${key}; Path=/api/hassio_ingress/; SameSite=Strict` },
    });
  }
  const session = sessions.get(id);
  if (!session) return new Response(null, { status: 404 });
  switch (action) {
    case "demote":
      session.account.group_ids = ["system-users"];
      break;
    case "refresh":
      session.group = session.account.group_ids[0];
      break;
    case "disable":
      session.account.is_active = false;
      break;
    case "expire":
      session.expired = true;
      break;
    default:
      return new Response(null, { status: 404 });
  }
  return new Response(null, { status: 204 });
}

Bun.serve({
  port: 18081,
  idleTimeout: 0, // Filament streams inventory changes over SSE.
  async fetch(request) {
    const { pathname, search } = new URL(request.url);
    if (pathname === "/ready") return new Response("ready");
    if (request.method === "POST" && pathname.startsWith("/fixture/")) return fixture(pathname);
    const ingress = "/api/hassio_ingress/fixture-491";
    if (!pathname.startsWith(`${ingress}/`)) return new Response(null, { status: 404 });
    const key = /(?:^|; )ingress_session=([\w-]+)/.exec(request.headers.get("cookie") ?? "")?.[1];
    const session = sessions.get(key);
    if (!session || session.expired) return new Response(null, { status: 401 });

    const headers = new Headers(request.headers);
    headers.set("X-Ingress-Path", ingress);
    headers.set("X-Remote-User-Id", session.account.id);
    headers.set("X-Remote-User-Groups", session.group);
    headers.set("X-Remote-User-Display-Name", session.account.name);
    headers.set("X-Remote-User-Name", session.account.name);
    headers.delete("accept-encoding");
    const path = pathname.slice(ingress.length);
    return fetch(`http://filament:8099${path}${search}`, {
      method: request.method,
      headers,
      body: request.body,
      signal: request.signal,
      redirect: "manual",
    });
  },
});
