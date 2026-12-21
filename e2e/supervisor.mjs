// Bun supplies both the Core WebSocket and the streaming ingress proxy. Keep
// the Supervisor credential on the private listener, never in the browser.
const token = process.env.SUPERVISOR_TOKEN;
if (!token) throw new Error("Missing disposable Supervisor token");
const version = "2026.12.4";
const sessions = new Map();

Bun.serve({
  port: 80,
  fetch(request, server) {
    const { pathname } = new URL(request.url);
    if (request.method === "GET" && pathname === "/info") {
      if (request.headers.get("authorization") !== `Bearer ${token}`) return new Response(null, { status: 401 });
      return Response.json({ result: "ok", data: { supervisor: version } });
    }
    if (pathname === "/core/websocket" && server.upgrade(request, { data: { authenticated: false } })) return;
    return new Response(null, { status: 404 });
  },
  websocket: {
    open(socket) {
      socket.send(JSON.stringify({ type: "auth_required", ha_version: version }));
    },
    message(socket, message) {
      const command = JSON.parse(message);
      if (!socket.data.authenticated) {
        if (command.type !== "auth" || command.access_token !== token) {
          socket.send(JSON.stringify({ type: "auth_invalid", message: "Invalid access" }));
          return socket.close();
        }
        socket.data.authenticated = true;
        return socket.send(JSON.stringify({ type: "auth_ok", ha_version: version }));
      }
      if (command.type !== "config/auth/list") return socket.close();
      const result = Array.from(sessions.values(), (session) => session.account);
      socket.send(JSON.stringify({ type: "result", id: command.id, success: true, result }));
    },
  },
});

// The forwarded group is a snapshot. Demote in Core first so a stale Admin
// header reaches the real service, then let the test refresh the snapshot.
function fixture(path) {
  const [, , action, id] = path.split("/");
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
